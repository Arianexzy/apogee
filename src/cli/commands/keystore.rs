use crate::config::app::{self, AppConfig};
use alloy::{hex, signers::local::LocalSigner};
use clap::Subcommand;
use eyre::{Context, Result};
use k256::ecdsa::SigningKey;
use rand::thread_rng;
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::{fs, path::PathBuf};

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

impl KeystoreCommands {
    pub async fn handle_keystore(self) -> Result<()> {
        let keystore_service = KeystoreService::new()?;

        match self {
            KeystoreCommands::Create {
                name,
                private_key,
                password,
            } => {
                let key = Self::get_private_key(private_key)?;
                let pwd = Self::get_password(password)?;

                keystore_service.create(&name, &key, &pwd).await?;
                println!("✅ Keystore '{}' created", name);
            }

            KeystoreCommands::List => {
                let keystores = keystore_service.list()?;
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
                let info = keystore_service.info(&name)?;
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
                keystore_service.delete(&name)?;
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
}

#[derive(Debug, Serialize, Deserialize)]
pub struct KeystoreInfo {
    pub address: String,
    pub created: String,
}

pub struct KeystoreService {
    dir: PathBuf,
}

impl KeystoreService {
    pub fn new() -> Result<Self> {
        let dir = PathBuf::from("keystore");
        fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    pub async fn create(&self, name: &str, private_key: &str, password: &str) -> Result<()> {
        let clean_key = private_key.strip_prefix("0x").unwrap_or(private_key);
        let key_bytes: [u8; 32] = hex::decode(clean_key)?
            .try_into()
            .map_err(|_| eyre::eyre!("Invalid private key length"))?;

        let filename = format!("{}.json", name);
        let mut rng = thread_rng();

        let (wallet, _) = LocalSigner::encrypt_keystore(
            &self.dir,
            &mut rng,
            key_bytes,
            password.to_string(),
            Some(&filename),
        )?;

        // Verify it works
        let path = self.dir.join(&filename);
        let recovered = LocalSigner::decrypt_keystore(&path, password)?;

        if wallet.address() != recovered.address() {
            return Err(eyre::eyre!("Keystore verification failed"));
        }

        Ok(())
    }

    pub fn list(&self) -> Result<Vec<String>> {
        let mut names = Vec::new();

        if !self.dir.exists() {
            return Ok(names);
        }

        for entry in fs::read_dir(&self.dir)? {
            let path = entry?.path();
            if path.extension().and_then(|s| s.to_str()) == Some("json") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    names.push(stem.to_string());
                }
            }
        }

        names.sort();
        Ok(names)
    }

    pub fn info(&self, name: &str) -> Result<KeystoreInfo> {
        let path = self.keystore_path(name);

        if !path.exists() {
            return Err(eyre::eyre!("Keystore '{}' not found", name));
        }

        let contents = fs::read_to_string(&path)?;
        let data: serde_json::Value = serde_json::from_str(&contents)?;

        let address = data["address"]
            .as_str()
            .ok_or_else(|| eyre::eyre!("Invalid keystore format"))?;

        let metadata = fs::metadata(&path)?;
        let created = format!("{:?}", metadata.created()?);

        Ok(KeystoreInfo {
            address: format!("0x{}", address),
            created,
        })
    }

    pub fn delete(&self, name: &str) -> Result<()> {
        let path = self.keystore_path(name);

        if !path.exists() {
            return Err(eyre::eyre!("Keystore '{}' not found", name));
        }

        fs::remove_file(path)?;
        Ok(())
    }

    pub fn load_signer(&self, name: &str, password: &str) -> Result<LocalSigner<SigningKey>> {
        let path = self.keystore_path(name);
        let signer =
            LocalSigner::decrypt_keystore(path, password).wrap_err("Failed to decrypt keystore")?;
        Ok(signer)
    }

    pub fn load_signer_from_env(&self, name: &str) -> Result<LocalSigner<SigningKey>> {
        let password = AppConfig::get_password();
        self.load_signer(name, &password)
    }

    fn keystore_path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{}.json", name))
    }
}
