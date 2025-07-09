use clap::{Parser, Subcommand};
use eyre::Result;

use super::commands::{
  keystore::KeystoreCommands,
  tasks::TasksCommands,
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
    Tasks(TasksCommands),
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
        Commands::Tasks(cmd) => TasksCommands::handle_task(cmd).await,
    }
}
