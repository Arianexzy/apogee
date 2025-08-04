use alloy::primitives::U256;
use clap::Subcommand;
use eyre::Result;
use crate::dex::base;

#[derive(Subcommand)]
pub enum LPCommands {
    CheckPosition,
    Rebalancer,
}

impl LPCommands {
    pub async fn handle_lp(cmd: LPCommands) -> Result<()> {
        let lp_service = LPService::new();

        match cmd {
            LPCommands::CheckPosition => lp_service.check_position().await?,
            LPCommands::Rebalancer => lp_service.rebalancer().await?,
        };

        Ok(())
    }
}

pub struct LPService {}

impl LPService {
  pub fn new() -> Self {
    Self {}
  }
  
  pub async fn check_position(&self) -> Result<()> {
    Ok(())
  }
  
  pub async fn rebalancer(&self) -> Result<()> {
    let token_id: U256 = U256::from(3678349);
    base::uniswap_v3_dex::rebalancer(token_id).await?;
    Ok(())
  }
}
