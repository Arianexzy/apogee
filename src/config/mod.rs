use eyre::Result;

pub mod app;
pub mod chains;
pub mod external_apis;

pub fn load_env() -> Result<()> {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let env_path = std::path::Path::new(manifest_dir).join(".env");
    dotenvy::from_path(env_path).ok();

    Ok(())
}
