use eyre::Result;

mod api;
mod cli;
mod config;
mod dex;
mod protocol;
mod utils;

#[tokio::main]
async fn main() -> Result<()> {
    config::load_env();
    cli::run().await
}
