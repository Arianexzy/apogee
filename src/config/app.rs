use crate::cli::commands::keystore::KeystoreService;
use crate::utils::helpers::convert_string_address_to_alloy_address;
use alloy::{primitives::Address, signers::local::LocalSigner};
use k256::ecdsa::SigningKey;
use std::env;

pub type Signer = LocalSigner<SigningKey>;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub wallet_address: Address,
    pub signer: Signer,
}

impl AppConfig {
    pub fn new() -> Self {
        // TODO: I don't enjoy this unwrap() here...
        let keystore_service = KeystoreService::new().unwrap();
        let keystore_name = "apogee";

        let wallet_address =
            env::var("APOGEE_WALLET_ADDRESS").expect("APOGEE_WALLET_ADDRESS is not set");

        Self {
            wallet_address: convert_string_address_to_alloy_address(wallet_address),
            signer: keystore_service
                .load_signer_from_env(keystore_name)
                .unwrap(),
        }
    }

    pub fn get_password() -> String {
        env::var("BANANA").expect("BANANA not set in .env")
    }
}
