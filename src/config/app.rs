use crate::utils::{constants::SLIPPAGE, helpers::convert_string_address_to_alloy_address};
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
        let wallet_address = Self::get_wallet_address()?;
        let signer = Self::load_signer()?;
        let slippage = Self::get_slippage();

        Ok(Self {
            wallet_address,
            signer,
            slippage,
        })
    }

    fn get_wallet_address() -> Result<Address> {
        let wallet = env::var("APOGEE_WALLET_ADDRESS")
            .map_err(|_| eyre!("APOGEE_WALLET_ADDRESS is not set"));
        convert_string_address_to_alloy_address(wallet?)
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
