use crate::dex::base::uniswap_v3_dex::UniV3Manager;
use alloy::primitives::U256;
use clap::Subcommand;
use eyre::Result;

#[derive(Subcommand)]
pub enum LPCommands {
    CheckPosition,
    Rebalancer {
        #[arg(long)]
        token_id: U256,
    },
}

impl LPCommands {
    pub async fn handle_lp(cmd: LPCommands) -> Result<()> {
        let lp_service = LPService::new();

        match cmd {
            LPCommands::CheckPosition => lp_service.check_position().await?,
            LPCommands::Rebalancer { token_id } => lp_service.rebalancer(token_id).await?,
        };

        Ok(())
    }
}

pub struct LPService {
    uni_v3: UniV3Manager,
}

impl LPService {
    pub fn new() -> Self {
        Self {
            uni_v3: UniV3Manager::new().unwrap(),
        }
    }

    pub async fn check_position(&self) -> Result<()> {
        Ok(())
    }

    pub async fn rebalancer(&self, token_id: U256) -> Result<()> {
        self.uni_v3.rebalancer(token_id).await?;
        Ok(())
    }
}
