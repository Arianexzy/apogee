use alloy::{hex, signers::local::LocalSigner};
use eyre::Result;
use rand::thread_rng;
use serde::{Deserialize, Serialize};
use std::{env, fs, path::PathBuf};

#[derive(Debug, Serialize, Deserialize)]
pub struct KeystoreInfo {
    pub address: String,
    pub created: String,
}

pub struct KeystoreManager {
    keystore_dir: PathBuf,
}

impl KeystoreManager {
    pub fn new() -> Result<Self> {
        let keystore_dir = Self::get_keystore_dir()?;
        fs::create_dir_all(&keystore_dir)?;

        Ok(Self { keystore_dir })
    }

    fn get_keystore_dir() -> Result<PathBuf> {
        // Try to get from config first, fallback to default
        Ok(PathBuf::from("keystore"))
    }

    pub async fn create_keystore(
        &self,
        name: &str,
        private_key_str: &str,
        password: &str,
    ) -> Result<()> {
        let mut rng = thread_rng();

        // Remove 0x prefix if there
        let clean_key = private_key_str
            .strip_prefix("0x")
            .unwrap_or(private_key_str);

        let private_key: [u8; 32] = hex::decode(clean_key)?
            .try_into()
            .map_err(|_| eyre::eyre!("Invalid private key length"))?;

        let filename = format!("{}.json", name);

        // Encrypt and write keystore file
        let (wallet, _) = LocalSigner::encrypt_keystore(
            &self.keystore_dir,
            &mut rng,
            private_key,
            password.to_string(),
            Some(&filename),
        )?;
        
        let keystore_file_path = self.keystore_dir.join(&filename);
        
        // Verify the keystore works
        let recovered_wallet = LocalSigner::decrypt_keystore(&keystore_file_path, password)?;
        if wallet.address() != recovered_wallet.address() {
          return Err(eyre::eyre!("Keystore verfiication failed"));
        }
        
        println!("Created keystore for address: {}", wallet.address());
        println!("Saved to {:?}", keystore_file_path);
        
        Ok(())
    }
    
    pub fn list_keystores(&self) -> Result<Vec<String>> {
      let mut keystores = Vec::new();
      
      if !self.keystore_dir.exists() {
        return Ok(keystores);
      }
      
      for entry in fs::read_dir(&self.keystore_dir)? {
        let entry = entry?;
        let path = entry.path();
        
        if path.extension().and_then(|s| s.to_str()) == Some("json") {
          if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            keystores.push(stem.to_string());
          }
        }
      }
      
      keystores.sort();
      Ok(keystores)
    }
    
    
}
