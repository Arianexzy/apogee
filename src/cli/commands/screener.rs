//! CLI for Uniswap V3 pool screening (`apogee screener`).

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use clap::Args;
use eyre::{Context, Result};

use crate::{
    api::the_graph::{client::TheGraphClient, uniswap_v3_descriptor},
    chains::{Chain, ChainName, SupportedChain},
    config::the_graph::TheGraphConfig,
    screening::{
        ChainDiscoveryError, DEFAULT_POLICY_PATH, DiscoveryRequest, EffectiveRun,
        EnrichmentSummary, PoolDiscoveryReport, PoolMarketSnapshot, PoolSortBy, ScreeningPolicy,
        SourceMetadata, discover_pools_on_chain, merge_and_rank_snapshots_with_errors,
        resolve_effective_run,
    },
};

const SYMBOL_MAX_CHARS: usize = 24;

/// Rank Uniswap V3 pools by gross fee APR over an indexed hourly window.
///
/// Gross fee APR is fee/TVL annualized for screening only; it is not expected
/// LP return (excludes IL, LVR, range, gas, slippage, and taxes). Uses an
/// indexed hourly Subgraph window, not a second-precise rolling interval.
///
/// Session defaults (chains, lookback, limit, filters) load from a TOML
/// policy file (`--policy`). CLI flags override only when you pass them.
///
/// Requires each chain's HTTP RPC URL and THE_GRAPH_API_KEY. Does not load a
/// wallet or OKX credentials.
#[derive(Debug, Args)]
pub struct ScreenerArgs {
    /// Override policy chains. Repeat the flag for multi-chain (merged ranking).
    /// When omitted, uses `run.chains` from the policy file.
    /// Spellings: arbitrum, base, bnb, ethereum (not polygon).
    #[arg(long, value_enum, num_args = 1..)]
    chain: Option<Vec<ChainName>>,

    /// Override policy lookback (1–168). When omitted, uses `run.lookback_hours`.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=168))]
    lookback_hours: Option<u32>,

    /// Override policy limit (1–500). When omitted, uses `run.limit`.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=500))]
    limit: Option<u32>,

    /// Path to TOML screening policy (run defaults + junk filters).
    #[arg(long, default_value = DEFAULT_POLICY_PATH)]
    policy: PathBuf,

    /// Emit the full PoolDiscoveryReport as pretty JSON on stdout.
    #[arg(long, default_value_t = false)]
    json: bool,

    /// Write ranked pools as CSV to this path (for spreadsheets).
    ///
    /// Same columns as the table view. Does not replace stdout: table or
    /// `--json` still prints as usual; enrichment notes stay on stderr.
    #[arg(long, value_name = "PATH")]
    output: Option<PathBuf>,

    /// Rank pools by this metric (highest first). Default: apr.
    /// Possible values: apr, volume, fees-tvl, tvl, net-edge.
    #[arg(long, value_enum, default_value_t = PoolSortBy::Apr)]
    sort_by: PoolSortBy,
}

impl ScreenerArgs {
    pub async fn handle(self) -> Result<()> {
        let policy = ScreeningPolicy::from_path(&self.policy).wrap_err("screening policy")?;
        let run = resolve_effective_run(&policy, self.chain, self.lookback_hours, self.limit)
            .wrap_err("invalid run parameters")?;

        for chain in &run.chains {
            uniswap_v3_descriptor(*chain).wrap_err_with(|| {
                format!(
                    "screener source not configured for {chain}; screener-capable chains: {}",
                    crate::screening::RESEARCH_CHAIN_SPELLINGS.join(", ")
                )
            })?;
        }

        let graph = TheGraphConfig::from_env().wrap_err("The Graph configuration")?;
        let client = TheGraphClient::new(graph)?;

        let limit = usize::try_from(run.limit).wrap_err("limit does not fit usize")?;
        let multi = run.chains.len() > 1;

        let mut sources = Vec::with_capacity(run.chains.len());
        let mut pools = Vec::new();
        let mut errors: Vec<ChainDiscoveryError> = Vec::new();
        let mut enrichment = EnrichmentSummary::default();

        for &chain_name in &run.chains {
            let result =
                Self::discover_one(chain_name, &policy, &run, &client, multi, self.sort_by).await;
            accumulate_chain_result(
                multi,
                chain_name,
                result,
                &mut sources,
                &mut pools,
                &mut errors,
                &mut enrichment,
            )?;
        }

        ensure_any_sources(&sources, &errors)?;

        let enrichment = if enrichment.has_operator_notes() || enrichment.attempted > 0 {
            Some(enrichment)
        } else {
            None
        };

        let report = merge_and_rank_snapshots_with_errors(
            sources,
            pools,
            limit,
            errors,
            self.sort_by,
            enrichment,
        )?;

        if let Some(path) = &self.output {
            write_pools_csv(path, &report).wrap_err_with(|| {
                format!("failed to write screener CSV to {}", path.display())
            })?;
            eprintln!("wrote: {}", path.display());
        }

        if self.json {
            print_json(&report)?;
            // Cap / failure notes still go to stderr so JSON stdout stays pure.
            if let Some(notes) = print_enrichment_notes(&report) {
                eprintln!("{notes}");
            }
        } else {
            print_table(&report);
            if !report.errors.is_empty() {
                eprintln!(
                    "note: {} chain(s) failed; results include successful chains only",
                    report.errors.len()
                );
            }
        }
        Ok(())
    }

    async fn discover_one(
        chain_name: ChainName,
        policy: &ScreeningPolicy,
        run: &EffectiveRun,
        client: &TheGraphClient,
        multi: bool,
        sort_by: PoolSortBy,
    ) -> Result<PoolDiscoveryReport> {
        let limit = if multi {
            None
        } else {
            Some(usize::try_from(run.limit).wrap_err("limit does not fit usize")?)
        };
        let request = DiscoveryRequest {
            chain: chain_name,
            lookback_hours: run.lookback_hours,
            limit,
            sort_by,
        };
        match SupportedChain::from_name(chain_name)? {
            SupportedChain::Arbitrum(chain) => Self::run(request, policy, chain, client).await,
            SupportedChain::Base(chain) => Self::run(request, policy, chain, client).await,
            SupportedChain::Bnb(chain) => Self::run(request, policy, chain, client).await,
            SupportedChain::Ethereum(chain) => Self::run(request, policy, chain, client).await,
            SupportedChain::Polygon(chain) => Self::run(request, policy, chain, client).await,
        }
    }

    async fn run<C: Chain>(
        request: DiscoveryRequest,
        policy: &ScreeningPolicy,
        chain: C,
        client: &TheGraphClient,
    ) -> Result<PoolDiscoveryReport> {
        let provider = chain.clone().http_provider();
        discover_pools_on_chain(request, policy, &chain, &provider, client).await
    }
}

/// Folds one chain's discovery result into multi-chain accumulators.
///
/// Single-chain runs hard-fail on discovery error. Multi-chain runs record the
/// error and continue so healthy chains can still rank.
fn accumulate_chain_result(
    multi: bool,
    chain_name: ChainName,
    result: Result<PoolDiscoveryReport>,
    sources: &mut Vec<SourceMetadata>,
    pools: &mut Vec<PoolMarketSnapshot>,
    errors: &mut Vec<ChainDiscoveryError>,
    enrichment: &mut EnrichmentSummary,
) -> Result<()> {
    match result {
        Ok(report) => {
            sources.extend(report.sources);
            pools.extend(report.pools);
            if let Some(ref e) = report.enrichment {
                enrichment.merge(e);
            }
            Ok(())
        }
        Err(err) => {
            let message = format!("{err:#}");
            eprintln!("warning: pool discovery failed for {chain_name}: {message}");
            errors.push(ChainDiscoveryError {
                chain: chain_name,
                message,
            });
            if multi {
                Ok(())
            } else {
                Err(err).wrap_err_with(|| format!("pool discovery failed for {chain_name}"))
            }
        }
    }
}

/// Requires at least one successful source after the per-chain loop.
fn ensure_any_sources(sources: &[SourceMetadata], errors: &[ChainDiscoveryError]) -> Result<()> {
    if !sources.is_empty() {
        return Ok(());
    }
    if errors.is_empty() {
        eyre::bail!("pool discovery returned no sources");
    }
    let summary = errors
        .iter()
        .map(|e| format!("{}: {}", e.chain, e.message))
        .collect::<Vec<_>>()
        .join("; ");
    eyre::bail!("pool discovery failed for all selected chains: {summary}");
}

/// Header cells shared by table and CSV export (column order is the contract).
const POOL_ROW_HEADERS: &[&str] = &[
    "CHAIN",
    "POOL",
    "PAIR",
    "FEE",
    "TVL_USD",
    "VOLUME_USD",
    "FEES_USD",
    "TXS",
    "VOL/TVL",
    "FEES/TVL",
    "GROSS_APR",
    "NET_EDGE",
    "MARKOUT_30M",
    "IMBALANCE",
    "ORIGINS",
    "INDEXED_BLOCK",
];

fn print_json(report: &PoolDiscoveryReport) -> Result<()> {
    let json = serde_json::to_string_pretty(report).wrap_err("failed to serialize report JSON")?;
    println!("{json}");
    Ok(())
}

fn print_table(report: &PoolDiscoveryReport) {
    println!("{}", POOL_ROW_HEADERS.join("\t"));
    for pool in &report.pools {
        let indexed = indexed_block_for(&report.sources, pool.key.chain);
        println!("{}", format_table_row(pool, indexed));
    }
    // stderr so stdout stays pure TSV for piping
    eprintln!("{}", format_pools_count(report.pools.len()));
    if let Some(notes) = print_enrichment_notes(report) {
        eprintln!("{notes}");
    }
}

/// Write ranked pools as a spreadsheet-friendly CSV (same columns as the table).
fn write_pools_csv(path: &Path, report: &PoolDiscoveryReport) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        std::fs::create_dir_all(parent)
            .wrap_err_with(|| format!("failed to create directory {}", parent.display()))?;
    }

    let mut file = File::create(path)
        .wrap_err_with(|| format!("failed to create {}", path.display()))?;
    writeln!(file, "{}", POOL_ROW_HEADERS.join(",")).wrap_err("write CSV header")?;
    for pool in &report.pools {
        let indexed = indexed_block_for(&report.sources, pool.key.chain);
        let line = pool_row_cells(pool, indexed)
            .into_iter()
            .map(|cell| csv_escape(&cell))
            .collect::<Vec<_>>()
            .join(",");
        writeln!(file, "{line}").wrap_err("write CSV row")?;
    }
    file.flush().wrap_err("flush CSV")?;
    Ok(())
}

/// RFC 4180-style field escape: quote when the value contains special chars.
fn csv_escape(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// stderr note when swap enrichment was capped or partially failed.
fn print_enrichment_notes(report: &PoolDiscoveryReport) -> Option<String> {
    let e = report.enrichment.as_ref()?;
    let mut parts = Vec::new();
    if e.skipped_cap > 0 {
        parts.push(format!(
            "{} pool(s) not swap-enriched (enrichment cap)",
            e.skipped_cap
        ));
    }
    if e.skipped_non_base > 0 {
        parts.push(format!(
            "{} non-Base pool(s) skipped swap enrichment",
            e.skipped_non_base
        ));
    }
    if e.fetch_failures > 0 {
        parts.push(format!(
            "{} swap-enrichment fetch failure(s) (metrics N/A)",
            e.fetch_failures
        ));
    }
    if parts.is_empty() {
        None
    } else {
        Some(format!("note: {}", parts.join("; ")))
    }
}

/// Summary line for table mode (pool count after filter/rank/limit).
fn format_pools_count(count: usize) -> String {
    format!("pools: {count}")
}

fn indexed_block_for(sources: &[SourceMetadata], chain: ChainName) -> u64 {
    sources
        .iter()
        .find(|s| s.chain == chain)
        .map(|s| s.indexed_block)
        .unwrap_or(0)
}

fn format_table_row(pool: &PoolMarketSnapshot, indexed_block: u64) -> String {
    pool_row_cells(pool, indexed_block).join("\t")
}

/// One table/CSV row as ordered cell strings (see [`POOL_ROW_HEADERS`]).
fn pool_row_cells(pool: &PoolMarketSnapshot, indexed_block: u64) -> Vec<String> {
    let pair = format!(
        "{}/{}",
        display_symbol(&pool.token0.symbol),
        display_symbol(&pool.token1.symbol)
    );
    let markout_30m = pool
        .metrics
        .composition
        .as_ref()
        .and_then(|c| c.markout_30m.as_ref())
        .map(|h| h.pnl_usd);
    let imbalance = pool
        .metrics
        .composition
        .as_ref()
        .and_then(|c| c.flow_imbalance);
    let origins = pool
        .metrics
        .composition
        .as_ref()
        .and_then(|c| c.distinct_origin_count);
    vec![
        pool.key.chain.to_string(),
        pool.key.address.to_string(),
        pair,
        format_fee_percent(pool.fee_tier_ppm),
        format!("{:.2}", pool.metrics.tvl_usd),
        format!("{:.2}", pool.metrics.volume_usd),
        format!("{:.2}", pool.metrics.fees_usd),
        pool.metrics.transaction_count.to_string(),
        format_optional_ratio(pool.metrics.volume_tvl_ratio, 4),
        format_optional_ratio(pool.metrics.fees_tvl_ratio, 6),
        format_optional_ratio(pool.metrics.gross_fee_apr_percent, 4),
        format_optional_ratio(pool.metrics.net_edge_rate, 6),
        format_optional_ratio(markout_30m, 4),
        format_optional_ratio(imbalance, 4),
        format_optional_count(origins),
        indexed_block.to_string(),
    ]
}

fn format_optional_count(value: Option<u64>) -> String {
    match value {
        Some(v) => v.to_string(),
        None => "N/A".to_string(),
    }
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
            errors: Vec::new(),
            enrichment: None,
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
                    fees_tvl_ratio: Some(0.0015),
                    gross_fee_apr_percent: Some(54.75),
                    composition: None,
                    net_edge_rate: None,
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
    fn format_pools_count_matches_len() {
        assert_eq!(format_pools_count(0), "pools: 0");
        assert_eq!(format_pools_count(20), "pools: 20");
        let report = sample_report();
        assert_eq!(
            format_pools_count(report.pools.len()),
            format!("pools: {}", report.pools.len())
        );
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
        assert_eq!(value["pools"][0]["metrics"]["fees_tvl_ratio"], 0.0015);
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
        // Unenriched: composition columns are N/A
        assert!(row.contains("N/A"));
        assert!(row.matches("N/A").count() >= 4);
    }

    #[test]
    fn enrichment_notes_when_cap_bites() {
        let mut report = sample_report();
        report.enrichment = Some(crate::screening::EnrichmentSummary {
            attempted: 50,
            succeeded: 50,
            skipped_cap: 12,
            skipped_non_base: 0,
            fetch_failures: 1,
        });
        let note = print_enrichment_notes(&report).expect("note");
        assert!(note.contains("12 pool(s) not swap-enriched"));
        assert!(note.contains("1 swap-enrichment fetch failure"));
    }

    #[test]
    fn screener_parses_without_run_overrides() {
        let cli = Cli::try_parse_from(["apogee", "screener"]).expect("parse");
        match cli.command {
            Commands::Screener(args) => {
                assert!(args.chain.is_none());
                assert!(args.lookback_hours.is_none());
                assert!(args.limit.is_none());
                assert_eq!(args.policy, PathBuf::from(DEFAULT_POLICY_PATH));
                assert!(!args.json);
                assert!(args.output.is_none());
                assert_eq!(args.sort_by, PoolSortBy::Apr);
            }
            _ => panic!("expected screener"),
        }
    }

    #[test]
    fn screener_parses_output_path() {
        let cli = Cli::try_parse_from([
            "apogee",
            "screener",
            "--output",
            "out/pools.csv",
        ])
        .expect("parse");
        match cli.command {
            Commands::Screener(args) => {
                assert_eq!(args.output.as_deref(), Some(Path::new("out/pools.csv")));
            }
            _ => panic!("expected screener"),
        }
    }

    #[test]
    fn write_pools_csv_matches_table_columns() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pools.csv");
        let report = sample_report();
        write_pools_csv(&path, &report).expect("write");
        let text = std::fs::read_to_string(&path).expect("read");
        let mut lines = text.lines();
        let header = lines.next().expect("header");
        assert_eq!(header, POOL_ROW_HEADERS.join(","));
        let row = lines.next().expect("data row");
        assert!(row.contains("base"));
        assert!(row.contains("USDC/WETH"));
        assert!(row.contains("0.30%"));
        assert!(row.contains("99"));
        assert!(row.contains("N/A"));
        assert!(lines.next().is_none());
    }

    #[test]
    fn csv_escape_quotes_special_fields() {
        assert_eq!(csv_escape("plain"), "plain");
        assert_eq!(csv_escape("a,b"), "\"a,b\"");
        assert_eq!(csv_escape("say \"hi\""), "\"say \"\"hi\"\"\"");
    }

    #[test]
    fn screener_parses_sort_by_variants() {
        for (flag, expected) in [
            ("apr", PoolSortBy::Apr),
            ("volume", PoolSortBy::Volume),
            ("fees-tvl", PoolSortBy::FeesTvl),
            ("tvl", PoolSortBy::Tvl),
            ("net-edge", PoolSortBy::NetEdge),
        ] {
            let cli = Cli::try_parse_from(["apogee", "screener", "--sort-by", flag]).expect(flag);
            match cli.command {
                Commands::Screener(args) => assert_eq!(args.sort_by, expected),
                _ => panic!("expected screener"),
            }
        }
        assert!(Cli::try_parse_from(["apogee", "screener", "--sort-by", "nope"]).is_err());
    }

    #[test]
    fn screener_accepts_multi_chain_and_overrides() {
        let cli = Cli::try_parse_from([
            "apogee",
            "screener",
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
            Commands::Screener(args) => {
                assert_eq!(
                    args.chain.as_deref(),
                    Some([ChainName::Base, ChainName::Ethereum].as_slice())
                );
                assert_eq!(args.lookback_hours, Some(12));
                assert_eq!(args.limit, Some(10));
                assert!(args.json);
            }
            _ => panic!("expected screener"),
        }
    }

    #[test]
    fn screener_rejects_out_of_range_args() {
        assert!(Cli::try_parse_from(["apogee", "screener", "--lookback-hours", "0"]).is_err());
        assert!(Cli::try_parse_from(["apogee", "screener", "--lookback-hours", "169"]).is_err());
        assert!(Cli::try_parse_from(["apogee", "screener", "--limit", "0"]).is_err());
        assert!(Cli::try_parse_from(["apogee", "screener", "--limit", "501"]).is_err());
    }

    #[test]
    fn research_and_nested_pools_no_longer_parse() {
        assert!(Cli::try_parse_from(["apogee", "research"]).is_err());
        assert!(Cli::try_parse_from(["apogee", "research", "pools"]).is_err());
        assert!(Cli::try_parse_from(["apogee", "screener", "pools"]).is_err());
    }

    #[test]
    fn accumulate_single_chain_fail_returns_err() {
        let mut sources = Vec::new();
        let mut pools = Vec::new();
        let mut errors = Vec::new();
        let mut enrichment = EnrichmentSummary::default();
        let result = accumulate_chain_result(
            false,
            ChainName::Base,
            Err(eyre::eyre!("subgraph down")),
            &mut sources,
            &mut pools,
            &mut errors,
            &mut enrichment,
        );
        assert!(result.is_err());
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].chain, ChainName::Base);
        assert!(sources.is_empty());
        assert_eq!(enrichment, EnrichmentSummary::default());
    }

    #[test]
    fn accumulate_multi_one_fail_keeps_survivors() {
        let mut sources = Vec::new();
        let mut pools = Vec::new();
        let mut errors = Vec::new();
        let mut enrichment = EnrichmentSummary::default();
        accumulate_chain_result(
            true,
            ChainName::Base,
            Ok(sample_report()),
            &mut sources,
            &mut pools,
            &mut errors,
            &mut enrichment,
        )
        .expect("ok");
        accumulate_chain_result(
            true,
            ChainName::Ethereum,
            Err(eyre::eyre!("stale")),
            &mut sources,
            &mut pools,
            &mut errors,
            &mut enrichment,
        )
        .expect("soft fail");
        assert_eq!(sources.len(), 1);
        assert_eq!(pools.len(), 1);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].chain, ChainName::Ethereum);
        ensure_any_sources(&sources, &errors).expect("has survivors");
    }

    #[test]
    fn ensure_any_sources_all_failed_errors() {
        let errors = vec![ChainDiscoveryError {
            chain: ChainName::Base,
            message: "boom".into(),
        }];
        let err = ensure_any_sources(&[], &errors).unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("all selected chains"), "got: {message}");
        assert!(message.contains("base"), "got: {message}");
    }

    #[test]
    fn accumulate_multi_all_ok_merges_sources() {
        let mut sources = Vec::new();
        let mut pools = Vec::new();
        let mut errors = Vec::new();
        let mut enrichment = EnrichmentSummary::default();
        let mut second = sample_report();
        second.sources[0].chain = ChainName::Ethereum;
        second.pools[0].key.chain = ChainName::Ethereum;
        accumulate_chain_result(
            true,
            ChainName::Base,
            Ok(sample_report()),
            &mut sources,
            &mut pools,
            &mut errors,
            &mut enrichment,
        )
        .unwrap();
        accumulate_chain_result(
            true,
            ChainName::Ethereum,
            Ok(second),
            &mut sources,
            &mut pools,
            &mut errors,
            &mut enrichment,
        )
        .unwrap();
        assert_eq!(sources.len(), 2);
        assert_eq!(pools.len(), 2);
        assert!(errors.is_empty());
    }

    #[test]
    fn accumulate_merges_enrichment_summaries_across_chains() {
        let mut sources = Vec::new();
        let mut pools = Vec::new();
        let mut errors = Vec::new();
        let mut enrichment = EnrichmentSummary::default();

        let mut base = sample_report();
        base.enrichment = Some(EnrichmentSummary {
            attempted: 3,
            succeeded: 2,
            skipped_cap: 1,
            skipped_non_base: 0,
            fetch_failures: 1,
        });
        let mut eth = sample_report();
        eth.sources[0].chain = ChainName::Ethereum;
        eth.pools[0].key.chain = ChainName::Ethereum;
        eth.enrichment = Some(EnrichmentSummary {
            attempted: 0,
            succeeded: 0,
            skipped_cap: 0,
            skipped_non_base: 5,
            fetch_failures: 0,
        });

        accumulate_chain_result(
            true,
            ChainName::Base,
            Ok(base),
            &mut sources,
            &mut pools,
            &mut errors,
            &mut enrichment,
        )
        .unwrap();
        accumulate_chain_result(
            true,
            ChainName::Ethereum,
            Ok(eth),
            &mut sources,
            &mut pools,
            &mut errors,
            &mut enrichment,
        )
        .unwrap();

        assert_eq!(enrichment.attempted, 3);
        assert_eq!(enrichment.succeeded, 2);
        assert_eq!(enrichment.skipped_cap, 1);
        assert_eq!(enrichment.skipped_non_base, 5);
        assert_eq!(enrichment.fetch_failures, 1);
        assert!(enrichment.has_operator_notes());

        let report = merge_and_rank_snapshots_with_errors(
            sources,
            pools,
            10,
            errors,
            PoolSortBy::Apr,
            Some(enrichment),
        )
        .unwrap();
        let note = print_enrichment_notes(&report).expect("operator notes");
        assert!(note.contains("enrichment cap"), "{note}");
        assert!(note.contains("non-Base"), "{note}");
        assert!(note.contains("fetch failure"), "{note}");
    }
}
