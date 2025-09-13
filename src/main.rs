use eyre::Result;

mod api;
mod cli;
mod config;
mod contracts;
mod dex;
mod utils;

#[tokio::main]
async fn main() -> Result<()> {
    config::load_env();
    cli::run().await
}
