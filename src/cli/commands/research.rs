//! CLI for Uniswap V3 pool discovery research commands.

use std::{collections::HashSet, path::PathBuf};

use clap::{Args, Subcommand};
use eyre::{Context, Result};

use crate::{
    api::the_graph::{client::TheGraphClient, uniswap_v3_descriptor},
    chains::{Chain, ChainName, SupportedChain},
    config::the_graph::TheGraphConfig,
    screening::{
        DEFAULT_POLICY_PATH, DiscoveryRequest, PoolDiscoveryReport, PoolMarketSnapshot,
        ScreeningPolicy, SourceMetadata, discover_pools_on_chain, merge_and_rank_snapshots,
    },
};

const SYMBOL_MAX_CHARS: usize = 24;

#[derive(Debug, Subcommand)]
pub enum ResearchCommands {
    /// Rank Uniswap V3 pools by gross fee APR over an indexed hourly window.
    ///
    /// Gross fee APR is fee/TVL annualized for screening only; it is not expected
    /// LP return (excludes IL, LVR, range, gas, slippage, and taxes). Uses an
    /// indexed hourly Subgraph window, not a second-precise rolling interval.
    ///
    /// Screening thresholds load from a TOML policy file (`--policy`), not CLI flags.
    ///
    /// Requires each chain's HTTP RPC URL and THE_GRAPH_API_KEY. Does not load a
    /// wallet or OKX credentials.
    Pools(ResearchPoolsArgs),
}

#[derive(Debug, Args)]
pub struct ResearchPoolsArgs {
    /// Chain(s) to screen. Repeat the flag for multi-chain (merged ranking).
    /// Defaults to base when omitted.
    #[arg(long, value_enum, num_args = 1.., default_values_t = vec![ChainName::Base])]
    chain: Vec<ChainName>,

    /// Indexed lookback length in hours (1–168).
    #[arg(long, default_value_t = 24, value_parser = clap::value_parser!(u32).range(1..=168))]
    lookback_hours: u32,

    /// Maximum pools to display after ranking (1–500).
    #[arg(long, default_value_t = 50, value_parser = clap::value_parser!(u32).range(1..=500))]
    limit: u32,

    /// Path to TOML screening policy (junk-filter thresholds).
    #[arg(long, default_value = DEFAULT_POLICY_PATH)]
    policy: PathBuf,

    /// Emit the full PoolDiscoveryReport as pretty JSON on stdout.
    #[arg(long, default_value_t = false)]
    json: bool,
}

impl ResearchCommands {
    pub async fn handle(self) -> Result<()> {
        match self {
            Self::Pools(args) => args.handle().await,
        }
    }
}

impl ResearchPoolsArgs {
    pub async fn handle(self) -> Result<()> {
        let chains = normalize_chains(&self.chain)?;
        for chain in &chains {
            uniswap_v3_descriptor(*chain)
                .wrap_err_with(|| format!("screener source not configured for {chain}"))?;
        }

        let policy = ScreeningPolicy::from_path(&self.policy).wrap_err("screening policy")?;
        let graph = TheGraphConfig::from_env().wrap_err("The Graph configuration")?;
        let client = TheGraphClient::new(graph)?;

        let limit = usize::try_from(self.limit).wrap_err("limit does not fit usize")?;
        let multi = chains.len() > 1;

        let mut sources = Vec::with_capacity(chains.len());
        let mut pools = Vec::new();

        for chain_name in chains {
            let report = self
                .discover_one(chain_name, &policy, &client, multi)
                .await
                .wrap_err_with(|| format!("pool discovery failed for {chain_name}"))?;
            sources.extend(report.sources);
            pools.extend(report.pools);
        }

        let report = if multi {
            merge_and_rank_snapshots(sources, pools, limit)?
        } else {
            // Single-chain path already applied limit inside discovery.
            PoolDiscoveryReport { sources, pools }
        };

        if self.json {
            print_json(&report)?;
        } else {
            print_table(&report);
        }
        Ok(())
    }

    async fn discover_one(
        &self,
        chain_name: ChainName,
        policy: &ScreeningPolicy,
        client: &TheGraphClient,
        multi: bool,
    ) -> Result<PoolDiscoveryReport> {
        let limit = if multi {
            None
        } else {
            Some(usize::try_from(self.limit).wrap_err("limit does not fit usize")?)
        };
        let request = DiscoveryRequest {
            chain: chain_name,
            lookback_hours: self.lookback_hours,
            limit,
        };
        match SupportedChain::from_name(chain_name)? {
            SupportedChain::Arbitrum(chain) => self.run(request, policy, chain, client).await,
            SupportedChain::Base(chain) => self.run(request, policy, chain, client).await,
            SupportedChain::Bnb(chain) => self.run(request, policy, chain, client).await,
            SupportedChain::Ethereum(chain) => self.run(request, policy, chain, client).await,
            SupportedChain::Polygon(chain) => self.run(request, policy, chain, client).await,
        }
    }

    async fn run<C: Chain>(
        &self,
        request: DiscoveryRequest,
        policy: &ScreeningPolicy,
        chain: C,
        client: &TheGraphClient,
    ) -> Result<PoolDiscoveryReport> {
        let provider = chain.clone().http_provider();
        discover_pools_on_chain(request, policy, &chain, &provider, client).await
    }
}

fn normalize_chains(chains: &[ChainName]) -> Result<Vec<ChainName>> {
    if chains.is_empty() {
        eyre::bail!("at least one --chain is required");
    }
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(chains.len());
    for chain in chains {
        if !seen.insert(*chain) {
            eyre::bail!("duplicate --chain value: {chain}");
        }
        out.push(*chain);
    }
    Ok(out)
}

fn print_json(report: &PoolDiscoveryReport) -> Result<()> {
    let json = serde_json::to_string_pretty(report).wrap_err("failed to serialize report JSON")?;
    println!("{json}");
    Ok(())
}

fn print_table(report: &PoolDiscoveryReport) {
    println!(
        "CHAIN\tPOOL\tPAIR\tFEE\tTVL_USD\tVOLUME_USD\tFEES_USD\tTXS\tVOL/TVL\tGROSS_APR\tINDEXED_BLOCK"
    );
    for pool in &report.pools {
        let indexed = indexed_block_for(&report.sources, pool.key.chain);
        println!("{}", format_table_row(pool, indexed));
    }
}

fn indexed_block_for(sources: &[SourceMetadata], chain: ChainName) -> u64 {
    sources
        .iter()
        .find(|s| s.chain == chain)
        .map(|s| s.indexed_block)
        .unwrap_or(0)
}

fn format_table_row(pool: &PoolMarketSnapshot, indexed_block: u64) -> String {
    let pair = format!(
        "{}/{}",
        display_symbol(&pool.token0.symbol),
        display_symbol(&pool.token1.symbol)
    );
    format!(
        "{}\t{}\t{}\t{}\t{:.2}\t{:.2}\t{:.2}\t{}\t{}\t{}\t{}",
        pool.key.chain,
        pool.key.address,
        pair,
        format_fee_percent(pool.fee_tier_ppm),
        pool.metrics.tvl_usd,
        pool.metrics.volume_usd,
        pool.metrics.fees_usd,
        pool.metrics.transaction_count,
        format_optional_ratio(pool.metrics.volume_tvl_ratio, 4),
        format_optional_ratio(pool.metrics.gross_fee_apr_percent, 4),
        indexed_block,
    )
}

/// Fee tier ppm → percent string with two decimals (e.g. 3000 → `0.30%`).
fn format_fee_percent(fee_tier_ppm: u32) -> String {
    let percent = f64::from(fee_tier_ppm) / 10_000.0;
    format!("{percent:.2}%")
}

fn format_optional_ratio(value: Option<f64>, decimals: usize) -> String {
    match value {
        Some(v) => format!("{v:.decimals$}"),
        None => "N/A".to_string(),
    }
}

/// Remove terminal control characters and truncate for table display.
fn display_symbol(symbol: &str) -> String {
    let sanitized: String = symbol.chars().filter(|c| !c.is_control()).collect();
    sanitized.chars().take(SYMBOL_MAX_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use alloy::primitives::{address, aliases::U160};
    use chrono::{TimeZone, Utc};
    use clap::Parser;

    use super::*;
    use crate::{
        cli::app::{Cli, Commands},
        screening::{DexProtocol, PoolKey, PoolWindowMetrics, SourceMetadata, TokenMetadata},
    };

    fn sample_report() -> PoolDiscoveryReport {
        let created = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        PoolDiscoveryReport {
            sources: vec![SourceMetadata {
                chain: ChainName::Base,
                provider: "the_graph".into(),
                subgraph_id: "subgraph".into(),
                deployment: "Qm".into(),
                indexed_block: 99,
                indexed_at: created,
                rpc_head_block: 120,
            }],
            pools: vec![PoolMarketSnapshot {
                key: PoolKey {
                    chain: ChainName::Base,
                    protocol: DexProtocol::UniswapV3,
                    address: address!("0x00000000000000000000000000000000000000bb"),
                },
                created_at: created,
                token0: TokenMetadata {
                    address: address!("0x0000000000000000000000000000000000000001"),
                    symbol: "USDC".into(),
                    decimals: 6,
                },
                token1: TokenMetadata {
                    address: address!("0x0000000000000000000000000000000000000002"),
                    symbol: "WETH".into(),
                    decimals: 18,
                },
                fee_tier_ppm: 3_000,
                tick: 0,
                sqrt_price_x96: U160::from(1_u64),
                liquidity: 1,
                metrics: PoolWindowMetrics {
                    window_start: created,
                    window_end: created,
                    tvl_usd: 1_000.5,
                    volume_usd: 250.25,
                    fees_usd: 1.5,
                    transaction_count: 9,
                    volume_tvl_ratio: Some(0.25025),
                    gross_fee_apr_percent: Some(54.75),
                },
            }],
        }
    }

    #[test]
    fn sanitizes_and_truncates_symbols() {
        assert_eq!(display_symbol("US\nDC\t"), "USDC");
        assert_eq!(display_symbol("a\u{0001}b"), "ab");
        let long = "X".repeat(30);
        assert_eq!(display_symbol(&long).chars().count(), 24);
    }

    #[test]
    fn formats_fee_and_optional_ratios() {
        assert_eq!(format_fee_percent(3_000), "0.30%");
        assert_eq!(format_fee_percent(500), "0.05%");
        assert_eq!(format_optional_ratio(None, 4), "N/A");
        assert_eq!(format_optional_ratio(Some(0.25025), 4), "0.2502");
        assert_eq!(format_optional_ratio(Some(54.75), 4), "54.7500");
    }

    #[test]
    fn json_includes_sources_provenance_and_chain() {
        let report = sample_report();
        let value = serde_json::to_value(&report).expect("json");
        assert_eq!(value["sources"][0]["provider"], "the_graph");
        assert_eq!(value["sources"][0]["chain"], "base");
        assert_eq!(value["sources"][0]["indexed_block"], 99);
        assert_eq!(value["pools"][0]["key"]["chain"], "base");
        assert_eq!(value["pools"][0]["metrics"]["gross_fee_apr_percent"], 54.75);
    }

    #[test]
    fn table_row_contains_pair_and_indexed_block() {
        let report = sample_report();
        let row = format_table_row(
            &report.pools[0],
            indexed_block_for(&report.sources, report.pools[0].key.chain),
        );
        assert!(row.contains("USDC/WETH"));
        assert!(row.contains("0.30%"));
        assert!(row.contains("99"));
        assert!(row.contains("base"));
    }

    #[test]
    fn research_pools_parses_with_defaults() {
        let cli = Cli::try_parse_from(["apogee", "research", "pools"]).expect("parse");
        match cli.command {
            Commands::Research(ResearchCommands::Pools(args)) => {
                assert_eq!(args.chain, vec![ChainName::Base]);
                assert_eq!(args.lookback_hours, 24);
                assert_eq!(args.limit, 50);
                assert_eq!(args.policy, PathBuf::from(DEFAULT_POLICY_PATH));
                assert!(!args.json);
            }
            _ => panic!("expected research pools"),
        }
    }

    #[test]
    fn research_pools_accepts_multi_chain_and_policy() {
        let cli = Cli::try_parse_from([
            "apogee",
            "research",
            "pools",
            "--chain",
            "base",
            "--chain",
            "ethereum",
            "--policy",
            "configs/screening/default.toml",
            "--lookback-hours",
            "12",
            "--limit",
            "10",
            "--json",
        ])
        .expect("parse");
        match cli.command {
            Commands::Research(ResearchCommands::Pools(args)) => {
                assert_eq!(args.chain, vec![ChainName::Base, ChainName::Ethereum]);
                assert_eq!(args.lookback_hours, 12);
                assert_eq!(args.limit, 10);
                assert!(args.json);
            }
            _ => panic!("expected research pools"),
        }
    }

    #[test]
    fn normalize_chains_rejects_duplicates() {
        let err = normalize_chains(&[ChainName::Base, ChainName::Base]).expect_err("dup");
        assert!(format!("{err:#}").contains("duplicate"));
    }

    #[test]
    fn research_pools_rejects_out_of_range_args() {
        assert!(
            Cli::try_parse_from([
                "apogee",
                "research",
                "pools",
                "--chain",
                "base",
                "--lookback-hours",
                "0",
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from([
                "apogee",
                "research",
                "pools",
                "--chain",
                "base",
                "--lookback-hours",
                "169",
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from([
                "apogee", "research", "pools", "--chain", "base", "--limit", "0",
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from([
                "apogee", "research", "pools", "--chain", "base", "--limit", "501",
            ])
            .is_err()
        );
    }
}
