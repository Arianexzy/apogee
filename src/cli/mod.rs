use clap::{Parser, Subcommand};
use eyre::Result;

use crate::commands::*;

#[derive(Parser)]
#[command(name = "apogee")]
#[command(about = "A DeFi infrastructure toolkit")]
#[command(version)]
pub struct Cli {
  #[command(subcommand)]
  command: Commands,
  
  /// Enable verbose logging
  #[arg(short, long, global = true)]
  verbose: bool,

  /// Configuration file path (overrides default)
  #[arg(short, long, global = true)]
  config_path: Option<String>,
}

#[derive(Subcommand)]
pub enum Commands {
  /// Keystore management commands
  #[command(subcommand)]
  Keystore(KeystoreCommands),
  
  /// Configuration commands
  #[command(subcommand)]
  Config(ConfigCommands),
}

#[derive(Subcommand)]
pub enum KeystoreCommands {
  Create {
    name: String,
    #[arg(long)]
    private_key: Option<String>,
    #[arg(long)]
    password: Option<String>,
  },
  List,
  Info {
    name: String,
  },
  Delete {
    name: String,
    /// Skip confirmation prompt
    #[arg(long)]
    force: bool,
  },
}

#[derive(Subcommand)]
pub enum ConfigCommands {
  Init,
  Show,
  SetDefault {
    name: String,
  },
}

pub async fn run() -> Result<()> {
  let cli = Cli::parse();
  
  // Set up logging
  if cli.verbose {
    env_logger::Builder::from_default_env()
        .filter_level(log::LevelFilter::Debug)
        .init();
  }
  
  match cli.command {
    Commands::Keystore(cmd) => handle_keystore_command(cmd).await,
    Commands::Config(cmd) => handle_config_command(cmd).await,
  }
}