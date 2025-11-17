/*
Apogee - A parasitic fee accumulator for LP positions in Uniswap V3
*/

use eyre::Result;

mod api;
mod chains;
mod cli;
mod config;
mod contracts;
mod dex;
mod utils;

#[tokio::main]
async fn main() -> Result<()> {
    eprintln!("App starting at {}", chrono::Utc::now());

    if let Err(e) = config::load_env() {
        eprintln!("Failed to load env: {:?}", e);
        return Err(e);
    }

    if let Err(e) = cli::run().await {
        eprintln!("CLI error: {:?}", e);
        return Err(e);
    }

    Ok(())
}
