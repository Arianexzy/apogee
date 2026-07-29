//! Versionable TOML screening policy for pool research.
//!
//! The policy file is the single source of truth for run defaults (chains,
//! lookback, limit) and junk-filter thresholds. CLI flags only override when set.
//!
//! Filter volume/tx floors are absolute window totals for the chosen lookback —
//! retune them when lookback changes.

use std::{collections::HashSet, fs, path::Path, str::FromStr};

use eyre::{Context, Result};
use serde::Deserialize;

use crate::chains::ChainName;

/// Default relative path shipped in the repository.
pub const DEFAULT_POLICY_PATH: &str = "configs/screening/default.toml";

/// Exact lowercase spellings accepted in `run.chains` and `--chain` for research.
///
/// These are the Uniswap V3 Subgraph-backed screener chains. Keep in sync with
/// `configs/screening/default.toml` header comments and Subgraph descriptors.
pub const RESEARCH_CHAIN_SPELLINGS: &[&str] = &["arbitrum", "base", "bnb", "ethereum"];

const MIN_LOOKBACK_HOURS: u32 = 1;
const MAX_LOOKBACK_HOURS: u32 = 168;
const MIN_LIMIT: u32 = 1;
const MAX_LIMIT: u32 = 500;

/// Full screening profile: how to run discovery and what to filter.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreeningPolicy {
    /// Chains to screen (order preserved; CLI may replace entirely).
    pub chains: Vec<ChainName>,
    /// Indexed hourly lookback length.
    pub lookback_hours: u32,
    /// Maximum pools after ranking.
    pub limit: u32,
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
    /// Optional ceiling on latest-window TVL (drop mega-oceans). `None` = no max.
    pub max_tvl_usd: Option<f64>,
    /// Optional floor on gross fee APR percent. `None` = no min.
    pub min_gross_fee_apr_percent: Option<f64>,
    /// Optional floor on window `fees_usd / tvl_usd`. `None` = no min.
    pub min_fees_tvl_ratio: Option<f64>,
    /// Optional floor on net-edge rate `(fees + markout_30m.pnl) / tvl`.
    /// Window rate, not APR percent. Applied **after** composition enrichment
    /// (U4); `None` = no net-edge floor.
    pub min_net_edge_rate: Option<f64>,
    /// Max pools to swap-enrich per chain after junk/edge filters (KTD4).
    pub enrichment_cap: u32,
}

/// Micro-TVL band preferred for swap enrichment ordering (USD TVL inclusive).
pub const MICRO_TVL_BAND_MIN_USD: f64 = 20_000.0;
/// Upper inclusive bound of the micro-TVL enrichment priority band (USD).
pub const MICRO_TVL_BAND_MAX_USD: f64 = 500_000.0;
/// Max concurrent in-flight swap fetches per enrichment batch.
pub const ENRICHMENT_CONCURRENCY: usize = 8;

const DEFAULT_ENRICHMENT_CAP: u32 = 50;
const MAX_ENRICHMENT_CAP: u32 = 500;

/// Filter-only defaults when optional `[filters]` keys are omitted.
///
/// Edge gates (max TVL / min APR / min fees-TVL) default off when keys are
/// omitted; set them explicitly in default.toml for the shipped profile.
struct FilterDefaults {
    min_tvl_usd: f64,
    min_volume_usd: f64,
    min_pair_age_hours: f64,
    min_transaction_count: u64,
    min_volume_tvl_ratio: Option<f64>,
    max_tvl_usd: Option<f64>,
    min_gross_fee_apr_percent: Option<f64>,
    min_fees_tvl_ratio: Option<f64>,
    min_net_edge_rate: Option<f64>,
    enrichment_cap: Option<u32>,
}

fn default_filters() -> FilterDefaults {
    FilterDefaults {
        min_tvl_usd: 50_000.0,
        min_volume_usd: 10_000.0,
        min_pair_age_hours: 24.0,
        min_transaction_count: 25,
        min_volume_tvl_ratio: None,
        max_tvl_usd: None,
        min_gross_fee_apr_percent: None,
        min_fees_tvl_ratio: None,
        min_net_edge_rate: None,
        enrichment_cap: Some(DEFAULT_ENRICHMENT_CAP),
    }
}

#[derive(Debug, Deserialize)]
struct PolicyFile {
    run: RunSection,
    #[serde(default)]
    filters: FiltersSection,
}

#[derive(Debug, Deserialize)]
struct RunSection {
    chains: Vec<String>,
    lookback_hours: u32,
    limit: u32,
}

#[derive(Debug, Default, Deserialize)]
struct FiltersSection {
    min_tvl_usd: Option<f64>,
    min_volume_usd: Option<f64>,
    min_pair_age_hours: Option<f64>,
    min_transaction_count: Option<u64>,
    min_volume_tvl_ratio: Option<f64>,
    max_tvl_usd: Option<f64>,
    min_gross_fee_apr_percent: Option<f64>,
    min_fees_tvl_ratio: Option<f64>,
    min_net_edge_rate: Option<f64>,
    enrichment_cap: Option<u32>,
}

impl ScreeningPolicy {
    /// Load and validate a policy from a filesystem path.
    ///
    /// # Errors
    ///
    /// Missing file, unreadable file, invalid TOML, or invalid fields.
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
    ///
    /// Requires a complete `[run]` section. Optional `[filters]` keys fall back
    /// to defaults aligned with the shipped default.toml.
    pub fn from_toml_str(toml_text: &str) -> Result<Self> {
        let file: PolicyFile = toml::from_str(toml_text).wrap_err("failed to parse policy TOML")?;
        let chains = parse_chains(&file.run.chains)?;
        let d = default_filters();
        let f = file.filters;
        let policy = Self {
            chains,
            lookback_hours: file.run.lookback_hours,
            limit: file.run.limit,
            min_tvl_usd: f.min_tvl_usd.unwrap_or(d.min_tvl_usd),
            min_volume_usd: f.min_volume_usd.unwrap_or(d.min_volume_usd),
            min_pair_age_hours: f.min_pair_age_hours.unwrap_or(d.min_pair_age_hours),
            min_transaction_count: f.min_transaction_count.unwrap_or(d.min_transaction_count),
            min_volume_tvl_ratio: f.min_volume_tvl_ratio.or(d.min_volume_tvl_ratio),
            max_tvl_usd: f.max_tvl_usd.or(d.max_tvl_usd),
            min_gross_fee_apr_percent: f.min_gross_fee_apr_percent.or(d.min_gross_fee_apr_percent),
            min_fees_tvl_ratio: f.min_fees_tvl_ratio.or(d.min_fees_tvl_ratio),
            min_net_edge_rate: f.min_net_edge_rate.or(d.min_net_edge_rate),
            enrichment_cap: f
                .enrichment_cap
                .or(d.enrichment_cap)
                .unwrap_or(DEFAULT_ENRICHMENT_CAP),
        };
        policy.validate()?;
        Ok(policy)
    }

    fn validate(&self) -> Result<()> {
        if self.chains.is_empty() {
            eyre::bail!("run.chains must list at least one chain");
        }
        if !(MIN_LOOKBACK_HOURS..=MAX_LOOKBACK_HOURS).contains(&self.lookback_hours) {
            eyre::bail!(
                "run.lookback_hours must be in {MIN_LOOKBACK_HOURS}..={MAX_LOOKBACK_HOURS}, got {}",
                self.lookback_hours
            );
        }
        if !(MIN_LIMIT..=MAX_LIMIT).contains(&self.limit) {
            eyre::bail!(
                "run.limit must be in {MIN_LIMIT}..={MAX_LIMIT}, got {}",
                self.limit
            );
        }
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
        for (name, value) in [
            ("min_volume_tvl_ratio", self.min_volume_tvl_ratio),
            ("max_tvl_usd", self.max_tvl_usd),
            ("min_gross_fee_apr_percent", self.min_gross_fee_apr_percent),
            ("min_fees_tvl_ratio", self.min_fees_tvl_ratio),
        ] {
            if let Some(v) = value {
                if !v.is_finite() {
                    eyre::bail!("{name} must be finite");
                }
                if v < 0.0 {
                    eyre::bail!("{name} must be >= 0");
                }
            }
        }
        // Net-edge floor is a window rate that may be negative in custom policies;
        // only require finite when set. Shipped starter is 0.0.
        if let Some(v) = self.min_net_edge_rate
            && !v.is_finite()
        {
            eyre::bail!("min_net_edge_rate must be finite");
        }
        if !(1..=MAX_ENRICHMENT_CAP).contains(&self.enrichment_cap) {
            eyre::bail!(
                "enrichment_cap must be in 1..={MAX_ENRICHMENT_CAP}, got {}",
                self.enrichment_cap
            );
        }
        if let (min, Some(max)) = (self.min_tvl_usd, self.max_tvl_usd)
            && min > max
        {
            eyre::bail!("min_tvl_usd ({min}) must be <= max_tvl_usd ({max})");
        }
        Ok(())
    }
}

fn parse_chains(raw: &[String]) -> Result<Vec<ChainName>> {
    if raw.is_empty() {
        eyre::bail!(
            "run.chains must list at least one chain (research spellings: {})",
            RESEARCH_CHAIN_SPELLINGS.join(", ")
        );
    }
    let mut seen = HashSet::new();
    let mut chains = Vec::with_capacity(raw.len());
    for name in raw {
        let trimmed = name.trim();
        let chain = parse_research_chain_name(trimmed)?;
        if !seen.insert(chain) {
            eyre::bail!("duplicate chain in run.chains: {chain}");
        }
        chains.push(chain);
    }
    Ok(chains)
}

/// Parse a single chain name for research policy / CLI.
///
/// # Errors
///
/// Unknown spelling, or a chain that exists in Apogee but has no screener source
/// (currently `polygon`).
fn parse_research_chain_name(name: &str) -> Result<ChainName> {
    let chain = ChainName::from_str(name).wrap_err_with(|| {
        format!(
            "invalid run.chains entry {name:?}; research-capable spellings (lowercase): {}",
            RESEARCH_CHAIN_SPELLINGS.join(", ")
        )
    })?;
    ensure_research_chain(chain)?;
    Ok(chain)
}

fn ensure_research_chain(chain: ChainName) -> Result<()> {
    match chain {
        ChainName::Arbitrum | ChainName::Base | ChainName::Bnb | ChainName::Ethereum => Ok(()),
        ChainName::Polygon => eyre::bail!(
            "chain \"{chain}\" is not available for the screener (no Uniswap V3 Subgraph \
             configured); use one of: {}",
            RESEARCH_CHAIN_SPELLINGS.join(", ")
        ),
    }
}

/// Resolved run knobs after applying optional CLI overrides on top of a policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveRun {
    pub chains: Vec<ChainName>,
    pub lookback_hours: u32,
    pub limit: u32,
}

/// Merge optional CLI overrides with policy run defaults.
///
/// Any present CLI field replaces the policy value (chains replace entirely).
///
/// # Errors
///
/// Empty or duplicate chains after merge; lookback/limit out of range (should
/// already be enforced by clap when CLI sets them; re-checked for safety).
pub fn resolve_effective_run(
    policy: &ScreeningPolicy,
    cli_chains: Option<Vec<ChainName>>,
    cli_lookback_hours: Option<u32>,
    cli_limit: Option<u32>,
) -> Result<EffectiveRun> {
    let chains = match cli_chains {
        Some(c) => {
            if c.is_empty() {
                eyre::bail!(
                    "at least one --chain is required when --chain is passed \
                     (research spellings: {})",
                    RESEARCH_CHAIN_SPELLINGS.join(", ")
                );
            }
            let mut seen = HashSet::new();
            let mut out = Vec::with_capacity(c.len());
            for chain in c {
                ensure_research_chain(chain)?;
                if !seen.insert(chain) {
                    eyre::bail!("duplicate --chain value: {chain}");
                }
                out.push(chain);
            }
            out
        }
        None => policy.chains.clone(),
    };
    let lookback_hours = cli_lookback_hours.unwrap_or(policy.lookback_hours);
    let limit = cli_limit.unwrap_or(policy.limit);

    if !(MIN_LOOKBACK_HOURS..=MAX_LOOKBACK_HOURS).contains(&lookback_hours) {
        eyre::bail!(
            "lookback_hours must be in {MIN_LOOKBACK_HOURS}..={MAX_LOOKBACK_HOURS}, got {lookback_hours}"
        );
    }
    if !(MIN_LIMIT..=MAX_LIMIT).contains(&limit) {
        eyre::bail!("limit must be in {MIN_LIMIT}..={MAX_LIMIT}, got {limit}");
    }
    if chains.is_empty() {
        eyre::bail!("at least one chain is required");
    }

    Ok(EffectiveRun {
        chains,
        lookback_hours,
        limit,
    })
}

#[cfg(test)]
impl ScreeningPolicy {
    /// Minimal policy for filter unit tests (run fields unused by filter).
    pub fn test_filters(
        min_tvl_usd: f64,
        min_volume_usd: f64,
        min_pair_age_hours: f64,
        min_transaction_count: u64,
        min_volume_tvl_ratio: Option<f64>,
    ) -> Self {
        Self {
            chains: vec![ChainName::Base],
            lookback_hours: 24,
            limit: 50,
            min_tvl_usd,
            min_volume_usd,
            min_pair_age_hours,
            min_transaction_count,
            min_volume_tvl_ratio,
            max_tvl_usd: None,
            min_gross_fee_apr_percent: None,
            min_fees_tvl_ratio: None,
            min_net_edge_rate: None,
            enrichment_cap: DEFAULT_ENRICHMENT_CAP,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const FULL_POLICY: &str = r#"
[run]
chains = ["base"]
lookback_hours = 24
limit = 50

[filters]
min_tvl_usd = 50000.0
min_volume_usd = 10000.0
min_pair_age_hours = 24.0
min_transaction_count = 25
"#;

    #[test]
    fn loads_full_policy() {
        let policy = ScreeningPolicy::from_toml_str(FULL_POLICY).expect("load");
        assert_eq!(policy.chains, vec![ChainName::Base]);
        assert_eq!(policy.lookback_hours, 24);
        assert_eq!(policy.limit, 50);
        assert_eq!(policy.min_tvl_usd, 50_000.0);
        assert_eq!(policy.min_transaction_count, 25);
    }

    #[test]
    fn partial_filters_use_defaults_when_run_present() {
        let policy = ScreeningPolicy::from_toml_str(
            r#"
[run]
chains = ["ethereum", "base"]
lookback_hours = 12
limit = 10

[filters]
min_tvl_usd = 1000.0
"#,
        )
        .expect("partial");
        assert_eq!(policy.chains, vec![ChainName::Ethereum, ChainName::Base]);
        assert_eq!(policy.lookback_hours, 12);
        assert_eq!(policy.limit, 10);
        assert_eq!(policy.min_tvl_usd, 1_000.0);
        assert_eq!(policy.min_volume_usd, 10_000.0);
    }

    #[test]
    fn rejects_missing_run_section() {
        let err = ScreeningPolicy::from_toml_str(
            r#"
[filters]
min_tvl_usd = 1
"#,
        )
        .expect_err("no run");
        assert!(format!("{err:#}").contains("parse") || format!("{err:#}").contains("run"));
    }

    #[test]
    fn rejects_empty_chains() {
        let err = ScreeningPolicy::from_toml_str(
            r#"
[run]
chains = []
lookback_hours = 24
limit = 50
"#,
        )
        .expect_err("empty");
        assert!(format!("{err:#}").contains("chains"));
    }

    #[test]
    fn rejects_duplicate_chains_in_file() {
        let err = ScreeningPolicy::from_toml_str(
            r#"
[run]
chains = ["base", "base"]
lookback_hours = 24
limit = 50
"#,
        )
        .expect_err("dup");
        assert!(format!("{err:#}").contains("duplicate"));
    }

    #[test]
    fn rejects_bad_chain_name_and_lists_spellings() {
        let err = ScreeningPolicy::from_toml_str(
            r#"
[run]
chains = ["solana"]
lookback_hours = 24
limit = 50
"#,
        )
        .expect_err("bad");
        let msg = format!("{err:#}");
        assert!(msg.contains("solana"));
        assert!(msg.contains("ethereum"));
        assert!(msg.contains("base"));
    }

    #[test]
    fn rejects_polygon_for_research_with_hint() {
        let err = ScreeningPolicy::from_toml_str(
            r#"
[run]
chains = ["polygon"]
lookback_hours = 24
limit = 50
"#,
        )
        .expect_err("polygon");
        let msg = format!("{err:#}");
        assert!(msg.contains("polygon"));
        assert!(msg.contains("not available for the screener") || msg.contains("screener"));
        assert!(msg.contains("base"));
    }

    #[test]
    fn rejects_lookback_and_limit_out_of_range() {
        let err = ScreeningPolicy::from_toml_str(
            r#"
[run]
chains = ["base"]
lookback_hours = 0
limit = 50
"#,
        )
        .expect_err("lookback");
        assert!(format!("{err:#}").contains("lookback_hours"));

        let err = ScreeningPolicy::from_toml_str(
            r#"
[run]
chains = ["base"]
lookback_hours = 24
limit = 501
"#,
        )
        .expect_err("limit");
        assert!(format!("{err:#}").contains("limit"));
    }

    #[test]
    fn rejects_negative_min_tvl() {
        let err = ScreeningPolicy::from_toml_str(
            r#"
[run]
chains = ["base"]
lookback_hours = 24
limit = 50

[filters]
min_tvl_usd = -1
"#,
        )
        .expect_err("negative");
        assert!(format!("{err:#}").contains("min_tvl_usd"));
    }

    #[test]
    fn rejects_min_tvl_above_max_tvl() {
        let err = ScreeningPolicy::from_toml_str(
            r#"
[run]
chains = ["base"]
lookback_hours = 24
limit = 50

[filters]
min_tvl_usd = 1000000
max_tvl_usd = 100
"#,
        )
        .expect_err("min>max");
        assert!(format!("{err:#}").contains("max_tvl_usd"));
    }

    #[test]
    fn loads_edge_filter_keys() {
        let policy = ScreeningPolicy::from_toml_str(
            r#"
[run]
chains = ["base"]
lookback_hours = 24
limit = 50

[filters]
max_tvl_usd = 5000000
min_gross_fee_apr_percent = 40
min_fees_tvl_ratio = 0.002
min_net_edge_rate = 0.0
"#,
        )
        .expect("load");
        assert_eq!(policy.max_tvl_usd, Some(5_000_000.0));
        assert_eq!(policy.min_gross_fee_apr_percent, Some(40.0));
        assert_eq!(policy.min_fees_tvl_ratio, Some(0.002));
        assert_eq!(policy.min_net_edge_rate, Some(0.0));
    }

    #[test]
    fn omit_min_net_edge_rate_means_no_floor() {
        let policy = ScreeningPolicy::from_toml_str(
            r#"
[run]
chains = ["base"]
lookback_hours = 24
limit = 50
"#,
        )
        .expect("load");
        assert_eq!(policy.min_net_edge_rate, None);
    }

    #[test]
    fn rejects_non_finite_min_net_edge_rate() {
        let err = ScreeningPolicy::from_toml_str(
            r#"
[run]
chains = ["base"]
lookback_hours = 24
limit = 50

[filters]
min_net_edge_rate = nan
"#,
        )
        .expect_err("nan");
        assert!(format!("{err:#}").contains("min_net_edge_rate"));
    }

    #[test]
    fn shipped_default_toml_has_net_edge_and_apr_floor() {
        let policy = ScreeningPolicy::from_path("configs/screening/default.toml").expect("default");
        assert_eq!(policy.min_net_edge_rate, Some(0.0));
        assert_eq!(policy.min_gross_fee_apr_percent, Some(50.0));
        assert_eq!(policy.enrichment_cap, 50);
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
        write!(file, "{FULL_POLICY}").expect("write");
        let policy = ScreeningPolicy::from_path(file.path()).expect("load");
        assert_eq!(policy.limit, 50);
    }

    #[test]
    fn resolve_uses_policy_when_cli_absent() {
        let policy = ScreeningPolicy::from_toml_str(FULL_POLICY).expect("policy");
        let run = resolve_effective_run(&policy, None, None, None).expect("resolve");
        assert_eq!(run.chains, vec![ChainName::Base]);
        assert_eq!(run.lookback_hours, 24);
        assert_eq!(run.limit, 50);
    }

    #[test]
    fn resolve_cli_overrides_individual_fields() {
        let policy = ScreeningPolicy::from_toml_str(FULL_POLICY).expect("policy");
        let run = resolve_effective_run(
            &policy,
            Some(vec![ChainName::Ethereum, ChainName::Arbitrum]),
            Some(12),
            Some(10),
        )
        .expect("resolve");
        assert_eq!(run.chains, vec![ChainName::Ethereum, ChainName::Arbitrum]);
        assert_eq!(run.lookback_hours, 12);
        assert_eq!(run.limit, 10);
    }

    #[test]
    fn resolve_cli_limit_only() {
        let policy = ScreeningPolicy::from_toml_str(FULL_POLICY).expect("policy");
        let run = resolve_effective_run(&policy, None, None, Some(10)).expect("resolve");
        assert_eq!(run.chains, vec![ChainName::Base]);
        assert_eq!(run.lookback_hours, 24);
        assert_eq!(run.limit, 10);
    }

    #[test]
    fn resolve_rejects_duplicate_cli_chains() {
        let policy = ScreeningPolicy::from_toml_str(FULL_POLICY).expect("policy");
        let err = resolve_effective_run(
            &policy,
            Some(vec![ChainName::Base, ChainName::Base]),
            None,
            None,
        )
        .expect_err("dup");
        assert!(format!("{err:#}").contains("duplicate"));
    }
}
