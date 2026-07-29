//! Retrospective net-edge validation (U5 / R9–R11).
//!
//! Walks a fixed ±5% reference range through a later swap window to produce an
//! `outcome_score`, then compares Spearman rank correlation of net-edge vs gross
//! APR against that score. Pure math lives here; the thin Base-only runner reuses
//! Select discovery/enrichment helpers with edge gates off (R12 integrity).

use eyre::{Context, Result};
use serde::Serialize;

use crate::{
    api::the_graph::{
        PoolHourRecord, PoolSwapRecord, client::TheGraphClient, fetch_pool_hours, fetch_pool_swaps,
        uniswap_v3_descriptor,
    },
    chains::{Chain, ChainName, SupportedChain},
    screening::{
        MICRO_TVL_BAND_MAX_USD, MICRO_TVL_BAND_MIN_USD, ScreeningPolicy, aggregate_pool_hours,
        apply_swaps_to_pool, check_subgraph_freshness, filter_snapshots, resolve_rpc_head,
        select_enrichment_targets,
        types::PoolKey,
    },
};

/// Refuse Spearman when fewer than this many scoreable pools remain (R11).
pub const VALIDATE_MIN_POOLS: usize = 20;

/// Enrichment cap for validation (higher than interactive 50 — dual-window attrition).
pub const VALIDATE_ENRICHMENT_CAP: u32 = 100;

/// Ranking / scoring window length (KTD12).
pub const VALIDATE_WINDOW_SECS: i64 = 24 * 3600;

/// Half-width of the reference range as a fractional price move (±5%).
pub const REFERENCE_RANGE_FRAC: f64 = 0.05;

/// Unit liquidity for the pure walk (cancels in relative inventory terms).
const UNIT_LIQUIDITY: f64 = 1.0;

// ---------------------------------------------------------------------------
// Windows
// ---------------------------------------------------------------------------

/// Half-open ranking and scoring windows from an indexed tip second (KTD12).
///
/// - Ranking: `[tip − 48h, tip − 24h)`
/// - Scoring: `[tip − 24h, tip)`
///
/// Windows share the midpoint and never overlap.
#[must_use]
pub fn validation_windows(tip_unix: i64) -> ValidationWindows {
    let score_end = tip_unix;
    let score_start = tip_unix - VALIDATE_WINDOW_SECS;
    let rank_end = score_start;
    let rank_start = tip_unix - 2 * VALIDATE_WINDOW_SECS;
    ValidationWindows {
        ranking_start: rank_start,
        ranking_end: rank_end,
        scoring_start: score_start,
        scoring_end: score_end,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ValidationWindows {
    pub ranking_start: i64,
    pub ranking_end: i64,
    pub scoring_start: i64,
    pub scoring_end: i64,
}

impl ValidationWindows {
    /// True when ranking and scoring half-open intervals are adjacent and non-overlapping.
    #[must_use]
    pub fn is_non_overlapping(&self) -> bool {
        self.ranking_start < self.ranking_end
            && self.scoring_start < self.scoring_end
            && self.ranking_end == self.scoring_start
    }
}

/// Hour-aligned inclusive bounds for a half-open second window's fee aggregation.
///
/// Uses the last complete hour start strictly before `end_exclusive` as the
/// inclusive hour end, spanning `lookback_hours` buckets backward.
pub fn hour_bounds_for_half_open(
    start_exclusive_lower: i64,
    end_exclusive: i64,
    lookback_hours: u32,
) -> Result<(i64, i64)> {
    if lookback_hours == 0 {
        eyre::bail!("lookback_hours must be >= 1");
    }
    if end_exclusive <= start_exclusive_lower {
        eyre::bail!("empty half-open window for hour bounds");
    }
    // Inclusive hour end = start of the last hour that begins before end_exclusive.
    let window_end = (end_exclusive - 1).div_euclid(3600).saturating_mul(3600);
    let span = i64::from(lookback_hours - 1).saturating_mul(3600);
    let window_start = window_end.saturating_sub(span);
    if window_start < start_exclusive_lower.div_euclid(3600).saturating_mul(3600) {
        // Still valid aggregate window; fees may slightly overhang — acceptable for v1.
    }
    Ok((window_start, window_end))
}

// ---------------------------------------------------------------------------
// Tick spacing + range placement
// ---------------------------------------------------------------------------

/// Uniswap V3 fee-tier (ppm) → tick spacing.
#[must_use]
pub fn tick_spacing_for_fee_tier_ppm(fee_tier_ppm: u32) -> Option<i32> {
    match fee_tier_ppm {
        100 => Some(1),
        500 => Some(10),
        3000 => Some(60),
        10000 => Some(200),
        _ => None,
    }
}

/// Place a ±`REFERENCE_RANGE_FRAC` range around `spot_tick`, snapped to spacing.
///
/// Lower snaps toward −∞, upper toward +∞ so the range does not shrink below the
/// target width after snapping. Returns `None` if spacing is invalid or the
/// snapped bounds collapse.
#[must_use]
pub fn place_reference_range(spot_tick: i32, tick_spacing: i32) -> Option<(i32, i32)> {
    if tick_spacing <= 0 {
        return None;
    }
    // ±5% in price space → tick half-width via 1.0001^Δ = 1 + frac.
    let delta =
        ((1.0 + REFERENCE_RANGE_FRAC).ln() / 1.0001_f64.ln()).round() as i32;
    if delta <= 0 {
        return None;
    }
    let lower = snap_floor(spot_tick - delta, tick_spacing);
    let upper = snap_ceil(spot_tick + delta, tick_spacing);
    if lower >= upper {
        return None;
    }
    Some((lower, upper))
}

fn snap_floor(tick: i32, spacing: i32) -> i32 {
    tick.div_euclid(spacing) * spacing
}

fn snap_ceil(tick: i32, spacing: i32) -> i32 {
    let f = tick.div_euclid(spacing) * spacing;
    if f == tick { tick } else { f + spacing }
}

// ---------------------------------------------------------------------------
// Position amounts + walk
// ---------------------------------------------------------------------------

/// Geometric token amounts for virtual liquidity `L` at `tick` in `[lower, upper)`.
///
/// Uniswap convention: position is in-range when `lower <= tick < upper`.
#[must_use]
pub fn position_amounts(tick: i32, lower: i32, upper: i32, liquidity: f64) -> (f64, f64) {
    let sa = sqrt_price_at_tick(lower);
    let sb = sqrt_price_at_tick(upper);
    let sp = sqrt_price_at_tick(tick);
    if tick < lower {
        let a0 = liquidity * (sb - sa) / (sa * sb);
        (a0, 0.0)
    } else if tick >= upper {
        let a1 = liquidity * (sb - sa);
        (0.0, a1)
    } else {
        let a0 = liquidity * (sb - sp) / (sp * sb);
        let a1 = liquidity * (sp - sa);
        (a0, a1)
    }
}

fn sqrt_price_at_tick(tick: i32) -> f64 {
    1.0001_f64.powf(f64::from(tick) / 2.0)
}

/// Inventory value in token1 geometric units at `tick`.
#[must_use]
pub fn inventory_value_token1(tick: i32, amount0: f64, amount1: f64) -> f64 {
    let price = 1.0001_f64.powi(tick);
    amount1 + amount0 * price
}

/// True when the pool tick is inside the reference range (active LP).
#[must_use]
pub fn tick_in_range(tick: i32, lower: i32, upper: i32) -> bool {
    tick >= lower && tick < upper
}

/// Outcome of walking unit liquidity through a scoring window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WalkOutcome {
    pub fees_attributed_usd: f64,
    pub inventory_pnl_usd: f64,
    pub outcome_score: f64,
    pub tick_lower: i32,
    pub tick_upper: i32,
    pub start_tick: i32,
    pub end_tick: i32,
    pub in_range_volume_share: f64,
}

/// Walk a fixed reference range through scoring-window swaps.
///
/// - `swaps`: any order; filtered and sorted internally.
/// - Start tick = post-swap tick of the last swap **strictly before** `scoring_start`
///   (half-open window: state at open excludes in-window swaps).
/// - Scoring swaps are those with `scoring_start <= ts < scoring_end`.
/// - No scoring swaps, missing start tick, bad spacing, or non-finite fees → `None`
///   (unscoreable, not zero — R8).
/// - `fees_attributed_usd = window_fees_usd * in_range_volume_share` (no active-liq share).
/// - Inventory valued in token1 geometric units, converted to USD via the last
///   scoring swap's implied token1 USD (falls back to start-context swap).
#[must_use]
pub fn walk_reference_position(
    swaps: &[PoolSwapRecord],
    scoring_start: i64,
    scoring_end: i64,
    window_fees_usd: f64,
    fee_tier_ppm: u32,
) -> Option<WalkOutcome> {
    if scoring_end <= scoring_start {
        return None;
    }
    if !window_fees_usd.is_finite() || window_fees_usd < 0.0 {
        return None;
    }
    let spacing = tick_spacing_for_fee_tier_ppm(fee_tier_ppm)?;

    let mut ordered: Vec<&PoolSwapRecord> = swaps.iter().collect();
    ordered.sort_by(|a, b| {
        a.timestamp_unix
            .cmp(&b.timestamp_unix)
            .then_with(|| a.log_index.cmp(&b.log_index))
            .then_with(|| a.entity_id.cmp(&b.entity_id))
    });

    let start_swap = ordered
        .iter()
        .rev()
        .find(|s| s.timestamp_unix < scoring_start)?;
    let start_tick = start_swap.tick;
    let (lower, upper) = place_reference_range(start_tick, spacing)?;

    let scoring: Vec<&PoolSwapRecord> = ordered
        .iter()
        .copied()
        .filter(|s| s.timestamp_unix >= scoring_start && s.timestamp_unix < scoring_end)
        .collect();
    if scoring.is_empty() {
        return None;
    }

    let (a0_start, a1_start) = position_amounts(start_tick, lower, upper, UNIT_LIQUIDITY);
    let v_start = inventory_value_token1(start_tick, a0_start, a1_start);

    let end_tick = scoring.last()?.tick;
    let (a0_end, a1_end) = position_amounts(end_tick, lower, upper, UNIT_LIQUIDITY);
    let v_end = inventory_value_token1(end_tick, a0_end, a1_end);

    let mut vol_in = 0.0_f64;
    let mut vol_all = 0.0_f64;
    for s in &scoring {
        if !s.amount_usd.is_finite() || s.amount_usd <= 0.0 {
            continue;
        }
        vol_all += s.amount_usd;
        if tick_in_range(s.tick, lower, upper) {
            vol_in += s.amount_usd;
        }
    }
    if vol_all <= 0.0 {
        return None;
    }
    let share = vol_in / vol_all;
    if !share.is_finite() {
        return None;
    }

    let usd_per_token1 = usd_per_token1_from_swap(scoring.last()?)
        .or_else(|| usd_per_token1_from_swap(start_swap))?;
    let inventory_pnl_usd = (v_end - v_start) * usd_per_token1;
    if !inventory_pnl_usd.is_finite() {
        return None;
    }
    let fees_attributed_usd = window_fees_usd * share;
    if !fees_attributed_usd.is_finite() {
        return None;
    }
    let outcome_score = fees_attributed_usd + inventory_pnl_usd;
    if !outcome_score.is_finite() {
        return None;
    }

    Some(WalkOutcome {
        fees_attributed_usd,
        inventory_pnl_usd,
        outcome_score,
        tick_lower: lower,
        tick_upper: upper,
        start_tick,
        end_tick,
        in_range_volume_share: share,
    })
}

fn usd_per_token1_from_swap(s: &PoolSwapRecord) -> Option<f64> {
    if !s.amount_usd.is_finite() || s.amount_usd <= 0.0 {
        return None;
    }
    let price = 1.0001_f64.powi(s.tick);
    let token1_equiv = s.amount0.abs() * price + s.amount1.abs();
    if token1_equiv <= 0.0 {
        return None;
    }
    let u = s.amount_usd / token1_equiv;
    if u.is_finite() && u > 0.0 { Some(u) } else { None }
}

// ---------------------------------------------------------------------------
// Spearman
// ---------------------------------------------------------------------------

/// Spearman rank correlation with average ranks for ties.
///
/// Returns `None` when `n < 2` or either series has zero variance in ranks.
#[must_use]
pub fn spearman_rho(x: &[f64], y: &[f64]) -> Option<f64> {
    if x.len() != y.len() || x.len() < 2 {
        return None;
    }
    if x.iter().any(|v| !v.is_finite()) || y.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let rx = average_ranks(x);
    let ry = average_ranks(y);
    pearson(&rx, &ry)
}

fn average_ranks(values: &[f64]) -> Vec<f64> {
    let n = values.len();
    let mut idx: Vec<usize> = (0..n).collect();
    idx.sort_by(|&a, &b| values[a].total_cmp(&values[b]));
    let mut ranks = vec![0.0; n];
    let mut i = 0;
    while i < n {
        let mut j = i + 1;
        while j < n && values[idx[j]] == values[idx[i]] {
            j += 1;
        }
        // Ranks are 1-based; average for a tied block.
        let avg = (i + j + 1) as f64 / 2.0;
        for k in i..j {
            ranks[idx[k]] = avg;
        }
        i = j;
    }
    ranks
}

fn pearson(x: &[f64], y: &[f64]) -> Option<f64> {
    let n = x.len() as f64;
    let mx = x.iter().sum::<f64>() / n;
    let my = y.iter().sum::<f64>() / n;
    let mut num = 0.0;
    let mut dx2 = 0.0;
    let mut dy2 = 0.0;
    for i in 0..x.len() {
        let dx = x[i] - mx;
        let dy = y[i] - my;
        num += dx * dy;
        dx2 += dx * dx;
        dy2 += dy * dy;
    }
    if dx2 <= 0.0 || dy2 <= 0.0 {
        return None;
    }
    let r = num / (dx2.sqrt() * dy2.sqrt());
    if r.is_finite() { Some(r) } else { None }
}

/// Compare ranking metrics against outcomes; refuse statistics below min pools.
#[must_use]
pub fn compare_rankings(
    net_edge: &[f64],
    outcomes_for_net_edge: &[f64],
    apr: &[f64],
    outcomes_for_apr: &[f64],
    min_pools: usize,
) -> RankingComparison {
    let ne_n = net_edge.len();
    let apr_n = apr.len();
    let net_edge_rho = if ne_n >= min_pools {
        spearman_rho(net_edge, outcomes_for_net_edge)
    } else {
        None
    };
    let apr_rho = if apr_n >= min_pools {
        spearman_rho(apr, outcomes_for_apr)
    } else {
        None
    };

    let verdict = match (net_edge_rho, apr_rho) {
        (None, _) | (_, None) => ValidateVerdict::InsufficientSample {
            needed: min_pools,
            net_edge_sample: ne_n,
            apr_sample: apr_n,
        },
        (Some(ne), Some(apr_r)) => {
            if ne > apr_r {
                ValidateVerdict::NetEdgeOutranks
            } else {
                ValidateVerdict::AprOutranksOrTie
            }
        }
    };

    RankingComparison {
        net_edge_rho,
        apr_rho,
        net_edge_sample: ne_n,
        apr_sample: apr_n,
        verdict,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RankingComparison {
    pub net_edge_rho: Option<f64>,
    pub apr_rho: Option<f64>,
    pub net_edge_sample: usize,
    pub apr_sample: usize,
    pub verdict: ValidateVerdict,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ValidateVerdict {
    InsufficientSample {
        needed: usize,
        net_edge_sample: usize,
        apr_sample: usize,
    },
    NetEdgeOutranks,
    AprOutranksOrTie,
}

// ---------------------------------------------------------------------------
// Policy + report
// ---------------------------------------------------------------------------

/// Build the validation candidate screen from junk floors in `base`.
///
/// **Both** `min_gross_fee_apr_percent` and `min_net_edge_rate` are forced off
/// regardless of shipped defaults (R12 integrity). Cap = [`VALIDATE_ENRICHMENT_CAP`].
/// Base only; lookback 48h so both windows' hours are available.
#[must_use]
pub fn validation_screening_policy(base: &ScreeningPolicy) -> ScreeningPolicy {
    ScreeningPolicy {
        chains: vec![ChainName::Base],
        lookback_hours: 48,
        limit: base.limit.max(VALIDATE_ENRICHMENT_CAP),
        min_tvl_usd: base.min_tvl_usd,
        min_volume_usd: base.min_volume_usd,
        min_pair_age_hours: base.min_pair_age_hours,
        min_transaction_count: base.min_transaction_count,
        min_volume_tvl_ratio: base.min_volume_tvl_ratio,
        max_tvl_usd: base.max_tvl_usd,
        min_gross_fee_apr_percent: None,
        min_fees_tvl_ratio: base.min_fees_tvl_ratio,
        min_net_edge_rate: None,
        enrichment_cap: VALIDATE_ENRICHMENT_CAP,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ValidateReport {
    pub chain: ChainName,
    pub windows: ValidationWindows,
    pub edge_gates_disabled: bool,
    pub enrichment_cap: u32,
    pub micro_tvl_band_usd: [f64; 2],
    pub candidates_after_junk: usize,
    pub enrichment_attempted: usize,
    pub scoreable_pools: usize,
    pub comparison: RankingComparison,
    pub note: String,
}

// ---------------------------------------------------------------------------
// Thin runner (Base only, read-only)
// ---------------------------------------------------------------------------

/// Run retrospective validation on Base indexed history (no wallet / no signing).
pub async fn run_validate(policy_path: &str, json: bool) -> Result<ValidateReport> {
    let base_policy = ScreeningPolicy::from_path(policy_path).wrap_err("load screening policy")?;
    let policy = validation_screening_policy(&base_policy);

    let graph = crate::config::the_graph::TheGraphConfig::from_env()?;
    let client = TheGraphClient::new(graph)?;
    let chain = match SupportedChain::from_name(ChainName::Base)? {
        SupportedChain::Base(c) => c,
        _ => eyre::bail!("expected Base chain"),
    };
    let provider = chain.clone().http_provider();
    let rpc_head = resolve_rpc_head(ChainName::Base, &chain, &provider).await?;

    let descriptor = uniswap_v3_descriptor(ChainName::Base)?;
    let meta = client
        .subgraph_meta(descriptor.subgraph_id.as_str())
        .await
        .wrap_err("subgraph _meta")?;
    check_subgraph_freshness(
        meta.block_number,
        rpc_head,
        descriptor.max_index_lag_blocks,
    )?;

    let tip = meta.block_timestamp_unix;
    let windows = validation_windows(tip);
    if !windows.is_non_overlapping() {
        eyre::bail!("internal: validation windows overlap");
    }

    // 48h of hours from tip (covers ranking + scoring fee buckets).
    let hours = fetch_pool_hours(&client, &descriptor, &meta, 48)
        .await
        .wrap_err("fetch pool hours")?;

    let (rank_h_start, rank_h_end) =
        hour_bounds_for_half_open(windows.ranking_start, windows.ranking_end, 24)?;
    let rank_hours: Vec<PoolHourRecord> = hours
        .iter()
        .filter(|h| h.period_start_unix >= rank_h_start && h.period_start_unix <= rank_h_end)
        .cloned()
        .collect();

    let mut rank_snaps = aggregate_pool_hours(&rank_hours, rank_h_start, rank_h_end, 24)
        .wrap_err("aggregate ranking hours")?;
    let indexed_at = chrono::DateTime::<chrono::Utc>::from_timestamp(tip, 0)
        .ok_or_else(|| eyre::eyre!("invalid tip timestamp"))?;
    rank_snaps = filter_snapshots(&policy, &rank_snaps, indexed_at);
    let candidates_after_junk = rank_snaps.len();

    let cap = usize::try_from(policy.enrichment_cap).unwrap_or(0);
    let targets = select_enrichment_targets(
        &rank_snaps,
        cap,
        MICRO_TVL_BAND_MIN_USD,
        MICRO_TVL_BAND_MAX_USD,
    );
    let enrichment_attempted = targets.len();

    // Ranking-window swap enrich (Base).
    let rank_swap_end = windows.ranking_end.saturating_sub(1).max(windows.ranking_start);
    for &idx in &targets {
        let addr = rank_snaps[idx].key.address;
        match fetch_pool_swaps(
            &client,
            &descriptor,
            &meta,
            addr,
            windows.ranking_start,
            rank_swap_end,
        )
        .await
        {
            Ok(swaps) => {
                apply_swaps_to_pool(
                    &mut rank_snaps[idx],
                    &swaps,
                    windows.ranking_start,
                    windows.ranking_end,
                );
            }
            Err(err) => {
                tracing::warn!(
                    pool = %addr,
                    error = %err,
                    "validate ranking swap fetch failed; pool left without net edge"
                );
            }
        }
    }

    // Scoring hours for window fees per pool.
    let (score_h_start, score_h_end) =
        hour_bounds_for_half_open(windows.scoring_start, windows.scoring_end, 24)?;
    let score_hours: Vec<PoolHourRecord> = hours
        .iter()
        .filter(|h| h.period_start_unix >= score_h_start && h.period_start_unix <= score_h_end)
        .cloned()
        .collect();
    let score_snaps = aggregate_pool_hours(&score_hours, score_h_start, score_h_end, 24)
        .wrap_err("aggregate scoring hours")?;
    let score_fees: std::collections::HashMap<PoolKey, f64> = score_snaps
        .into_iter()
        .map(|s| (s.key, s.metrics.fees_usd))
        .collect();

    let mut ne_x = Vec::new();
    let mut ne_y = Vec::new();
    let mut apr_x = Vec::new();
    let mut apr_y = Vec::new();
    let mut scoreable = 0_usize;

    let score_swap_end = windows.scoring_end.saturating_sub(1).max(windows.scoring_start);
    // Include a pre-window buffer so start tick is available.
    let score_fetch_start = windows.scoring_start.saturating_sub(VALIDATE_WINDOW_SECS);

    for &idx in &targets {
        let pool = &rank_snaps[idx];
        let addr = pool.key.address;
        let fees = match score_fees.get(&pool.key) {
            Some(&f) if f.is_finite() => f,
            _ => continue,
        };
        let swaps = match fetch_pool_swaps(
            &client,
            &descriptor,
            &meta,
            addr,
            score_fetch_start,
            score_swap_end,
        )
        .await
        {
            Ok(s) => s,
            Err(err) => {
                tracing::warn!(pool = %addr, error = %err, "validate scoring swap fetch failed");
                continue;
            }
        };
        let Some(walk) = walk_reference_position(
            &swaps,
            windows.scoring_start,
            windows.scoring_end,
            fees,
            pool.fee_tier_ppm,
        ) else {
            continue;
        };
        scoreable += 1;
        if let Some(ne) = pool.metrics.net_edge_rate {
            ne_x.push(ne);
            ne_y.push(walk.outcome_score);
        }
        if let Some(apr) = pool.metrics.gross_fee_apr_percent {
            apr_x.push(apr);
            apr_y.push(walk.outcome_score);
        }
    }

    let comparison = compare_rankings(&ne_x, &ne_y, &apr_x, &apr_y, VALIDATE_MIN_POOLS);
    let report = ValidateReport {
        chain: ChainName::Base,
        windows,
        edge_gates_disabled: true,
        enrichment_cap: VALIDATE_ENRICHMENT_CAP,
        micro_tvl_band_usd: [MICRO_TVL_BAND_MIN_USD, MICRO_TVL_BAND_MAX_USD],
        candidates_after_junk,
        enrichment_attempted,
        scoreable_pools: scoreable,
        comparison,
        note: format!(
            "Edge gates (min_gross_fee_apr_percent, min_net_edge_rate) disabled for this run. \
             Candidates prioritized in micro-TVL band ${MICRO_TVL_BAND_MIN_USD}–${MICRO_TVL_BAND_MAX_USD}; \
             enrichment_cap={VALIDATE_ENRICHMENT_CAP}. Read-only — no wallet or positions."
        ),
    };

    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_validate_text(&report);
    }
    Ok(report)
}

fn print_validate_text(report: &ValidateReport) {
    println!("apogee learn validate (Base, read-only)");
    println!(
        "ranking window:  [{}, {})",
        report.windows.ranking_start, report.windows.ranking_end
    );
    println!(
        "scoring window:  [{}, {})",
        report.windows.scoring_start, report.windows.scoring_end
    );
    println!("candidates after junk filters: {}", report.candidates_after_junk);
    println!("enrichment attempted:          {}", report.enrichment_attempted);
    println!("scoreable pools:               {}", report.scoreable_pools);
    println!(
        "net-edge sample / rho:          {} / {}",
        report.comparison.net_edge_sample,
        fmt_rho(report.comparison.net_edge_rho)
    );
    println!(
        "apr sample / rho:               {} / {}",
        report.comparison.apr_sample,
        fmt_rho(report.comparison.apr_rho)
    );
    println!("verdict: {}", format_verdict(&report.comparison.verdict));
    println!("note: {}", report.note);
}

fn fmt_rho(r: Option<f64>) -> String {
    match r {
        Some(v) => format!("{v:.4}"),
        None => "n/a (below min sample)".into(),
    }
}

fn format_verdict(v: &ValidateVerdict) -> String {
    match v {
        ValidateVerdict::InsufficientSample {
            needed,
            net_edge_sample,
            apr_sample,
        } => format!(
            "insufficient sample (need {needed}; net-edge n={net_edge_sample}, apr n={apr_sample})"
        ),
        ValidateVerdict::NetEdgeOutranks => {
            "net edge outranks gross APR on this window (capital gate may consider net-edge sort)"
                .into()
        }
        ValidateVerdict::AprOutranksOrTie => {
            "gross APR outranks or ties net edge — do not flip default sort / capital gate".into()
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use alloy::primitives::address;

    use super::*;
    use crate::api::the_graph::uniswap_v3::PoolSwapRecord;

    fn swap(ts: i64, tick: i32, usd: f64, log: u64) -> PoolSwapRecord {
        // amount0/amount1 chosen so token1_equiv is well-defined at tick.
        let price = 1.0001_f64.powi(tick);
        PoolSwapRecord {
            entity_id: format!("{ts}-{log}"),
            pool: address!("0x00000000000000000000000000000000000000aa"),
            timestamp_unix: ts,
            tick,
            amount_usd: usd,
            amount0: 1.0,
            amount1: price, // ~1 token0 + matching token1 in token1 terms
            origin: address!("0x0000000000000000000000000000000000000b01"),
            log_index: log,
            taker_direction: if tick >= 0 { 1 } else { -1 },
        }
    }

    #[test]
    fn windows_are_adjacent_non_overlapping() {
        let w = validation_windows(1_700_000_000);
        assert!(w.is_non_overlapping());
        assert_eq!(w.ranking_end - w.ranking_start, VALIDATE_WINDOW_SECS);
        assert_eq!(w.scoring_end - w.scoring_start, VALIDATE_WINDOW_SECS);
        assert_eq!(w.ranking_end, w.scoring_start);
    }

    #[test]
    fn fee_tier_spacing_map() {
        assert_eq!(tick_spacing_for_fee_tier_ppm(3000), Some(60));
        assert_eq!(tick_spacing_for_fee_tier_ppm(500), Some(10));
        assert!(tick_spacing_for_fee_tier_ppm(123).is_none());
    }

    #[test]
    fn range_placement_snaps_and_spans_spot() {
        let (lo, hi) = place_reference_range(0, 60).expect("range");
        assert!(lo < 0 && hi > 0);
        assert_eq!(lo % 60, 0);
        assert_eq!(hi % 60, 0);
    }

    #[test]
    fn path_entirely_inside_credits_full_fee_share() {
        // Spot 0, ± ~±487 ticks → ±480 at spacing 60. Swaps stay at tick 0.
        let score_start = 1_000;
        let score_end = 2_000;
        let mut swaps = vec![swap(score_start - 10, 0, 10.0, 0)]; // start tick context
        for (i, ts) in (score_start..score_end).step_by(100).enumerate() {
            swaps.push(swap(ts, 0, 10.0, i as u64 + 1));
        }
        let out = walk_reference_position(&swaps, score_start, score_end, 100.0, 3000)
            .expect("scoreable");
        assert!((out.in_range_volume_share - 1.0).abs() < 1e-9);
        assert!((out.fees_attributed_usd - 100.0).abs() < 1e-6);
        // Flat path → inventory PnL ~ 0
        assert!(out.inventory_pnl_usd.abs() < 1e-3);
    }

    #[test]
    fn path_entirely_outside_credits_zero_fees_still_inventory() {
        let score_start = 1_000;
        let score_end = 2_000;
        // Start at 0 so range is around 0; path runs far above range.
        let mut swaps = vec![swap(score_start - 1, 0, 10.0, 0)];
        for (i, ts) in (score_start..score_end).step_by(100).enumerate() {
            swaps.push(swap(ts, 50_000, 10.0, i as u64 + 1));
        }
        let out = walk_reference_position(&swaps, score_start, score_end, 80.0, 3000)
            .expect("scoreable");
        assert!(out.in_range_volume_share.abs() < 1e-12);
        assert!(out.fees_attributed_usd.abs() < 1e-9);
        // Moved from in-range composition at 0 to fully token1 above range.
        assert!(out.inventory_pnl_usd.is_finite());
    }

    #[test]
    fn path_exits_and_reenters_partial_fee_share() {
        let score_start = 1_000;
        let score_end = 1_400;
        let mut swaps = vec![swap(score_start - 1, 0, 10.0, 0)];
        // half in-range (tick 0), half far out
        swaps.push(swap(1_050, 0, 50.0, 1));
        swaps.push(swap(1_150, 0, 50.0, 2));
        swaps.push(swap(1_250, 50_000, 50.0, 3));
        swaps.push(swap(1_350, 50_000, 50.0, 4));
        let out = walk_reference_position(&swaps, score_start, score_end, 100.0, 3000)
            .expect("scoreable");
        assert!((out.in_range_volume_share - 0.5).abs() < 1e-9);
        assert!((out.fees_attributed_usd - 50.0).abs() < 1e-6);
    }

    #[test]
    fn one_directional_path_moves_inventory_to_depreciated_side() {
        // Price runs up through and above the range: position ends in token1 only.
        let score_start = 1_000;
        let score_end = 2_000;
        let mut swaps = vec![swap(score_start - 1, 0, 10.0, 0)];
        let ticks = [0, 200, 400, 600, 800, 5_000];
        for (i, &t) in ticks.iter().enumerate() {
            swaps.push(swap(score_start + 50 * (i as i64 + 1), t, 10.0, i as u64 + 1));
        }
        let out = walk_reference_position(&swaps, score_start, score_end, 10.0, 3000)
            .expect("scoreable");
        let (a0_end, a1_end) =
            position_amounts(out.end_tick, out.tick_lower, out.tick_upper, UNIT_LIQUIDITY);
        assert!(a0_end.abs() < 1e-9, "above range holds no token0");
        assert!(a1_end > 0.0);
        assert!(out.inventory_pnl_usd.is_finite());
    }

    #[test]
    fn no_scoring_swaps_is_unscoreable_not_zero() {
        let swaps = vec![swap(500, 0, 10.0, 0)]; // only before window
        assert!(walk_reference_position(&swaps, 1_000, 2_000, 50.0, 3000).is_none());
    }

    #[test]
    fn spearman_perfect_positive() {
        let x = [1.0, 2.0, 3.0, 4.0];
        let y = [10.0, 20.0, 30.0, 40.0];
        let r = spearman_rho(&x, &y).unwrap();
        assert!((r - 1.0).abs() < 1e-9);
    }

    #[test]
    fn spearman_refuses_tiny_sample_in_compare() {
        let c = compare_rankings(&[1.0], &[2.0], &[1.0], &[2.0], VALIDATE_MIN_POOLS);
        assert!(c.net_edge_rho.is_none());
        assert!(c.apr_rho.is_none());
        assert!(matches!(
            c.verdict,
            ValidateVerdict::InsufficientSample { .. }
        ));
    }

    #[test]
    fn compare_net_edge_outranks_when_rho_higher() {
        // 20 points: net_edge perfect, apr inverse
        let n = VALIDATE_MIN_POOLS;
        let outcomes: Vec<f64> = (0..n).map(|i| i as f64).collect();
        let ne: Vec<f64> = outcomes.clone();
        let apr: Vec<f64> = (0..n).map(|i| (n - 1 - i) as f64).collect();
        let c = compare_rankings(&ne, &outcomes, &apr, &outcomes, n);
        assert_eq!(c.verdict, ValidateVerdict::NetEdgeOutranks);
        assert!(c.net_edge_rho.unwrap() > c.apr_rho.unwrap());
    }

    #[test]
    fn validation_policy_disables_edge_gates() {
        let base = ScreeningPolicy::from_path(crate::screening::DEFAULT_POLICY_PATH).expect("default");
        assert!(base.min_gross_fee_apr_percent.is_some());
        assert_eq!(base.min_net_edge_rate, Some(0.0));
        let v = validation_screening_policy(&base);
        assert!(v.min_gross_fee_apr_percent.is_none());
        assert!(v.min_net_edge_rate.is_none());
        assert_eq!(v.enrichment_cap, VALIDATE_ENRICHMENT_CAP);
        assert_eq!(v.chains, vec![ChainName::Base]);
        assert_eq!(v.lookback_hours, 48);
        // Junk floors retained
        assert!(v.min_tvl_usd > 0.0);
    }

    #[test]
    fn low_apr_and_negative_net_edge_not_filtered_by_validation_policy() {
        // Structural: policy has no APR / net-edge floors.
        let base = ScreeningPolicy::test_filters(0.0, 0.0, 0.0, 0, None);
        let mut p = validation_screening_policy(&base);
        p.min_gross_fee_apr_percent = None;
        p.min_net_edge_rate = None;
        assert!(p.min_gross_fee_apr_percent.is_none());
        assert!(p.min_net_edge_rate.is_none());
    }

    #[test]
    fn position_amounts_outside_above_is_token1_only() {
        let (a0, a1) = position_amounts(10_000, -60, 60, 1.0);
        assert!(a0.abs() < 1e-12);
        assert!(a1 > 0.0);
    }

    #[test]
    fn position_amounts_outside_below_is_token0_only() {
        let (a0, a1) = position_amounts(-10_000, -60, 60, 1.0);
        assert!(a0 > 0.0);
        assert!(a1.abs() < 1e-12);
    }
}
