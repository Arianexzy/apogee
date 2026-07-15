use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

use alloy::{hex, signers::local::PrivateKeySigner};
use chrono::{DateTime, SecondsFormat, Utc};
use clap::Subcommand;
use eyre::{Context, Result};
use rand::{Rng, thread_rng};
use serde::{Deserialize, Serialize};

use crate::config::app::validate_keystore_name;

#[derive(Debug, Subcommand)]
pub enum KeystoreCommands {
    Create {
        name: String,
        #[arg(long)]
        private_key: Option<String>,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        force: bool,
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
    pub fn handle(self) -> Result<()> {
        let service = KeystoreService::new()?;
        match self {
            Self::Create {
                name,
                private_key,
                password,
                force,
            } => {
                let key = private_key.map_or_else(prompt_private_key, Ok)?;
                let password = password.map_or_else(prompt_password, Ok)?;
                let address = service.create(&name, &key, &password, force)?;
                println!("Created keystore '{name}' for {address}");
            }
            Self::List => {
                for name in service.list()? {
                    println!("{name}");
                }
            }
            Self::Info { name } => {
                let info = service.info(&name)?;
                println!("Name: {name}");
                println!("Address: {}", info.address);
                println!("Created: {}", info.created);
            }
            Self::Delete { name, force } => {
                if force || confirm_delete(&name)? {
                    service.delete(&name)?;
                    println!("Deleted keystore '{name}'");
                } else {
                    println!("Cancelled");
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeystoreInfo {
    pub address: String,
    pub created: String,
}

pub struct KeystoreService {
    dir: PathBuf,
}

impl KeystoreService {
    pub fn new() -> Result<Self> {
        Self::at("keystore")
    }

    pub fn at(path: impl AsRef<Path>) -> Result<Self> {
        let dir = path.as_ref().to_path_buf();
        fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    pub fn create(
        &self,
        name: &str,
        private_key: &str,
        password: &str,
        force: bool,
    ) -> Result<alloy::primitives::Address> {
        validate_keystore_name(name)?;
        let target = self.keystore_path(name)?;
        if target.exists() && !force {
            eyre::bail!("keystore '{name}' already exists; pass --force to replace it");
        }
        if password.is_empty() {
            eyre::bail!("keystore password must not be empty");
        }

        let clean_key = private_key.strip_prefix("0x").unwrap_or(private_key);
        let key_bytes: [u8; 32] = hex::decode(clean_key)?
            .try_into()
            .map_err(|_| eyre::eyre!("private key must contain exactly 32 bytes"))?;
        let temporary_name = format!(".{name}.{:016x}.tmp", thread_rng().r#gen::<u64>());
        let temporary_path = self.dir.join(&temporary_name);
        let mut rng = thread_rng();
        let encrypted = PrivateKeySigner::encrypt_keystore(
            &self.dir,
            &mut rng,
            key_bytes,
            password,
            Some(&temporary_name),
        );
        let (wallet, _) = match encrypted {
            Ok(encrypted) => encrypted,
            Err(error) => {
                let _ = fs::remove_file(&temporary_path);
                return Err(error).wrap_err("failed to encrypt keystore");
            }
        };

        let recovered = PrivateKeySigner::decrypt_keystore(&temporary_path, password);
        let recovered = match recovered {
            Ok(recovered) => recovered,
            Err(error) => {
                let _ = fs::remove_file(&temporary_path);
                return Err(error).wrap_err("keystore verification failed");
            }
        };
        if wallet.address() != recovered.address() {
            let _ = fs::remove_file(&temporary_path);
            eyre::bail!("keystore verification returned a different wallet address");
        }
        if let Err(error) = secure_permissions(&temporary_path) {
            let _ = fs::remove_file(&temporary_path);
            return Err(error).wrap_err("failed to secure temporary keystore permissions");
        }

        if let Err(error) = replace_file(&temporary_path, &target) {
            let _ = fs::remove_file(&temporary_path);
            return Err(error).wrap_err("failed to install verified keystore");
        }
        Ok(wallet.address())
    }

    pub fn list(&self) -> Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let path = entry?.path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
                continue;
            }
            if let Some(name) = path.file_stem().and_then(|stem| stem.to_str()) {
                names.push(name.to_owned());
            }
        }
        names.sort_unstable();
        Ok(names)
    }

    pub fn info(&self, name: &str) -> Result<KeystoreInfo> {
        let path = self.keystore_path(name)?;
        let contents = fs::read_to_string(&path)
            .wrap_err_with(|| format!("keystore '{name}' was not found"))?;
        let data: serde_json::Value = serde_json::from_str(&contents)?;
        let address = data
            .get("address")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| eyre::eyre!("keystore does not contain an address"))?;
        let address = address
            .parse::<alloy::primitives::Address>()
            .wrap_err("keystore contains an invalid address")?;
        let metadata = fs::metadata(path)?;
        let created = metadata
            .created()
            .or_else(|_| metadata.modified())
            .map(format_system_time)
            .unwrap_or_else(|_| "unknown".to_string());
        Ok(KeystoreInfo {
            address: address.to_string(),
            created,
        })
    }

    pub fn delete(&self, name: &str) -> Result<()> {
        let path = self.keystore_path(name)?;
        fs::remove_file(path).wrap_err_with(|| format!("keystore '{name}' was not found"))
    }

    fn keystore_path(&self, name: &str) -> Result<PathBuf> {
        validate_keystore_name(name)?;
        Ok(self.dir.join(format!("{name}.json")))
    }
}

fn prompt_private_key() -> Result<String> {
    print!("Private key (input hidden): ");
    io::stdout().flush()?;
    Ok(rpassword::read_password()?.trim().to_string())
}

fn prompt_password() -> Result<String> {
    print!("Keystore password: ");
    io::stdout().flush()?;
    Ok(rpassword::read_password()?)
}

fn format_system_time(time: SystemTime) -> String {
    DateTime::<Utc>::from(time).to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn confirm_delete(name: &str) -> Result<bool> {
    print!("Delete keystore '{name}'? (y/N): ");
    io::stdout().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    Ok(input.trim().eq_ignore_ascii_case("y") || input.trim().eq_ignore_ascii_case("yes"))
}

#[cfg(unix)]
fn secure_permissions(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(())
}

#[cfg(not(unix))]
fn secure_permissions(_path: &Path) -> Result<()> {
    Ok(())
}

#[cfg(unix)]
fn replace_file(source: &Path, target: &Path) -> Result<()> {
    fs::rename(source, target)?;
    Ok(())
}

#[cfg(not(unix))]
fn replace_file(source: &Path, target: &Path) -> Result<()> {
    if target.exists() {
        fs::remove_file(target)?;
    }
    fs::rename(source, target)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;
    use std::time::UNIX_EPOCH;

    use tempfile::tempdir;

    use super::*;

    #[test]
    fn creates_lists_and_reads_a_keystore() {
        let directory = tempdir().expect("temporary directory");
        let service = KeystoreService::at(directory.path()).expect("service");
        let private_key = hex::encode([1_u8; 32]);
        let address = service
            .create("wallet_01", &private_key, "password", false)
            .expect("create");

        assert_eq!(service.list().expect("list"), vec!["wallet_01"]);
        assert_eq!(
            service.info("wallet_01").expect("info").address,
            address.to_string()
        );
        assert!(
            service
                .create("wallet_01", &private_key, "password", false)
                .is_err()
        );

        let replacement = service
            .create("wallet_01", &hex::encode([2_u8; 32]), "password", true)
            .expect("replace");
        assert_ne!(replacement, address);
        assert_eq!(
            service.info("wallet_01").expect("replacement info").address,
            replacement.to_string()
        );
    }

    #[test]
    fn formats_keystore_timestamps_as_utc_rfc3339() {
        assert_eq!(format_system_time(UNIX_EPOCH), "1970-01-01T00:00:00Z");
    }

    #[test]
    fn decrypts_existing_geth_v3_keystore() {
        // Fixed Web3 Secret Storage v3/PBKDF2 fixture. Keeping this independent
        // from the current writer catches compatibility regressions on upgrade.
        const KEYSTORE: &str = r#"{
            "address": "0000000000000000000000000000000000000000",
            "crypto": {
                "cipher": "aes-128-ctr",
                "cipherparams": { "iv": "6087dab2f9fdbbfaddc31a909735c1e6" },
                "ciphertext": "5318b4d5bcd28de64ee5559e671353e16f075ecae9f99c7a79a38af5f869aa46",
                "kdf": "pbkdf2",
                "kdfparams": {
                    "c": 262144,
                    "dklen": 32,
                    "prf": "hmac-sha256",
                    "salt": "ae3cd4e7013836a3df6bd7241b12db061dbe2c6785853cce422d148a624ce0bd"
                },
                "mac": "517ead924a9d0dc3124507e3393d175ce3ff7c1e96529c6c555ce9e51205e9b2"
            },
            "id": "3198bc9c-6672-5ab3-d995-4942343ae5b6",
            "version": 3
        }"#;
        const PRIVATE_KEY: &str =
            "7a28b5ba57c53603b0b07b56bba752f7784bf506fa95edc395f5cf6c7514fe9d";

        let directory = tempdir().expect("temporary directory");
        let path = directory.path().join("legacy.json");
        fs::write(&path, KEYSTORE).expect("write fixture");

        let recovered =
            PrivateKeySigner::decrypt_keystore(path, "testpassword").expect("decrypt fixture");
        let expected = PrivateKeySigner::from_str(PRIVATE_KEY).expect("valid fixture key");
        assert_eq!(recovered.address(), expected.address());
    }
}
