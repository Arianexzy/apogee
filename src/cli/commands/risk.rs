use clap::Args;
use eyre::Result;

use crate::utils::calculate_risk::calculate_risk;

#[derive(Debug, Args)]
pub struct RiskArgs {
    #[arg(long)]
    initial_size: f64,
    #[arg(long)]
    entry_price: f64,
    #[arg(long)]
    stop_price: f64,
    #[arg(long)]
    upper_price: f64,
    #[arg(long)]
    base_is_token0: bool,
}

impl RiskArgs {
    pub fn handle(self) -> Result<()> {
        let analysis = calculate_risk(
            self.initial_size,
            self.entry_price,
            self.stop_price,
            self.upper_price,
            self.base_is_token0,
        )?;
        println!("Final base at stop: {:.6}", analysis.final_base_at_stop);
        println!(
            "Estimated loss: {:.6}",
            analysis.initial_position_size - analysis.final_base_at_stop
        );
        println!("Risk: {:.2}%", analysis.risk_percent);
        Ok(())
    }
}
