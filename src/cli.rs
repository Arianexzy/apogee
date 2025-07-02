use clap::{Parser, Subcommand};
use eyre::Result;
use std::io::{self, Write};

use crate::keystore::KeystoreManager;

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
        #[arg(long)]
        force: bool,
    },
}

pub async fn run() -> Result<()> {
    let cli = Cli::parse();

    if cli.verbose {
        env_logger::Builder::from_default_env()
            .filter_level(log::LevelFilter::Debug)
            .init();
    }

    match cli.command {
        Commands::Keystore(cmd) => handle_keystore(cmd).await,
    }
}

async fn handle_keystore(cmd: KeystoreCommands) -> Result<()> {
    let manager = KeystoreManager::new()?;

    match cmd {
        KeystoreCommands::Create {
            name,
            private_key,
            password,
        } => {
            let key = get_private_key(private_key)?;
            let pwd = get_password(password)?;

            manager.create(&name, &key, &pwd).await?;
            println!("✅ Keystore '{}' created", name);
        }

        KeystoreCommands::List => {
            let keystores = manager.list()?;
            if keystores.is_empty() {
                println!("No keystores found");
            } else {
                println!("Keystores:");
                for name in keystores {
                    println!("  • {}", name);
                }
            }
        }

        KeystoreCommands::Info { name } => {
            let info = manager.info(&name)?;
            println!("Keystore: {}", name);
            println!("Address: {}", info.address);
            println!("Created: {}", info.created);
        }

        KeystoreCommands::Delete { name, force } => {
            if !force {
                print!("Delete keystore '{}'? (y/N): ", name);
                io::stdout().flush()?;
                let mut input = String::new();
                io::stdin().read_line(&mut input)?;
                if !input.trim().to_lowercase().starts_with('y') {
                    println!("Cancelled");
                    return Ok(());
                }
            }
            manager.delete(&name)?;
            println!("✅ Keystore '{}' deleted", name);
        }
    }

    Ok(())
}

fn get_private_key(key: Option<String>) -> Result<String> {
    match key {
        Some(k) => Ok(k),
        None => {
            use rpassword::read_password;
            print!("Private key (without 0x): ");
            io::stdout().flush()?;
            let input = read_password()?;
            Ok(input.trim().to_string())
        }
    }
}

fn get_password(password: Option<String>) -> Result<String> {
    match password {
        Some(p) => Ok(p),
        None => {
            use rpassword::read_password;
            print!("Password: ");
            io::stdout().flush()?;
            let input = read_password()?;
            Ok(input.trim().to_string())
        }
    }
}
