use crate::utils::helpers::convert_string_address_to_alloy_address;
use alloy::{primitives::Address, signers::local::PrivateKeySigner};
use eyre::{Result, eyre};
use std::{env, path::PathBuf};

pub type Signer = PrivateKeySigner;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub wallet_address: Address,
    pub signer: Signer,
}

impl AppConfig {
    pub fn new() -> Result<Self> {
        let wallet_address = Self::get_wallet_address()?;
        let signer = Self::load_signer_from_env()?;

        Ok(Self {
            wallet_address,
            signer,
        })
    }

    fn load_signer_from_env() -> Result<Signer> {
        let password = Self::get_password()?;
        Self::load_signer(&password)
    }

    fn load_signer(password: &str) -> Result<Signer> {
        let path = Self::get_keystore_path();
        let signer = Signer::decrypt_keystore(path, password)?;
        Ok(signer)
    }

    fn get_password() -> Result<String> {
        env::var("BANANA").map_err(|_| eyre!("BANANA is not set"))
    }

    fn get_wallet_address() -> Result<Address> {
        let wallet = env::var("APOGEE_WALLET_ADDRESS")
            .map_err(|_| eyre!("APOGEE_WALLET_ADDRESS is not set"));
        convert_string_address_to_alloy_address(wallet?)
    }

    fn get_keystore_path() -> PathBuf {
        let keystore_dir = PathBuf::from("keystore");
        keystore_dir.join(format!("{}.json", Self::get_keystore_name()))
    }

    fn get_keystore_name() -> String {
        env::var("APOGEE_KEYSTORE_NAME").unwrap_or_else(|_| "apogee".to_string())
    }
}
