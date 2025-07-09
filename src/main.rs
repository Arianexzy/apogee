use eyre::Result;

mod cli;
mod config;
mod chains {
    pub mod base;
    pub mod blast;
    pub mod ethereum;
}
mod dex;

#[tokio::main]
async fn main() -> Result<()> {
    config::load_env();
    cli::run().await
}
