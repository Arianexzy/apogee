use clap::{Parser, Subcommand};
use eyre::Result;

use super::commands::{
    keystore::KeystoreCommands, lp::LPCommands, okx::OkxCommands, tasks::TaskCommands,
};

#[derive(Parser)]
#[command(name = "apogee")]
#[command(about = "A DeFi infrastructure toolkit")]
#[command(version)]
pub struct Cli {
    #[command(subcommand)]
    command: Commands,

    #[arg(short, long, global = true)]
    verbose: bool,

    #[arg(short, long, global = true)]
    config_path: Option<String>,
}

#[derive(Subcommand)]
pub enum Commands {
    #[command(subcommand)]
    Keystore(KeystoreCommands),

    #[command(subcommand)]
    Task(TaskCommands),

    #[command(subcommand)]
    Lp(LPCommands),

    #[command(subcommand)]
    Okx(OkxCommands),

    // #[command(subcommand)]
    // Test(TestCommands),
}

pub async fn run() -> Result<()> {
  let cli = Cli::parse();

    if cli.verbose {
        env_logger::Builder::from_default_env()
            .filter_level(log::LevelFilter::Debug)
            .init();
    }

    match cli.command {
        Commands::Keystore(cmd) => KeystoreCommands::handle_keystore(cmd).await,
        Commands::Task(cmd) => TaskCommands::handle_task(cmd).await,
        Commands::Lp(cmd) => LPCommands::handle_lp(cmd).await,
        Commands::Okx(cmd) => OkxCommands::handle_okx(cmd).await,
    }
}
