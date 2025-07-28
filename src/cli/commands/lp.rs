use clap::Subcommand;
use eyre::Result;

#[derive(Subcommand)]
pub enum LPCommands {
    CheckPosition,
}

impl LPCommands {
    pub async fn handle_lp(cmd: LPCommands) -> Result<()> {
        let lp_service = LPService::new();

        match cmd {
            LPCommands::CheckPosition => lp_service.check_position().await?,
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
}
