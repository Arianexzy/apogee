use eyre::Result;

mod cli;
mod config;
mod dex;
mod protocol;

#[tokio::main]
async fn main() -> Result<()> {
    config::load_env();
    cli::run().await
}
