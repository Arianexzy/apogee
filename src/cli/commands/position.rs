use alloy::{
    network::Network,
    primitives::{Address, U256},
};
use clap::Subcommand;
use eyre::Result;

use crate::{
    chains::{Chain, ChainName, SupportedChain, receipt::DecodableReceipt},
    cli::commands::common::{ChainArgs, OkxRequirement, create_manager},
    dex::uniswap_v3::types::{FeeEstimate, OpenPositionParams},
    learn::take_strict_failure,
};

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

fn print_fee_estimate(estimate: FeeEstimate) {
    println!("{}: {}", estimate.token0, estimate.amount0);
    println!("{}: {}", estimate.token1, estimate.amount1);
    match estimate.total_usd {
        Some(total) => println!("Estimated fees: ${total:.2}"),
        None => println!("Estimated fees in USD unavailable (one or more prices were unavailable)"),
    }
}
