use crate::utils::constants::SLIPPAGE;
use alloy::{primitives::Address, signers::local::PrivateKeySigner};
use eyre::{Result, eyre};
use std::{env, path::PathBuf};

pub type Signer = PrivateKeySigner;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub wallet_address: Address,
    pub signer: Signer,
    pub slippage: String,
}

impl AppConfig {
    pub fn new() -> Result<Self> {
        println!("Loading config...");
        let signer = Self::load_signer()?;
        let wallet_address = signer.address();
        let slippage = Self::get_slippage();

        Ok(Self {
            wallet_address,
            signer,
            slippage,
        })
    }

    fn load_signer() -> Result<Signer> {
        let password = env::var("BANANA").map_err(|_| eyre!("BANANA is not set"))?;
        let keystore_name = env::var("KEYSTORE_NAME").unwrap_or_else(|_| "apogee".to_string());

        let keystore_dir = PathBuf::from("keystore");
        let path = keystore_dir.join(format!("{}.json", keystore_name));

        Ok(Signer::decrypt_keystore(path, password)?)
    }

    fn get_slippage() -> String {
        SLIPPAGE.to_string()
    }
}
