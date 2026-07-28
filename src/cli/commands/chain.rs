use std::{env, sync::Arc};

use alloy::{
    network::Network,
    primitives::{Address, U256},
    providers::Provider,
};
use clap::{Args, Subcommand};
use eyre::Result;

use crate::{
    chains::{
        Chain, ChainName, SupportedChain, receipt::DecodableReceipt, validate_provider_chain,
    },
    config::{
        app::{SlippageBps, WalletConfig},
        okx::OkxConfig,
    },
    dex::uniswap_v3::{
        position_manager::PositionManager,
        reader::PositionReader,
        strategies::{
            dynamic::DynamicStrategy, static_active::StaticActiveStrategy,
            static_inactive::StaticInactiveStrategy,
        },
        types::{FeeEstimate, OpenPositionParams, PoolSnapshot},
    },
    learn::take_strict_failure,
};

#[derive(Debug, Clone, Copy, Args)]
pub struct ChainArgs {
    #[arg(long, value_enum)]
    chain: ChainName,
}

#[derive(Debug, Subcommand)]
pub enum PoolCommands {
    /// Read current pool state without loading a wallet.
    Inspect {
        #[command(flatten)]
        network: ChainArgs,
        #[arg(long)]
        pool_address: Address,
    },
}

impl PoolCommands {
    pub async fn handle(self) -> Result<()> {
        let (chain_name, pool_address) = match self {
            Self::Inspect {
                network,
                pool_address,
            } => (network.chain, pool_address),
        };
        match SupportedChain::from_name(chain_name)? {
            SupportedChain::Arbitrum(chain) => inspect_pool(chain, pool_address).await,
            SupportedChain::Base(chain) => inspect_pool(chain, pool_address).await,
            SupportedChain::Bnb(chain) => inspect_pool(chain, pool_address).await,
            SupportedChain::Ethereum(chain) => inspect_pool(chain, pool_address).await,
            SupportedChain::Polygon(chain) => inspect_pool(chain, pool_address).await,
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum PositionCommands {
    Open {
        #[command(flatten)]
        network: ChainArgs,
        #[arg(long)]
        token0: Address,
        #[arg(long)]
        token1: Address,
        #[arg(long)]
        pool_address: Address,
        #[arg(long)]
        price_lower: f64,
        #[arg(long)]
        price_upper: f64,
        #[arg(long)]
        amount0_desired: String,
        #[arg(long)]
        amount1_desired: String,
        #[arg(long, default_value = "0")]
        amount0_min: U256,
        #[arg(long, default_value = "0")]
        amount1_min: U256,
    },
    Close {
        #[command(flatten)]
        network: ChainArgs,
        #[arg(long)]
        token_id: U256,
    },
    Collect {
        #[command(flatten)]
        network: ChainArgs,
        #[arg(long)]
        token_id: U256,
    },
    Burn {
        #[command(flatten)]
        network: ChainArgs,
        #[arg(long)]
        token_id: U256,
    },
    Fees {
        #[command(flatten)]
        network: ChainArgs,
        #[arg(long)]
        token_id: U256,
    },
}

impl PositionCommands {
    pub async fn handle(self) -> Result<()> {
        let chain_name = self.chain_name();
        match SupportedChain::from_name(chain_name)? {
            SupportedChain::Arbitrum(chain) => execute_position(chain, self).await,
            SupportedChain::Base(chain) => execute_position(chain, self).await,
            SupportedChain::Bnb(chain) => execute_position(chain, self).await,
            SupportedChain::Ethereum(chain) => execute_position(chain, self).await,
            SupportedChain::Polygon(chain) => execute_position(chain, self).await,
        }
    }

    fn chain_name(&self) -> ChainName {
        match self {
            Self::Open { network, .. }
            | Self::Close { network, .. }
            | Self::Collect { network, .. }
            | Self::Burn { network, .. }
            | Self::Fees { network, .. } => network.chain,
        }
    }

    fn okx_requirement(&self) -> OkxRequirement {
        match self {
            Self::Close { .. } | Self::Collect { .. } => OkxRequirement::Optional,
            _ => OkxRequirement::None,
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum SwapCommands {
    Exact {
        #[command(flatten)]
        network: ChainArgs,
        #[arg(long)]
        from_token: Address,
        #[arg(long)]
        to_token: Address,
        #[arg(long)]
        amount: U256,
    },
    AllToSettlement {
        #[command(flatten)]
        network: ChainArgs,
        #[arg(long)]
        from_token: Address,
    },
}

impl SwapCommands {
    pub async fn handle(self) -> Result<()> {
        let chain_name = match &self {
            Self::Exact { network, .. } | Self::AllToSettlement { network, .. } => network.chain,
        };
        match SupportedChain::from_name(chain_name)? {
            SupportedChain::Arbitrum(chain) => execute_swap(chain, self).await,
            SupportedChain::Base(chain) => execute_swap(chain, self).await,
            SupportedChain::Bnb(chain) => execute_swap(chain, self).await,
            SupportedChain::Ethereum(chain) => execute_swap(chain, self).await,
            SupportedChain::Polygon(chain) => execute_swap(chain, self).await,
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum StrategyCommands {
    StaticActive {
        #[command(flatten)]
        network: ChainArgs,
        #[arg(long)]
        token_id: U256,
        #[arg(long)]
        pool_address: Address,
        #[arg(long)]
        stop_loss_price: Option<f64>,
        #[arg(long)]
        profit_taker_price: Option<f64>,
        #[arg(long)]
        max_duration_minutes: u64,
    },
    StaticInactive {
        #[command(flatten)]
        network: ChainArgs,
        #[arg(long)]
        token_id: U256,
        #[arg(long)]
        pool_address: Address,
        #[arg(long)]
        stop_loss_price: Option<f64>,
        #[arg(long)]
        profit_taker_price: Option<f64>,
    },
    Dynamic {
        #[command(flatten)]
        network: ChainArgs,
        #[arg(long)]
        token_id: U256,
        #[arg(long)]
        pool_address: Address,
    },
}

impl StrategyCommands {
    pub async fn handle(self) -> Result<()> {
        let chain_name = match &self {
            Self::StaticActive { network, .. }
            | Self::StaticInactive { network, .. }
            | Self::Dynamic { network, .. } => network.chain,
        };
        match SupportedChain::from_name(chain_name)? {
            SupportedChain::Arbitrum(chain) => execute_strategy(chain, self).await,
            SupportedChain::Base(chain) => execute_strategy(chain, self).await,
            SupportedChain::Bnb(chain) => execute_strategy(chain, self).await,
            SupportedChain::Ethereum(chain) => execute_strategy(chain, self).await,
            SupportedChain::Polygon(chain) => execute_strategy(chain, self).await,
        }
    }
}

#[derive(Debug, Args)]
pub struct DoctorArgs {
    #[arg(long, value_enum)]
    chain: Option<ChainName>,
}

impl DoctorArgs {
    pub async fn handle(self) -> Result<()> {
        if let Some(chain) = self.chain {
            return check_named_chain(chain).await;
        }

        let configured = [
            ChainName::Arbitrum,
            ChainName::Base,
            ChainName::Bnb,
            ChainName::Ethereum,
            ChainName::Polygon,
        ]
        .into_iter()
        .filter(|chain| env::var(chain.rpc_env()).is_ok())
        .collect::<Vec<_>>();
        if configured.is_empty() {
            eyre::bail!("no supported HTTP RPC URLs are configured");
        }
        for chain in configured {
            check_named_chain(chain).await?;
        }
        Ok(())
    }
}

async fn inspect_pool<C: Chain>(chain: C, address: Address) -> Result<()> {
    let provider = Arc::new(chain.clone().http_provider());
    validate_provider_chain(&chain, &*provider).await?;
    let pool = PositionReader::new(chain, provider).pool(address).await?;
    print_pool(pool);
    Ok(())
}

async fn execute_position<C>(chain: C, command: PositionCommands) -> Result<()>
where
    C: Chain,
    <C::Network as Network>::ReceiptResponse: DecodableReceipt,
{
    let manager = create_manager(chain, command.okx_requirement()).await?;
    match command {
        PositionCommands::Open {
            token0,
            token1,
            pool_address,
            price_lower,
            price_upper,
            amount0_desired,
            amount1_desired,
            amount0_min,
            amount1_min,
            ..
        } => {
            let result = manager
                .open_position(OpenPositionParams {
                    token0,
                    token1,
                    pool_address,
                    price_lower,
                    price_upper,
                    amount0_desired,
                    amount1_desired,
                    amount0_min,
                    amount1_min,
                })
                .await?;
            println!(
                "Opened position {} in transaction {} (liquidity {})",
                result.token_id, result.transaction.tx_hash, result.liquidity
            );
            fail_if_strict_learn("open")?;
        }
        PositionCommands::Close { token_id, .. } => {
            let result = manager.close_position(token_id).await?;
            println!(
                "Closed and burned position {} in transaction {}",
                result.token_id, result.burned.tx_hash
            );
            fail_if_strict_learn("close")?;
        }
        PositionCommands::Collect { token_id, .. } => {
            let result = manager.collect_fees(token_id).await?;
            println!(
                "Collected token amounts {} and {} in transaction {}",
                result.amount0, result.amount1, result.transaction.tx_hash
            );
        }
        PositionCommands::Burn { token_id, .. } => {
            let result = manager.burn(token_id).await?;
            println!(
                "Burned position {token_id} in transaction {}",
                result.tx_hash
            );
        }
        PositionCommands::Fees { token_id, .. } => {
            print_fee_estimate(manager.estimate_fees(token_id).await?)
        }
    }
    Ok(())
}

/// After capital success is printed, surface Learn STRICT failures as a nonzero exit.
fn fail_if_strict_learn(op: &str) -> Result<()> {
    if let Some(message) = take_strict_failure() {
        eyre::bail!(
            "learn record failed after successful position {op} (APOGEE_LEARN_STRICT=1): {message}"
        );
    }
    Ok(())
}

async fn execute_swap<C>(chain: C, command: SwapCommands) -> Result<()>
where
    C: Chain,
    <C::Network as Network>::ReceiptResponse: DecodableReceipt,
{
    let manager = create_manager(chain, OkxRequirement::Required).await?;
    match command {
        SwapCommands::Exact {
            from_token,
            to_token,
            amount,
            ..
        } => {
            let result = manager.swap_exact(from_token, to_token, amount).await?;
            println!(
                "Swap confirmed in transaction {}",
                result.transaction.tx_hash
            );
        }
        SwapCommands::AllToSettlement { from_token, .. } => {
            match manager.swap_all_to_settlement(from_token).await? {
                Some(result) => println!(
                    "Swap confirmed in transaction {}",
                    result.transaction.tx_hash
                ),
                None => println!("No token balance to swap"),
            }
        }
    }
    Ok(())
}

async fn execute_strategy<C>(chain: C, command: StrategyCommands) -> Result<()>
where
    C: Chain,
    <C::Network as Network>::ReceiptResponse: DecodableReceipt,
{
    let manager = create_manager(chain, OkxRequirement::Required).await?;
    match command {
        StrategyCommands::StaticActive {
            token_id,
            pool_address,
            stop_loss_price,
            profit_taker_price,
            max_duration_minutes,
            ..
        } => {
            StaticActiveStrategy::execute(
                &manager,
                pool_address,
                token_id,
                stop_loss_price,
                profit_taker_price,
                max_duration_minutes,
            )
            .await
        }
        StrategyCommands::StaticInactive {
            token_id,
            pool_address,
            stop_loss_price,
            profit_taker_price,
            ..
        } => {
            StaticInactiveStrategy::execute(
                &manager,
                pool_address,
                token_id,
                stop_loss_price,
                profit_taker_price,
            )
            .await
        }
        StrategyCommands::Dynamic {
            token_id,
            pool_address,
            ..
        } => DynamicStrategy::execute(&manager, pool_address, token_id).await,
    }
}

async fn create_manager<C>(
    chain: C,
    okx_requirement: OkxRequirement,
) -> Result<PositionManager<C, impl Provider<C::Network>>>
where
    C: Chain,
    <C::Network as Network>::ReceiptResponse: DecodableReceipt,
{
    let wallet = WalletConfig::from_env()?;
    let provider = Arc::new(chain.clone().write_provider(wallet.signer));
    validate_provider_chain(&chain, &*provider).await?;
    let okx = match okx_requirement {
        OkxRequirement::None => None,
        OkxRequirement::Optional => OkxConfig::from_env_if_configured()?,
        OkxRequirement::Required => Some(OkxConfig::from_env()?),
    };
    PositionManager::new(
        chain,
        provider,
        wallet.address,
        SlippageBps::from_env()?,
        okx,
    )
}

#[derive(Clone, Copy)]
enum OkxRequirement {
    None,
    Optional,
    Required,
}

async fn check_named_chain(name: ChainName) -> Result<()> {
    match SupportedChain::from_name(name)? {
        SupportedChain::Arbitrum(chain) => check_chain(chain).await,
        SupportedChain::Base(chain) => check_chain(chain).await,
        SupportedChain::Bnb(chain) => check_chain(chain).await,
        SupportedChain::Ethereum(chain) => check_chain(chain).await,
        SupportedChain::Polygon(chain) => check_chain(chain).await,
    }
}

async fn check_chain<C: Chain>(chain: C) -> Result<()> {
    let provider = chain.clone().http_provider();
    validate_provider_chain(&chain, &provider).await?;
    let block = provider.get_block_number().await?;
    println!("{}: connected at block {block}", chain.metadata().name);
    Ok(())
}

fn print_pool(pool: PoolSnapshot) {
    println!("Pool: {}", pool.address);
    println!("Token0: {}", pool.token0);
    println!("Token1: {}", pool.token1);
    println!("Tick: {}", pool.tick);
    println!("sqrtPriceX96: {}", pool.sqrt_price_x96);
    println!("Fee tier: {}", pool.fee);
    println!("Liquidity: {}", pool.liquidity);
    println!("Tick spacing: {}", pool.tick_spacing);
}

fn print_fee_estimate(estimate: FeeEstimate) {
    println!("{}: {}", estimate.token0, estimate.amount0);
    println!("{}: {}", estimate.token1, estimate.amount1);
    match estimate.total_usd {
        Some(total) => println!("Estimated fees: ${total:.2}"),
        None => println!("Estimated fees in USD unavailable (one or more prices were unavailable)"),
    }
}
