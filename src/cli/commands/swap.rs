use alloy::{
    network::Network,
    primitives::{Address, U256},
};
use clap::Subcommand;
use eyre::Result;

use crate::{
    chains::{Chain, SupportedChain, receipt::DecodableReceipt},
    cli::commands::common::{ChainArgs, OkxRequirement, create_manager},
};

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
