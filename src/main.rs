mod helpers;
use alloy::{
    network::TransactionBuilder,
    primitives::{
        U256, address,
        utils::{Unit, format_ether},
    },
    providers::{Provider, ProviderBuilder},
    rpc::types::TransactionRequest,
    signers::local::PrivateKeySigner,
};
use dotenv;
use helpers::keystore;
use std::error::Error;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    dotenv::dotenv().ok();
    let name = "apogee";
    let signer = keystore::retrieve_keystore_signer(name).unwrap();
    println!("{:?}", signer);
    Ok(())
}
