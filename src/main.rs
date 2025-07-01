use eyre::Result;

mod cli;
mod commands;
mod config;
mod keystore_manager;

#[tokio::main]
async fn main() -> Result<()> {
    dotenv::dotenv().ok();
    cli::run().await
}
