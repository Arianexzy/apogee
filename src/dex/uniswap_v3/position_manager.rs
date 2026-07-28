use std::sync::Arc;

use alloy::{
    network::Network,
    primitives::{
        Address, B256, U256,
        utils::{format_units, parse_units},
    },
    providers::Provider,
};
use eyre::{Context, Result, bail};

use crate::{
    api::okx::aggregator::{Aggregator, SwapOutcome},
    chains::{
        Chain,
        receipt::{DecodableReceipt, TransactionOutcome, wait_for_event, wait_for_receipt},
    },
    config::{app::SlippageBps, okx::OkxConfig},
    contracts::{
        IERC20, INonfungiblePositionManager,
        INonfungiblePositionManager::{Collect, DecreaseLiquidity, IncreaseLiquidity, MintParams},
    },
    dex::uniswap_v3::{
        pricing::CoinGeckoClient,
        reader::PositionReader,
        types::{
            CloseOutcome, CollectOutcome, DecreaseOutcome, FeeEstimate, MintOutcome,
            OpenPositionParams, PoolSnapshot, PositionSnapshot, RawMintParams,
        },
    },
    learn::{
        ClosedRecord, LearnWriteOutcome, OpenedRecord, record_close_after_success,
        record_open_after_success,
    },
    utils::{
        constants::TRANSACTION_DEADLINE,
        helpers::{AssetPair, deadline_after},
        tick_math::price_to_tick,
    },
};

pub struct PositionManager<C: Chain, P> {
    reader: PositionReader<C, P>,
    wallet: Address,
    slippage: SlippageBps,
    aggregator: Option<Aggregator<C, P>>,
    pricing: CoinGeckoClient,
}

impl<C, P> PositionManager<C, P>
where
    C: Chain,
    P: Provider<C::Network>,
    <C::Network as Network>::ReceiptResponse: DecodableReceipt,
{
    pub fn new(
        chain: C,
        provider: Arc<P>,
        wallet: Address,
        slippage: SlippageBps,
        okx: Option<OkxConfig>,
    ) -> Result<Self> {
        let aggregator = okx
            .map(|config| {
                Aggregator::new(
                    chain.clone(),
                    Arc::clone(&provider),
                    wallet,
                    slippage,
                    config,
                )
            })
            .transpose()?;
        Ok(Self {
            reader: PositionReader::new(chain, provider),
            wallet,
            slippage,
            aggregator,
            pricing: CoinGeckoClient::new()?,
        })
    }

    #[must_use]
    pub fn chain(&self) -> &C {
        &self.reader.chain
    }

    pub fn pool_contract(
        &self,
        address: Address,
    ) -> crate::contracts::IUniswapV3Pool::IUniswapV3PoolInstance<Arc<P>, C::Network> {
        self.reader.pool_contract(address)
    }

    pub async fn pool(&self, address: Address) -> Result<PoolSnapshot> {
        self.reader.pool(address).await
    }

    pub async fn position(&self, token_id: U256) -> Result<PositionSnapshot> {
        self.reader.position(token_id).await
    }

    pub async fn decimals(&self, token: Address) -> Result<u8> {
        self.reader.decimals(token).await
    }

    pub async fn token_balance(&self, token: Address) -> Result<U256> {
        self.reader.balance(token, self.wallet).await
    }

    #[must_use]
    pub fn minimum_amount(&self, amount: U256) -> U256 {
        self.slippage.minimum_amount(amount)
    }

    pub async fn open_position(&self, params: OpenPositionParams) -> Result<MintOutcome> {
        if params.price_lower >= params.price_upper {
            bail!("lower price must be less than upper price");
        }

        let (pool, decimals0, decimals1) = tokio::try_join!(
            self.reader.pool(params.pool_address),
            self.reader.decimals(params.token0),
            self.reader.decimals(params.token1),
        )?;
        validate_pool_tokens(&pool, params.token0, params.token1)?;

        let amount0_desired = parse_units(&params.amount0_desired, decimals0)?.into();
        let amount1_desired = parse_units(&params.amount1_desired, decimals1)?.into();
        if amount0_desired == U256::ZERO && amount1_desired == U256::ZERO {
            bail!("at least one desired token amount must be greater than zero");
        }

        let (balance0, balance1) = tokio::try_join!(
            self.reader.balance(params.token0, self.wallet),
            self.reader.balance(params.token1, self.wallet),
        )?;
        ensure_balance(params.token0, balance0, amount0_desired)?;
        ensure_balance(params.token1, balance1, amount1_desired)?;

        let tick_lower =
            price_to_tick(params.price_lower, decimals0, decimals1, pool.tick_spacing)?;
        let tick_upper =
            price_to_tick(params.price_upper, decimals0, decimals1, pool.tick_spacing)?;
        if tick_lower >= tick_upper {
            bail!("price range collapses after snapping to pool tick spacing");
        }

        let outcome = self
            .mint(RawMintParams {
                token0: params.token0,
                token1: params.token1,
                fee: pool.fee,
                tick_lower,
                tick_upper,
                amount0_desired,
                amount1_desired,
                amount0_min: effective_minimum(params.amount0_min, amount0_desired, self.slippage),
                amount1_min: effective_minimum(params.amount1_min, amount1_desired, self.slippage),
            })
            .await?;
        let record = OpenedRecord::from_mint(
            self.chain().metadata().name,
            &params,
            &outcome,
            Some(pool.fee.to::<u32>()),
        );
        log_learn_after_capital(
            record_open_after_success(record),
            "open",
            &outcome.token_id.to_string(),
        );
        Ok(outcome)
    }

    pub async fn mint(&self, params: RawMintParams) -> Result<MintOutcome> {
        self.approve_nfpm(params.token0, params.amount0_desired)
            .await?;
        self.approve_nfpm(params.token1, params.amount1_desired)
            .await?;

        let contract_params = MintParams {
            token0: params.token0,
            token1: params.token1,
            fee: params.fee,
            tickLower: params.tick_lower,
            tickUpper: params.tick_upper,
            amount0Desired: params.amount0_desired,
            amount1Desired: params.amount1_desired,
            amount0Min: params.amount0_min,
            amount1Min: params.amount1_min,
            recipient: self.wallet,
            deadline: deadline_after(TRANSACTION_DEADLINE)?,
        };
        let pending = self.reader.nfpm.mint(contract_params).send().await?;
        let event = wait_for_event::<C::Network, IncreaseLiquidity>(
            pending,
            self.chain().metadata().receipt_policy,
        )
        .await?;

        Ok(MintOutcome {
            transaction: event.outcome,
            token_id: event.log.data.tokenId,
            liquidity: event.log.data.liquidity,
            amount0: event.log.data.amount0,
            amount1: event.log.data.amount1,
        })
    }

    pub async fn close_position(&self, token_id: U256) -> Result<CloseOutcome> {
        let position = self.position(token_id).await?;
        let pair = AssetPair::classify(
            self.chain().metadata().reference_assets,
            position.token0,
            position.token1,
        )?;
        self.require_aggregator_for(pair)?;

        self.decrease_liquidity(token_id, position.liquidity)
            .await?;
        let collected = self.collect(token_id).await?;
        let swap_hash = self.swap_collected_volatile(pair, collected).await?;
        let burned = self.burn(token_id).await?;
        let outcome = CloseOutcome {
            token_id,
            burned,
            swap_hash,
            collected,
        };
        let record = ClosedRecord::from_close(self.chain().metadata().name, &outcome);
        log_learn_after_capital(
            record_close_after_success(record),
            "close",
            &outcome.token_id.to_string(),
        );
        Ok(outcome)
    }

    pub async fn decrease_liquidity(
        &self,
        token_id: U256,
        liquidity: u128,
    ) -> Result<DecreaseOutcome> {
        if liquidity == 0 {
            return Ok(DecreaseOutcome {
                transaction: None,
                amount0: U256::ZERO,
                amount1: U256::ZERO,
            });
        }

        let params = INonfungiblePositionManager::DecreaseLiquidityParams {
            tokenId: token_id,
            liquidity,
            amount0Min: U256::ZERO,
            amount1Min: U256::ZERO,
            deadline: deadline_after(TRANSACTION_DEADLINE)?,
        };
        let call = self.reader.nfpm.decreaseLiquidity(params);
        let gas = call.estimate_gas().await?;
        let pending = call.gas(gas.saturating_mul(120) / 100).send().await?;
        let event = wait_for_event::<C::Network, DecreaseLiquidity>(
            pending,
            self.chain().metadata().receipt_policy,
        )
        .await?;

        Ok(DecreaseOutcome {
            transaction: Some(event.outcome),
            amount0: event.log.data.amount0,
            amount1: event.log.data.amount1,
        })
    }

    pub async fn collect(&self, token_id: U256) -> Result<CollectOutcome> {
        let params = INonfungiblePositionManager::CollectParams {
            tokenId: token_id,
            recipient: self.wallet,
            amount0Max: u128::MAX,
            amount1Max: u128::MAX,
        };
        let call = self.reader.nfpm.collect(params);
        let gas = call.estimate_gas().await?;
        let pending = call.gas(gas.saturating_mul(120) / 100).send().await?;
        let event =
            wait_for_event::<C::Network, Collect>(pending, self.chain().metadata().receipt_policy)
                .await?;

        Ok(CollectOutcome {
            transaction: event.outcome,
            amount0: event.log.data.amount0,
            amount1: event.log.data.amount1,
        })
    }

    pub async fn collect_fees(&self, token_id: U256) -> Result<CollectOutcome> {
        let position = self.position(token_id).await?;
        let pair = AssetPair::classify(
            self.chain().metadata().reference_assets,
            position.token0,
            position.token1,
        )?;
        self.require_aggregator_for(pair)?;
        let collected = self.collect(token_id).await?;
        self.swap_collected_volatile(pair, collected).await?;
        Ok(collected)
    }

    pub async fn swap_exact(
        &self,
        from_token: Address,
        to_token: Address,
        amount: U256,
    ) -> Result<SwapOutcome> {
        self.aggregator()?
            .execute_swap(from_token, to_token, amount)
            .await
    }

    pub async fn swap_all_to_settlement(&self, from_token: Address) -> Result<Option<SwapOutcome>> {
        let balance = self.token_balance(from_token).await?;
        if balance == U256::ZERO {
            return Ok(None);
        }
        Ok(Some(
            self.swap_exact(
                from_token,
                self.chain().metadata().settlement_token,
                balance,
            )
            .await?,
        ))
    }

    pub async fn burn(&self, token_id: U256) -> Result<TransactionOutcome> {
        let pending = self.reader.nfpm.burn(token_id).send().await?;
        wait_for_receipt(pending, self.chain().metadata().receipt_policy).await
    }

    pub async fn estimate_fees(&self, token_id: U256) -> Result<FeeEstimate> {
        let position = self.position(token_id).await?;
        let params = INonfungiblePositionManager::CollectParams {
            tokenId: token_id,
            recipient: self.wallet,
            amount0Max: u128::MAX,
            amount1Max: u128::MAX,
        };
        let result = self
            .reader
            .nfpm
            .collect(params)
            .from(self.wallet)
            .call()
            .await?;

        let (decimals0, decimals1, price0, price1) = tokio::try_join!(
            self.reader.decimals(position.token0),
            self.reader.decimals(position.token1),
            self.pricing.token_price_usd(
                self.chain().metadata().coingecko_platform,
                position.token0,
                self.chain().metadata().settlement_token,
            ),
            self.pricing.token_price_usd(
                self.chain().metadata().coingecko_platform,
                position.token1,
                self.chain().metadata().settlement_token,
            ),
        )?;

        let amount0 = format_units(result.amount0, decimals0)?;
        let amount1 = format_units(result.amount1, decimals1)?;
        let total_usd = match (price0, price1) {
            (Some(first), Some(second)) => Some(
                parse_display_amount(&amount0)? * first + parse_display_amount(&amount1)? * second,
            ),
            _ => None,
        };
        Ok(FeeEstimate {
            token0: position.token0,
            token1: position.token1,
            amount0,
            amount1,
            token0_price_usd: price0,
            token1_price_usd: price1,
            total_usd,
        })
    }

    async fn approve_nfpm(&self, token: Address, amount: U256) -> Result<()> {
        if amount == U256::ZERO {
            return Ok(());
        }
        let contract = IERC20::new(token, Arc::clone(&self.reader.provider));
        let spender = self.chain().metadata().nfpm;
        let allowance = contract.allowance(self.wallet, spender).call().await?;
        if allowance >= amount {
            return Ok(());
        }
        if allowance > U256::ZERO {
            let pending = contract.approve(spender, U256::ZERO).send().await?;
            wait_for_receipt(pending, self.chain().metadata().receipt_policy).await?;
        }
        let pending = contract.approve(spender, amount).send().await?;
        wait_for_receipt(pending, self.chain().metadata().receipt_policy).await?;
        Ok(())
    }

    async fn swap_collected_volatile(
        &self,
        pair: AssetPair,
        collected: CollectOutcome,
    ) -> Result<Option<B256>> {
        let Some(volatile) = pair.volatile_asset() else {
            return Ok(None);
        };
        let amount = if volatile == pair.token0 {
            collected.amount0
        } else {
            collected.amount1
        };
        if amount == U256::ZERO {
            return Ok(None);
        }
        Ok(Some(
            self.swap_exact(volatile, self.chain().metadata().settlement_token, amount)
                .await?
                .transaction
                .tx_hash,
        ))
    }

    fn aggregator(&self) -> Result<&Aggregator<C, P>> {
        self.aggregator.as_ref().ok_or_else(|| {
            eyre::eyre!("OKX configuration is required for swaps and liquidation workflows")
        })
    }

    fn require_aggregator_for(&self, pair: AssetPair) -> Result<()> {
        if pair.volatile_asset().is_some() {
            self.aggregator()?;
        }
        Ok(())
    }
}

fn validate_pool_tokens(pool: &PoolSnapshot, token0: Address, token1: Address) -> Result<()> {
    if pool.token0 != token0 || pool.token1 != token1 {
        bail!(
            "pool token mismatch: pool contains {}/{}, command supplied {}/{}",
            pool.token0,
            pool.token1,
            token0,
            token1
        );
    }
    Ok(())
}

fn ensure_balance(token: Address, available: U256, required: U256) -> Result<()> {
    if available < required {
        bail!("insufficient balance for {token}: available {available}, required {required}");
    }
    Ok(())
}

/// Logs Learn write failures after capital success without affecting the capital Result.
fn log_learn_after_capital(outcome: LearnWriteOutcome, op: &str, token_id: &str) {
    if let LearnWriteOutcome::Failed { error, .. } = outcome {
        tracing::error!(
            %error,
            op,
            token_id,
            "learn record failed after successful capital operation; trade result unaffected"
        );
    }
}

fn effective_minimum(explicit: U256, desired: U256, slippage: SlippageBps) -> U256 {
    if explicit == U256::ZERO {
        slippage.minimum_amount(desired)
    } else {
        explicit
    }
}

fn parse_display_amount(value: &str) -> Result<f64> {
    value
        .parse::<f64>()
        .wrap_err_with(|| format!("formatted token amount is outside display range: {value}"))
}
