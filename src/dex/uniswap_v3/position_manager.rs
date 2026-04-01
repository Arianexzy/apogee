use crate::api::okx::aggregator::Aggregator;
use crate::chains::addresses::BNB_USDT_ADDRESS;
use crate::chains::traits::Chain;
use crate::config::app::AppConfig;
use crate::contracts::{
    INonfungiblePositionManager::{Collect, DecreaseLiquidity, IncreaseLiquidity, MintParams},
    {IERC20, INonfungiblePositionManager, IUniswapV3Pool},
};
use crate::rpc_retry;
use crate::utils::{constants::GAS_LIMIT, helpers::*, tick_math::price_to_tick};
use alloy::{
    network::ReceiptResponse,
    primitives::{
        aliases::I24,
        {Address, B256, U256, utils::parse_units},
    },
    providers::Provider,
};
use eyre::{Result, bail, eyre};
use serde::Deserialize;
use std::env;
use std::sync::Arc;
use tokio::time::{Duration, sleep, timeout};

#[derive(Debug, Deserialize)]
struct CoinGeckoResponse {
    #[serde(flatten)]
    prices: std::collections::HashMap<String, PriceData>,
}

#[derive(Debug, Deserialize)]
struct PriceData {
    usd: f64,
}

#[derive(Debug)]
#[allow(dead_code)]
pub struct DecreaseLiquidityResult {
    pub tx_hash: String,
    pub amount0: U256,
    pub amount1: U256,
    pub gas_used: u64,
    pub success: bool,
}

#[derive(Debug)]
#[allow(dead_code)]
pub struct CollectFeesResult {
    pub tx_hash: String,
    pub token0_collected: U256,
    pub token1_collected: U256,
    pub gas_used: u64,
    pub success: bool,
}

#[derive(Debug)]
pub struct OpenPositionParams {
    pub token0: Address,
    pub token1: Address,
    pub pool_address: Address,
    pub price_lower: f64,
    pub price_upper: f64,
    pub amount0_desired: String,
    pub amount1_desired: String,
    pub amount0_min: U256,
    pub amount1_min: U256,
}

#[derive(Debug)]
pub struct MintResult {
    pub tx_hash: String,
    pub token_id: U256,
    pub liquidity: u128,
    pub amount0: U256,
    pub amount1: U256,
    pub gas_used: u64,
    pub success: bool,
}

type NfpmInstance<C, P> =
    INonfungiblePositionManager::INonfungiblePositionManagerInstance<Arc<P>, <C as Chain>::Network>;

#[derive(Clone)]
pub struct PositionManager<C: Chain, P> {
    app: AppConfig,
    pub chain: C,
    pub nfpm: NfpmInstance<C, P>,
    pub provider: Arc<P>,
}

impl<C: Chain, P: Provider<C::Network>> PositionManager<C, P> {
    pub fn new(chain: C, provider: Arc<P>, app: AppConfig) -> Self {
        let nfpm = INonfungiblePositionManager::new(chain.nfpm_address(), Arc::clone(&provider));
        Self {
            app,
            chain,
            nfpm,
            provider,
        }
    }

    pub async fn get_pool_contract(
        &self,
        pool_address: Address,
    ) -> Result<IUniswapV3Pool::IUniswapV3PoolInstance<Arc<P>, C::Network>> {
        Ok(IUniswapV3Pool::new(
            pool_address,
            Arc::clone(&self.provider),
        ))
    }

    pub async fn get_position(&self, token_id: U256) -> Result<(Address, Address, I24, I24, u128)> {
        let position = self.nfpm.positions(token_id).call().await?;
        Ok((
            position.token0,
            position.token1,
            position.tickLower,
            position.tickUpper,
            position.liquidity,
        ))
    }

    pub async fn get_decimals(&self, token: Address) -> Result<u8> {
        let token_contract = IERC20::new(token, &*self.provider);
        let decimals = rpc_retry!(token_contract.decimals().call())?;
        Ok(decimals)
    }

    pub async fn get_token_balance(&self, token: Address) -> Result<U256> {
        let token_contract: IERC20::IERC20Instance<Arc<P>, C::Network> =
            IERC20::new(token, Arc::clone(&self.provider));
        Ok(token_contract
            .balanceOf(self.app.wallet_address)
            .call()
            .await?)
    }

    /// Force fetch the actual nonce from the network
    /// PM and the OKX aggregator both initialize different providers and those two separate providers are carrying different nonces. So we need to fetch the actual nonce.
    async fn get_fresh_nonce(&self) -> Result<u64> {
        let nonce = rpc_retry!(self.provider.get_transaction_count(self.app.wallet_address))?;
        Ok(nonce)
    }

    pub async fn check_pool_data(&self, pool_address: Address) -> Result<()> {
        let pool_contract = self.get_pool_contract(pool_address).await?;

        let slot0 = pool_contract.slot0().call().await?;
        let fee = pool_contract.fee().call().await?;
        let liquidity = pool_contract.liquidity().call().await?;
        let tick_spacing = pool_contract.tickSpacing().call().await?;

        println!("Current tick: {}", slot0.tick);
        println!("Current sqrtPriceX96: {}", slot0.sqrtPriceX96);
        println!("Current Fee Tier: {}", fee);
        println!("Current Liquidity: {}", liquidity);
        println!("Current Tick Spacing: {}", tick_spacing);

        Ok(())
    }

    pub async fn open_position(&self, params: OpenPositionParams) -> Result<MintResult> {
        let wallet = self.app.wallet_address;
        let deadline = deadline();
        let decimals_token0 = self.get_decimals(params.token0).await?;
        let decimals_token1 = self.get_decimals(params.token1).await?;

        let raw_amount0_desired =
            parse_units(params.amount0_desired.as_str(), decimals_token0)?.into();
        let raw_amount1_desired =
            parse_units(params.amount1_desired.as_str(), decimals_token1)?.into();

        let pool_contract = self.get_pool_contract(params.pool_address).await?;
        let tick_spacing = pool_contract.tickSpacing().call().await?;
        let fee = pool_contract.fee().call().await?;

        let tick_lower = price_to_tick(
            params.price_lower,
            decimals_token0,
            decimals_token1,
            tick_spacing,
        )?;
        let tick_upper = price_to_tick(
            params.price_upper,
            decimals_token0,
            decimals_token1,
            tick_spacing,
        )?;

        if tick_lower >= tick_upper {
            bail!("Invalid range: tick_lower must be < tick_upper");
        }
        let params = MintParams {
            token0: params.token0,
            token1: params.token1,
            fee,
            tickLower: tick_lower,
            tickUpper: tick_upper,
            amount0Desired: raw_amount0_desired,
            amount1Desired: raw_amount1_desired,
            amount0Min: params.amount0_min,
            amount1Min: params.amount1_min,
            recipient: wallet,
            deadline: deadline,
        };

        println!("Opening position with params:");
        println!("  Token0: {}", params.token0);
        println!("  Token1: {}", params.token1);
        println!("  Fee: {}", fee);
        println!("  Tick Range: {} to {}", tick_lower, tick_upper);
        println!("  Amount0 Desired: {}", raw_amount0_desired);
        println!("  Amount1 Desired: {}", raw_amount1_desired);
        println!("  Recipient: {}", wallet);

        self.approve_transfer_to_nfpm(params.token0, params.amount0Desired)
            .await?;
        self.approve_transfer_to_nfpm(params.token1, params.amount1Desired)
            .await?;

        // TODO: Check if i have enough token with get_token_balance

        println!("Minting NFT...");
        let pending_tx = self.nfpm.mint(params).send().await?;
        let (tx_hash, gas_used, success, log) = self
            .chain
            .process_transaction::<IncreaseLiquidity>(pending_tx)
            .await?;

        let token_id = log.data.tokenId;
        let liquidity = log.data.liquidity;
        let amount0 = log.data.amount0;
        let amount1 = log.data.amount1;

        println!(
            "Position Opened Successfully - Token ID: {}, Amount0: {}, Amount1: {}, Gas: {}",
            token_id, amount0, amount1, gas_used,
        );

        Ok(MintResult {
            tx_hash,
            token_id,
            liquidity,
            amount0,
            amount1,
            gas_used,
            success,
        })
    }

    pub async fn rebalance_position(&self, params: MintParams) -> Result<MintResult> {
        println!("Opening position with params:");
        println!("  Tick Range: {} to {}", params.tickLower, params.tickUpper);
        println!("  Amount0 Desired: {}", params.amount0Desired);
        println!("  Amount1 Desired: {}", params.amount1Desired);

        self.approve_transfer_to_nfpm(params.token0, params.amount0Desired)
            .await?;
        self.approve_transfer_to_nfpm(params.token1, params.amount1Desired)
            .await?;

        // I may need to wait for the approval to update on-chain but not sure
        sleep(Duration::from_secs(5)).await;

        let current_nonce = self.get_fresh_nonce().await?;

        let pending_tx = self.nfpm.mint(params).nonce(current_nonce).send().await?;
        let (tx_hash, gas_used, success, log) = self
            .chain
            .process_transaction::<IncreaseLiquidity>(pending_tx)
            .await?;

        let token_id = log.data.tokenId;
        let liquidity = log.data.liquidity;
        let amount0 = log.data.amount0;
        let amount1 = log.data.amount1;

        println!(
            "Position Rebalanced Successfully - TX: {}, Amount0: {}, Amount1: {}, Gas: {}",
            tx_hash, amount0, amount1, gas_used,
        );

        Ok(MintResult {
            tx_hash,
            token_id,
            liquidity,
            amount0,
            amount1,
            gas_used,
            success,
        })
    }

    async fn approve_transfer_to_nfpm(&self, token: Address, amount: U256) -> Result<B256> {
        println!("Approving tokens...");

        let token_contract = IERC20::new(token, &self.provider);
        let wallet = self.app.wallet_address;
        let spender = self.chain.nfpm_address();

        let current_allowance = token_contract.allowance(wallet, spender).call().await?;

        if current_allowance >= amount {
            println!("Sufficent allowance already exists for token: {}", token);
            return Ok(B256::ZERO);
        }

        sleep(Duration::from_secs(5)).await;

        let current_nonce = self.get_fresh_nonce().await?;

        // Send approval transaction
        let pending_tx = token_contract
            .approve(spender, amount)
            .nonce(current_nonce)
            .send()
            .await?;
        let receipt = pending_tx
            .with_required_confirmations(2)
            .get_receipt()
            .await?;

        if !receipt.status() {
            return Err(eyre!("Approval transaction failed"));
        }

        let tx_hash = receipt.transaction_hash();
        println!("Approve Tx Hash: {}", tx_hash);
        Ok(tx_hash)
    }

    //** REMEMBER!! -->>> OKX doesn't work in the Philippines so need the VPN.
    // WARNING: This will not work if swapping for two stables such as WETH/USDC
    pub async fn close_position(&self, token_id: U256) -> Result<()> {
        let positions = self.nfpm.positions(token_id).call().await?;

        // TODO: Batch call the decrease and collect functions

        let decrease_result = self
            .decrease_liquidity(token_id, positions.liquidity, U256::ZERO, U256::ZERO)
            .await?;
        if !decrease_result.success {
            return Err(eyre!(
                "Failed to decrease liquidity: {}",
                decrease_result.tx_hash
            ));
        }

        sleep(Duration::from_secs(5)).await;

        // TODO: Can I actually use this Collect function to find out how much fees i collected first?

        let collect_result = self.collect(token_id).await?;
        if !collect_result.success {
            return Err(eyre!("Failed to collect fees: {}", collect_result.tx_hash));
        }

        // Determine shitcoin and swap for USDC
        // TODO: I think I need to consider swapping back to WETH if I am using WETH as the stable
        let shitcoin = determine_shitcoin(
            self.chain.stable_coins(),
            positions.token0,
            positions.token1,
        );
        let (token_to_swap, amount_to_swap) = if shitcoin == positions.token0 {
            (shitcoin, collect_result.token0_collected)
        } else if shitcoin == positions.token1 {
            (shitcoin, collect_result.token1_collected)
        } else {
            bail!(
                "Shitcoin determination failed: {} is not token0 ({}) or token1 ({})",
                shitcoin,
                positions.token0,
                positions.token1
            );
        };

        // Only swap if there's actually something to swap
        if amount_to_swap > U256::ZERO {
            self.swap_all_to_usdc_from(token_to_swap).await?;
        } else {
            println!(
                "Skipping swap for {} - zero balance collected",
                token_to_swap
            );
        }

        sleep(Duration::from_secs(2)).await;

        self.burn_nft(token_id).await?;

        println!(
            "Position for token ID {} has been successfully closed, liquidated, and burned.",
            token_id
        );
        Ok(())
    }

    pub async fn decrease_liquidity(
        &self,
        token_id: U256,
        liquidity: u128,
        amount0_min: U256,
        amount1_min: U256,
    ) -> Result<DecreaseLiquidityResult> {
        println!("Decreasing liquidity...");
        if liquidity == 0 {
            println!("No liquidity to withdraw");
            return Ok(DecreaseLiquidityResult {
                tx_hash: "".to_string(),
                amount0: U256::ZERO,
                amount1: U256::ZERO,
                gas_used: 0,
                success: true,
            });
        }

        let decrease_params = INonfungiblePositionManager::DecreaseLiquidityParams {
            tokenId: token_id,
            liquidity,
            amount0Min: amount0_min,
            amount1Min: amount1_min,
            deadline: deadline(),
        };

        let prepare_tx = self.nfpm.decreaseLiquidity(decrease_params);
        let gas_limit = rpc_retry!(prepare_tx.clone().estimate_gas())?;
        let pending_tx = rpc_retry!(prepare_tx.clone().gas(gas_limit * 2).send())?;
        let (tx_hash, gas_used, success, log) = self
            .chain
            .process_transaction::<DecreaseLiquidity>(pending_tx)
            .await?;

        let amount0 = log.data.amount0;
        let amount1 = log.data.amount1;

        println!(
            "Decrease liquidity - Amount0: {}, Amount1: {}, Gas: {}",
            amount0, amount1, gas_used,
        );

        Ok(DecreaseLiquidityResult {
            tx_hash,
            amount0,
            amount1,
            gas_used,
            success: true,
        })
    }

    pub async fn collect(&self, token_id: U256) -> Result<CollectFeesResult> {
        println!("Collecting...");
        let collect_params = INonfungiblePositionManager::CollectParams {
            tokenId: token_id,
            recipient: self.app.wallet_address,
            amount0Max: u128::MAX.into(),
            amount1Max: u128::MAX.into(),
        };

        let pending_tx = rpc_retry!(
            self.nfpm
                .collect(collect_params.clone())
                .gas(GAS_LIMIT)
                .send()
        )?;
        let (tx_hash, gas_used, success, log) = self
            .chain
            .process_transaction::<Collect>(pending_tx)
            .await?;

        let token0_collected = log.data.amount0;
        let token1_collected = log.data.amount1;

        println!(
            "Collect fees - Token0: {}, Token1: {}, Gas: {}",
            token0_collected, token1_collected, gas_used,
        );

        Ok(CollectFeesResult {
            tx_hash,
            token0_collected,
            token1_collected,
            gas_used,
            success,
        })
    }

    pub async fn swap(
        &self,
        from_token: Address,
        to_token: Address,
        token_amount: U256,
    ) -> Result<()> {
        Ok(self
            .execute_swap(from_token, to_token, token_amount)
            .await?)
    }

    pub async fn swap_all_to_usdc_from(&self, from_token: Address) -> Result<()> {
        // Use USDT for BNB chain
        let bnb_chain_id: u64 = env::var("BNB_CHAIN_ID")
            .expect("BNB_CHAIN_ID is not set")
            .parse()
            .expect("Invalid BNB_CHAIN_ID");
        let to_token = if self.chain.id() == bnb_chain_id {
            BNB_USDT_ADDRESS
        } else {
            self.chain.usdc_address()
        };

        let from_token_balance = self.get_token_balance(from_token).await?;

        if from_token_balance == U256::ZERO {
            println!("Skipping swap - zero balance for token {}", from_token);
            return Ok(());
        }

        Ok(self
            .execute_swap(from_token, to_token, from_token_balance)
            .await?)
    }

    //** REMEMBER!! -->>> OKX doesn't work in the Philippines so need the VPN.
    async fn execute_swap(
        &self,
        from_token: Address,
        to_token: Address,
        token_amount: U256,
    ) -> Result<()> {
        // TODO: Update aggregator to be chain agnostic
        let okx_aggregator = Aggregator::new(
            self.chain.http_rpc_url().to_string(),
            self.chain.id().to_string(),
        )?;

        let native_token_address = self.chain.eth_address();

        okx_aggregator
            .execute_swap(native_token_address, from_token, to_token, token_amount)
            .await?;

        Ok(())
    }

    pub async fn burn_nft(&self, token_id: U256) -> Result<bool> {
        let current_nonce = self.get_fresh_nonce().await?;

        println!("Burning NFT with fresh nonce {}", current_nonce);

        let pending_tx = rpc_retry!(self.nfpm.burn(token_id).nonce(current_nonce).send())?;

        let tx_hash = *pending_tx.tx_hash();
        println!("  ⏳ Burn tx broadcasted: {:?}. Waiting for receipt...", tx_hash);

        // Use timeout like process_transaction does
        let wait_duration = Duration::from_secs(60);
        let receipt_result = timeout(wait_duration, pending_tx.get_receipt()).await;

        let receipt = match receipt_result {
            Ok(inner_result) => inner_result?,
            Err(_) => {
                return Err(eyre!(
                    "❌ Timeout waiting for burn receipt. Check BNBScan: {:?}",
                    tx_hash
                ));
            }
        };

        if !receipt.status() {
            return Err(eyre!("Failed to burn NFT Position {}", token_id));
        }

        println!(
            "  ✅ NFT Position {} burned successfully. TX: {}",
            token_id,
            receipt.transaction_hash()
        );

        Ok(true)
    }

    pub async fn collect_fees_and_swap_to_usdc(&self, token_id: U256) -> Result<()> {
        self.collect(token_id).await?;
        let (token0, token1, _, _, _) = self.get_position(token_id).await?;
        let stable_coins = self.chain.stable_coins();
        let shitcoin = determine_shitcoin(stable_coins, token0, token1);

        self.swap_all_to_usdc_from(shitcoin).await?;
        Ok(())
    }

    pub async fn calculate_fees(&self, token_id: U256) -> Result<()> {
        let collect_params = INonfungiblePositionManager::CollectParams {
            tokenId: token_id,
            recipient: self.app.wallet_address,
            amount0Max: u128::MAX,
            amount1Max: u128::MAX,
        };

        let result = self.nfpm.collect(collect_params).call().await?;

        let position = self.nfpm.positions(token_id).call().await?;

        let decimals_token0 = self.get_decimals(position.token0).await?;
        let decimals_token1 = self.get_decimals(position.token1).await?;

        let token0_amount: f64 =
            (result.amount0.as_limbs()[0] as f64) / 10f64.powi(decimals_token0 as i32);
        let token1_amount: f64 =
            (result.amount1.as_limbs()[0] as f64) / 10f64.powi(decimals_token1 as i32);

        let token0_price = self.get_token_price_usd(position.token0).await?;
        let token1_price = self.get_token_price_usd(position.token1).await?;

        let token0_usd_value = token0_amount * token0_price;
        let token1_usd_value = token1_amount * token1_price;

        let total_fees_usd = token0_usd_value + token1_usd_value;

        println!("Token0 Amount: {}", token0_amount);
        println!("Token1 Amount: {}", token1_amount);
        println!("Token0 Coingecko Price in USD: {}", token0_price);
        println!("Token1 Coingecko Price in USD: {}", token1_price);
        println!("Total Token0 Value in USD: {}", token0_usd_value);
        println!("Total Token1 Value in USD: {}", token1_usd_value);
        println!("Total Fees in USD: {}", total_fees_usd);

        Ok(())
    }

    async fn get_token_price_usd(&self, token: Address) -> Result<f64> {
        if token == self.chain.usdc_address() {
            return Ok(1.0);
        }

        let token_lower = format!("{:?}", token).to_lowercase();

        // Use CoinGecko API (free tier, no API key needed)
        let url = format!(
            "https://api.coingecko.com/api/v3/simple/token_price/{}?contract_addresses={}&vs_currencies=usd",
            self.chain.coingecko_platform(),
            token_lower
        );

        let client = reqwest::Client::new();
        let response = client
            .get(&url)
            .header("User-Agent", "Mozilla/5.0")
            .send()
            .await?;

        if !response.status().is_success() {
            println!("  ⚠️  Could not fetch price for {}, using $0", token);
            return Ok(0.0);
        }

        let data: CoinGeckoResponse = response.json().await?;

        if let Some(price_data) = data.prices.get(&token_lower) {
            Ok(price_data.usd)
        } else {
            println!("  ⚠️  Price not found for {}, using $0", token);
            Ok(0.0)
        }
    }
}
