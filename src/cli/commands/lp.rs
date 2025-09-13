use crate::dex::base::uniswap_v3_dex::UniV3Controller;
use alloy::primitives::{Address, U256};
use clap::Subcommand;
use eyre::Result;

#[derive(Subcommand)]
pub enum LPCommands {
    CheckPool {
        #[arg(long)]
        pool_address: Address,
    },
    Rebalancer {
        #[arg(long)]
        token_id: U256,
        #[arg(long)]
        pool_address: Address,
    },
}

impl LPCommands {
    pub async fn handle_lp(cmd: LPCommands) -> Result<()> {
        let controller = UniV3Controller::new()?.with_write_provider().await?;

        match cmd {
            LPCommands::CheckPool { pool_address } => {
                controller.check_pool_data(pool_address).await?
            }
            LPCommands::Rebalancer {
                pool_address,
                token_id,
            } => controller.rebalancer(pool_address, token_id).await?,
        };

        Ok(())
    }
}
