//! Versionable TOML screening policy for pool research.
//!
//! Criteria live here (and in policy files), not on CLI flags. Thresholds are
//! absolute window totals for the chosen lookback — retune when lookback changes.

use std::{fs, path::Path};

use eyre::{Context, Result};
use serde::Deserialize;

/// Default relative path shipped in the repository.
pub const DEFAULT_POLICY_PATH: &str = "configs/screening/default.toml";

/// Hard gates applied after aggregation and before ranking limit.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreeningPolicy {
    /// Minimum latest-window TVL in USD.
    pub min_tvl_usd: f64,
    /// Minimum sum of hourly volume over the lookback window (USD).
    pub min_volume_usd: f64,
    /// Minimum pool age in hours (indexed tip − created_at).
    pub min_pair_age_hours: f64,
    /// Minimum sum of hourly transaction counts over the lookback window.
    pub min_transaction_count: u64,
    /// Optional floor on `volume_usd / tvl_usd` when TVL is positive.
    pub min_volume_tvl_ratio: Option<f64>,
}

impl Default for ScreeningPolicy {
    fn default() -> Self {
        Self {
            min_tvl_usd: 50_000.0,
            min_volume_usd: 10_000.0,
            min_pair_age_hours: 24.0,
            min_transaction_count: 25,
            min_volume_tvl_ratio: None,
        }
    }
}

#[derive(Debug, Deserialize)]
struct PolicyFile {
    #[serde(default)]
    filters: FiltersSection,
}

#[derive(Debug, Default, Deserialize)]
struct FiltersSection {
    min_tvl_usd: Option<f64>,
    min_volume_usd: Option<f64>,
    min_pair_age_hours: Option<f64>,
    min_transaction_count: Option<u64>,
    min_volume_tvl_ratio: Option<f64>,
}

impl ScreeningPolicy {
    /// Load and validate a policy from a filesystem path.
    ///
    /// # Errors
    ///
    /// Missing file, unreadable file, invalid TOML, or invalid thresholds.
    pub fn from_path(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let contents = fs::read_to_string(path).wrap_err_with(|| {
            format!(
                "failed to read screening policy at {}; pass --policy with a readable path \
                 (repo default is {DEFAULT_POLICY_PATH})",
                path.display()
            )
        })?;
        Self::from_toml_str(&contents)
            .wrap_err_with(|| format!("invalid screening policy at {}", path.display()))
    }

    /// Parse and validate policy TOML text.
    pub fn from_toml_str(toml_text: &str) -> Result<Self> {
        let file: PolicyFile = toml::from_str(toml_text).wrap_err("failed to parse policy TOML")?;
        let defaults = Self::default();
        let f = file.filters;
        let policy = Self {
            min_tvl_usd: f.min_tvl_usd.unwrap_or(defaults.min_tvl_usd),
            min_volume_usd: f.min_volume_usd.unwrap_or(defaults.min_volume_usd),
            min_pair_age_hours: f.min_pair_age_hours.unwrap_or(defaults.min_pair_age_hours),
            min_transaction_count: f
                .min_transaction_count
                .unwrap_or(defaults.min_transaction_count),
            min_volume_tvl_ratio: f.min_volume_tvl_ratio.or(defaults.min_volume_tvl_ratio),
        };
        policy.validate()?;
        Ok(policy)
    }

    fn validate(&self) -> Result<()> {
        for (name, value) in [
            ("min_tvl_usd", self.min_tvl_usd),
            ("min_volume_usd", self.min_volume_usd),
            ("min_pair_age_hours", self.min_pair_age_hours),
        ] {
            if !value.is_finite() {
                eyre::bail!("{name} must be finite");
            }
            if value < 0.0 {
                eyre::bail!("{name} must be >= 0");
            }
        }
        if let Some(ratio) = self.min_volume_tvl_ratio {
            if !ratio.is_finite() {
                eyre::bail!("min_volume_tvl_ratio must be finite");
            }
            if ratio < 0.0 {
                eyre::bail!("min_volume_tvl_ratio must be >= 0");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn empty_filters_uses_defaults() {
        let policy = ScreeningPolicy::from_toml_str("").expect("empty ok");
        assert_eq!(policy, ScreeningPolicy::default());
    }

    #[test]
    fn partial_filters_override_defaults() {
        let policy = ScreeningPolicy::from_toml_str(
            r#"
[filters]
min_tvl_usd = 1000.0
"#,
        )
        .expect("partial");
        assert_eq!(policy.min_tvl_usd, 1_000.0);
        assert_eq!(
            policy.min_volume_usd,
            ScreeningPolicy::default().min_volume_usd
        );
    }

    #[test]
    fn rejects_negative_min_tvl() {
        let err = ScreeningPolicy::from_toml_str(
            r#"
[filters]
min_tvl_usd = -1
"#,
        )
        .expect_err("negative");
        assert!(format!("{err:#}").contains("min_tvl_usd"));
    }

    #[test]
    fn rejects_garbage_toml() {
        let err = ScreeningPolicy::from_toml_str("not = [valid").expect_err("garbage");
        assert!(format!("{err:#}").contains("parse"));
    }

    #[test]
    fn from_path_missing_file_errors_clearly() {
        let err =
            ScreeningPolicy::from_path("/tmp/apogee-missing-policy-xyz.toml").expect_err("missing");
        let msg = format!("{err:#}");
        assert!(msg.contains("failed to read"));
        assert!(msg.contains(DEFAULT_POLICY_PATH));
    }

    #[test]
    fn from_path_loads_tempfile() {
        let mut file = tempfile::NamedTempFile::new().expect("temp");
        write!(
            file,
            r#"
[filters]
min_tvl_usd = 42
min_transaction_count = 3
"#
        )
        .expect("write");
        let policy = ScreeningPolicy::from_path(file.path()).expect("load");
        assert_eq!(policy.min_tvl_usd, 42.0);
        assert_eq!(policy.min_transaction_count, 3);
    }
}
