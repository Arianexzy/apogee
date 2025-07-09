use eyre::Result;

mod cli;
mod config;
mod chains {
    pub mod base;
    pub mod blast;
}

#[tokio::main]
async fn main() -> Result<()> {
    config::load_env();
    cli::run().await
}
