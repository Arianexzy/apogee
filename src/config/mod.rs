use std::{
    env,
    path::{Path, PathBuf},
};

use eyre::{Context, Result};

pub mod app;
pub mod constants;
pub mod okx;
pub mod the_graph;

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

/// Read a required non-empty environment variable.
pub(crate) fn required_env(name: &str) -> Result<String> {
    let value = env::var(name).wrap_err_with(|| format!("{name} is not set"))?;
    if value.trim().is_empty() {
        eyre::bail!("{name} is empty");
    }
    Ok(value)
}
