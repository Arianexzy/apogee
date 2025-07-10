use eyre::Result;

mod chains;
mod cli;
mod config;
mod protocol;

#[tokio::main]
async fn main() -> Result<()> {
    config::load_env();
    cli::run().await
}
