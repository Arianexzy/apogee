use eyre::Result;
use lazy_static::lazy_static;

use crate::config::app::AppConfig;

pub mod app;
pub mod chains;
pub mod external_apis;

lazy_static! {
  /// Global, lazy-loaded app config
  /// Use as `&APP_CONFIG` to borrow
  pub static ref APP_CONFIG: AppConfig = AppConfig::new().unwrap();
}

pub fn load_env() -> Result<()> {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let env_path = std::path::Path::new(manifest_dir).join(".env");
    dotenvy::from_path(env_path).ok();

    Ok(())
}
