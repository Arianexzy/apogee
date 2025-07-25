use eyre::Result;

mod dex;
mod cli;
mod config;
mod protocol;

#[tokio::main]
async fn main() -> Result<()> {
    config::load_env();
    cli::run().await
}
