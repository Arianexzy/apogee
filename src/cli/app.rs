use std::path::PathBuf;

use clap::{ArgAction, Parser, Subcommand};
use eyre::Result;
use tracing_subscriber::EnvFilter;

use crate::{
    cli::commands::{
        doctor::DoctorArgs, keystore::KeystoreCommands, learn::LearnCommands, pool::PoolCommands,
        position::PositionCommands, risk::RiskArgs, screener::ScreenerArgs,
        strategy::StrategyCommands, swap::SwapCommands,
    },
    config,
};

#[derive(Debug, Parser)]
#[command(name = "apogee", about = "Multi-chain Uniswap V3 position management")]
#[command(version)]
pub struct Cli {
    /// Increase diagnostic verbosity (`-vv` enables trace output).
    #[arg(short, long, global = true, action = ArgAction::Count)]
    verbose: u8,

    /// Load environment settings from this file instead of `./.env`.
    #[arg(long, global = true, value_name = "PATH")]
    config: Option<PathBuf>,

    #[command(subcommand)]
    pub(crate) command: Commands,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Commands {
    /// Manage encrypted wallet keystores.
    #[command(subcommand)]
    Keystore(KeystoreCommands),
    /// Inspect Uniswap V3 pools.
    #[command(subcommand)]
    Pool(PoolCommands),
    /// Manage Uniswap V3 NFT positions.
    #[command(subcommand)]
    Position(PositionCommands),
    /// Execute OKX-routed token swaps.
    #[command(subcommand)]
    Swap(SwapCommands),
    /// Run long-lived position strategies.
    #[command(subcommand)]
    Strategy(StrategyCommands),
    /// Calculate pre-trade downside risk without network access.
    Risk(RiskArgs),
    /// Verify configured RPC endpoints.
    Doctor(DoctorArgs),
    /// Discover and rank Uniswap V3 pools from indexed market data (formerly `research`).
    Screener(ScreenerArgs),
    /// Inspect the Learn trade ledger (Select → Operate → Learn).
    #[command(subcommand)]
    Learn(LearnCommands),
}

pub async fn run() -> Result<()> {
    let cli = Cli::parse();
    config::load_env(cli.config.as_deref())?;
    init_logging(cli.verbose)?;

    match cli.command {
        Commands::Keystore(command) => command.handle(),
        Commands::Pool(command) => command.handle().await,
        Commands::Position(command) => command.handle().await,
        Commands::Swap(command) => command.handle().await,
        Commands::Strategy(command) => command.handle().await,
        Commands::Risk(arguments) => arguments.handle(),
        Commands::Doctor(arguments) => arguments.handle().await,
        Commands::Screener(arguments) => arguments.handle().await,
        Commands::Learn(command) => command.handle(),
    }
}

fn init_logging(verbosity: u8) -> Result<()> {
    let default_level = match verbosity {
        0 => "info",
        1 => "debug",
        _ => "trace",
    };
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_level));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(verbosity > 0)
        .without_time()
        .try_init()
        .map_err(|error| eyre::eyre!("failed to initialize logging: {error}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    #[test]
    fn risk_command_does_not_require_a_chain() {
        let cli = Cli::try_parse_from([
            "apogee",
            "risk",
            "--initial-size",
            "100",
            "--entry-price",
            "0.05",
            "--stop-price",
            "0.03",
            "--upper-price",
            "0.07",
        ]);
        assert!(cli.is_ok());
    }

    #[test]
    fn chain_commands_require_typed_chain_argument() {
        assert!(Cli::try_parse_from(["apogee", "pool", "inspect"]).is_err());
        assert!(
            Cli::try_parse_from([
                "apogee",
                "pool",
                "inspect",
                "--chain",
                "base",
                "--pool-address",
                "0x0000000000000000000000000000000000000001",
            ])
            .is_ok()
        );
    }

    #[test]
    fn screener_command_parses() {
        assert!(Cli::try_parse_from(["apogee", "screener", "--chain", "base"]).is_ok());
        assert!(Cli::try_parse_from(["apogee", "screener"]).is_ok());
    }

    #[test]
    fn learn_list_parses() {
        assert!(Cli::try_parse_from(["apogee", "learn", "list"]).is_ok());
    }

    #[test]
    fn learn_list_json_parses() {
        assert!(Cli::try_parse_from(["apogee", "learn", "list", "--json"]).is_ok());
    }

    #[test]
    fn learn_list_all_parses() {
        assert!(Cli::try_parse_from(["apogee", "learn", "list", "--all"]).is_ok());
    }

    #[test]
    fn learn_list_json_all_parses() {
        assert!(Cli::try_parse_from(["apogee", "learn", "list", "--json", "--all"]).is_ok());
    }

    #[test]
    fn existing_commands_still_parse_alongside_screener() {
        assert!(
            Cli::try_parse_from([
                "apogee",
                "risk",
                "--initial-size",
                "100",
                "--entry-price",
                "0.05",
                "--stop-price",
                "0.03",
                "--upper-price",
                "0.07",
            ])
            .is_ok()
        );
    }
}
