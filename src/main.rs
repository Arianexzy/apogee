use eyre::Result;

mod cli;
mod config;
mod chains {
  pub mod base;
}

#[tokio::main]
async fn main() -> Result<()> {
  config::load_env();
  cli::run().await
}
