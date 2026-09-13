use alloy::{
    network::Network,
    primitives::{Address, U256},
};
use clap::Subcommand;
use eyre::Result;

use crate::{
    chains::{Chain, SupportedChain, receipt::DecodableReceipt},
    cli::commands::common::{ChainArgs, OkxRequirement, create_manager},
    dex::uniswap_v3::strategies::{
        dynamic::DynamicStrategy, static_active::StaticActiveStrategy,
        static_inactive::StaticInactiveStrategy,
    },
};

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
