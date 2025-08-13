use alloy::{primitives::Address, signers::local::LocalSigner};
use k256::ecdsa::SigningKey;

use crate::{
    cli::commands::keystore::{self, KeystoreService},
    config::get_apogee_wallet_address,
};

#[derive(Clone)]
pub struct Signer {
    pub wallet_address: Address,
    pub signing_key: LocalSigner<SigningKey>,
}

impl Signer {
    pub fn new() -> Self {
        let keystore_service = KeystoreService::new().unwrap();
        let keystore_name = "apogee";
        Self {
            wallet_address: get_apogee_wallet_address(),
            signing_key: keystore_service
                .load_signer_from_env(keystore_name)
                .unwrap(),
        }
    }
}
