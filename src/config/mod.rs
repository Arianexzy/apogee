use std::path::{Path, PathBuf};

use eyre::{Context, Result};

pub mod app;
pub mod constants;
pub mod external_apis;

/// Loads environment variables from an explicit file or from `./.env` when present.
pub fn load_env(config_path: Option<&Path>) -> Result<()> {
    let (path, required) = match config_path {
        Some(path) => (path.to_path_buf(), true),
        None => (PathBuf::from(".env"), false),
    };

    if !path.exists() {
        if required {
            eyre::bail!("configuration file does not exist: {}", path.display());
        }
        return Ok(());
    }

    dotenvy::from_path_override(&path)
        .wrap_err_with(|| format!("failed to load configuration from {}", path.display()))?;
    Ok(())
}
