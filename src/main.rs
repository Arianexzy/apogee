use eyre::Result;

mod cli;
mod config;
mod keystore;

#[tokio::main]
async fn main() -> Result<()> {
    dotenv::dotenv().ok();
    cli::run().await
}
