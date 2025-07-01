use eyre::Result;
use std::io::{self, Write};

use crate::cli::{ConfigCommands, KeystoreCommands};
use crate::keystore_manager::KeystoreManager;
use crate::config::Config;

pub async fn handle_keystore_command(cmd: KeystoreCommands) -> Result<()> {
  let keystore_manager = KeystoreManager::new()?;

  match cmd {
      KeystoreCommands::Create { name, private_key, password } => {
          let private_key = match private_key {
              Some(key) => key,
              None => {
                  print!("Enter private key (without 0x prefix): ");
                  io::stdout().flush()?;
                  let mut input = String::new();
                  io::stdin().read_line(&mut input)?;
                  input.trim().to_string()
              }
          };

          let password = match password {
              Some(pwd) => pwd,
              None => {
                  print!("Enter password: ");
                  io::stdout().flush()?;
                  let mut input = String::new();
                  io::stdin().read_line(&mut input)?;
                  input.trim().to_string()
              }
          };

          keystore_manager.create_keystore(&name, &private_key, &password).await?;
          println!("✅ Keystore '{}' created successfully", name);
      }

    KeystoreCommands::List => {
      let keystores = keystore_manager.list_keystores()?;
      if keystores.is_empty() {
        println!("No keystores found");
      } else {
        println!("Available Keystores: ");
        for keystore in keystores {
          println!("  • {}", keystore);
        }
      }
    }
    
    KeystoreCommands::Info { name } => {
      let info = keystore_manager.get_keystore_info(&name)?;
      println!("Keystore: {}", name);
      println!("Address: {}", info.address);
      println!("Created: {}", info.created);
    }
    
    KeystoreCommands::Delete { name, force } => {
      println!("TODO: implement function");
    }
  }
  
  Ok(())
}

pub async fn handle_config_command(cmd: ConfigCommands) -> Result<()> {
  match cmd {
    ConfigCommands::Init => {
      Config::init()?;
      println!("✅ Configuration initialized");
    }
    
    ConfigCommands::Show => {
      let config = Config::load()?;
      println!("Configuration:");
      println!("  Default keystore: {:?}", config.default_keystore);
      println!("  Keystore directory: {:?}", config.keystore_dir);
    }
    
    ConfigCommands::SetDefault { name } => {
      println!("TODO: implement function");
    }
  }
}