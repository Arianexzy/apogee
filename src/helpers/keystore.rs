use std::{env, fs, path::PathBuf};

use alloy::{primitives::hex, signers::local::LocalSigner};
use eyre::{Result, WrapErr};
use k256::ecdsa::SigningKey;
use rand::thread_rng;

pub async fn create_keystore(name: &str) -> Result<()> {
    let mut rng = thread_rng();

    let private_key_str = env::var("PRIVATE_KEY").expect("PRIVATE_KEY not set");
    let private_key: [u8; 32] = hex::decode(private_key_str)?
        .try_into()
        .expect("Invalid private key length");

    let password = env::var("PASSWORD").expect("PASSWORD not set");

    // Ensure the keystore directory exists
    let output_dir = PathBuf::from("keystore");
    fs::create_dir_all(&output_dir)?;

    let filename = format!("{name}.json");

    // Encrypt and write keystore file
    let (wallet, _) = LocalSigner::encrypt_keystore(
        &output_dir,
        &mut rng,
        private_key,
        password.clone(),
        Some(&filename),
    )?;

    let keystore_file_path = output_dir.join(&filename);

    println!(
        "Wrote keystore for {} to {:?}",
        wallet.address(),
        keystore_file_path
    );

    // Read and verify the keystore file
    let recovered_wallet = LocalSigner::decrypt_keystore(keystore_file_path.clone(), &password)?;

    println!(
        "Read keystore from {:?}, recovered address: {}",
        keystore_file_path,
        recovered_wallet.address()
    );

    assert_eq!(wallet.address(), recovered_wallet.address());

    // Show raw contents for debugging
    let contents = fs::read_to_string(&keystore_file_path)?;
    println!("Keystore file contents: {contents:?}");

    Ok(())
}

pub fn retrieve_keystore_signer(name: &str) -> Result<LocalSigner<SigningKey>> {
    let password = env::var("PASSWORD").wrap_err("PASSWORD not set in .env")?;
    let keystore_file_path =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR")?).join(format!("keystore/{name}.json"));
    let signer = LocalSigner::decrypt_keystore(keystore_file_path, password)
        .wrap_err("Failed to decrypt keystore")?;

    Ok(signer)
}
