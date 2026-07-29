//! Pure flow-composition metrics from a pool's swap stream (U2).
//!
//! Implements Stages 1–3 of the plan markout formula, flow imbalance, address
//! diversity, and UTC hour-of-day markout buckets. No I/O — tests own fixtures.

use std::collections::HashMap;

use alloy::primitives::Address;

use crate::{
    api::the_graph::uniswap_v3::PoolSwapRecord,
    screening::types::{FlowCompositionMetrics, HorizonMarkout},
};

/// 5-minute markout horizon (seconds).
pub const MARKOUT_HORIZON_5M_SECS: i64 = 5 * 60;
/// 30-minute markout horizon (seconds) — feeds net edge in U3.
pub const MARKOUT_HORIZON_30M_SECS: i64 = 30 * 60;
/// 60-minute markout horizon (seconds).
pub const MARKOUT_HORIZON_60M_SECS: i64 = 60 * 60;

/// Uniswap V3 tick base: price multiplies by this per tick.
const TICK_BASE: f64 = 1.0001;

/// Compute flow-composition metrics for one pool's swaps inside a time window.
///
/// Sorts a copy of `swaps` by `(timestamp_unix, log_index)` (KTD2). Does not
/// mutate the caller's slice.
///
/// **R8 / unavailability:**
/// - Empty input → every field `None` (including origin counts).
/// - Non-empty stream with **zero (or non-positive) total USD** → markout,
///   imbalance, top-origin share, and hour buckets are all `None` (never silent
///   zeros). Origin **counts** and swaps-per-origin remain available when there
///   are rows — they are counts, not size-weighted rates.
///
/// A swap is scored at horizon `h` only when:
/// 1. `s.timestamp + h <= window_end_unix` (horizon fits inside the window), and
/// 2. a **strictly later** swap exists with `timestamp <= s.timestamp + h`
///    (so `t_h` is never the swap's own tick).
///
/// `window_start_unix` is reserved for callers that pre-filter the stream to the
/// lookback window; scoring only gates on `window_end_unix` for horizon fit.
pub fn compute_flow_composition(
    swaps: &[PoolSwapRecord],
    window_start_unix: i64,
    window_end_unix: i64,
) -> FlowCompositionMetrics {
    let empty_hours = [None; 24];
    if swaps.is_empty() {
        return FlowCompositionMetrics {
            markout_5m: None,
            markout_30m: None,
            markout_60m: None,
            flow_imbalance: None,
            distinct_origin_count: None,
            swaps_per_origin: None,
            top_origin_volume_share: None,
            markout_pnl_usd_by_hour_utc: empty_hours,
        };
    }

    let mut ordered: Vec<&PoolSwapRecord> = swaps.iter().collect();
    ordered.sort_by(|a, b| {
        a.timestamp_unix
            .cmp(&b.timestamp_unix)
            .then_with(|| a.log_index.cmp(&b.log_index))
    });

    let total_usd: f64 = ordered.iter().map(|s| s.amount_usd).sum();
    let diversity = address_diversity(&ordered, total_usd);
    let flow_imbalance = flow_imbalance(&ordered, total_usd);

    // Zero total size: markout paths yield None (every row fails v > 0); hours None.
    let markout_5m = horizon_markout(&ordered, MARKOUT_HORIZON_5M_SECS, window_end_unix);
    let markout_30m = horizon_markout(&ordered, MARKOUT_HORIZON_30M_SECS, window_end_unix);
    let markout_60m = horizon_markout(&ordered, MARKOUT_HORIZON_60M_SECS, window_end_unix);
    let hours = markout_pnl_by_hour_utc(&ordered, MARKOUT_HORIZON_30M_SECS, window_end_unix);

    let _ = window_start_unix;

    FlowCompositionMetrics {
        markout_5m,
        markout_30m,
        markout_60m,
        flow_imbalance,
        distinct_origin_count: diversity.0,
        swaps_per_origin: diversity.1,
        top_origin_volume_share: diversity.2,
        markout_pnl_usd_by_hour_utc: hours,
    }
}

/// Stage 1: markout in ticks for one swap given horizon post-swap tick.
#[inline]
pub fn markout_ticks(taker_direction: i8, tick_s: i32, tick_h: i32) -> f64 {
    let d = f64::from(taker_direction);
    let delta = f64::from(tick_h - tick_s);
    -d * delta
}

/// Stage 2: tick delta → fractional price move (per swap, before weighting).
#[inline]
pub fn markout_frac_from_ticks(markout_ticks: f64) -> f64 {
    TICK_BASE.powf(markout_ticks) - 1.0
}

/// One scored swap contribution under a fixed horizon (shared by totals + hours).
struct ScoredContribution {
    amount_usd: f64,
    ticks: f64,
    frac: f64,
    hour_utc: usize,
}

/// Reverse two-pointer scorer: for each swap, find the last strictly later print
/// at or before `timestamp + horizon`, apply finite/size guards once, then yield.
///
/// Single source of truth so horizon totals and hour buckets cannot diverge.
fn for_each_scored_swap(
    ordered: &[&PoolSwapRecord],
    horizon_secs: i64,
    window_end_unix: i64,
    mut on_scored: impl FnMut(ScoredContribution),
) {
    let n = ordered.len();
    if n == 0 {
        return;
    }
    let mut j = n.saturating_sub(1);
    for i in (0..n).rev() {
        let s = ordered[i];
        let horizon_deadline = match s.timestamp_unix.checked_add(horizon_secs) {
            Some(t) => t,
            None => continue,
        };
        // Horizon must fit inside the window (plan U2 approach step 3).
        if horizon_deadline > window_end_unix {
            continue;
        }
        while j > i && ordered[j].timestamp_unix > horizon_deadline {
            j -= 1;
        }
        if j <= i {
            continue;
        }
        let ticks = markout_ticks(s.taker_direction, s.tick, ordered[j].tick);
        let frac = markout_frac_from_ticks(ticks);
        let v = s.amount_usd;
        // Shared guards: non-positive / non-finite size or non-finite math skips.
        if !v.is_finite() || v <= 0.0 || !frac.is_finite() || !ticks.is_finite() {
            continue;
        }
        on_scored(ScoredContribution {
            amount_usd: v,
            ticks,
            frac,
            hour_utc: utc_hour(s.timestamp_unix),
        });
    }
}

fn horizon_markout(
    ordered: &[&PoolSwapRecord],
    horizon_secs: i64,
    window_end_unix: i64,
) -> Option<HorizonMarkout> {
    let mut sum_pnl = 0.0_f64;
    let mut sum_ticks_weighted = 0.0_f64;
    let mut sum_size = 0.0_f64;
    let mut scored = 0_u64;

    for_each_scored_swap(ordered, horizon_secs, window_end_unix, |c| {
        sum_pnl += c.amount_usd * c.frac;
        sum_ticks_weighted += c.amount_usd * c.ticks;
        sum_size += c.amount_usd;
        scored += 1;
    });

    if scored == 0 || sum_size <= 0.0 {
        return None;
    }
    if !sum_pnl.is_finite() || !sum_ticks_weighted.is_finite() {
        return None;
    }

    Some(HorizonMarkout {
        pnl_usd: sum_pnl,
        ticks_avg: sum_ticks_weighted / sum_size,
        scored_swaps: scored,
    })
}

/// Horizon markout `pnl_usd` contributions aggregated by UTC hour of the swap.
fn markout_pnl_by_hour_utc(
    ordered: &[&PoolSwapRecord],
    horizon_secs: i64,
    window_end_unix: i64,
) -> [Option<f64>; 24] {
    let mut hour_pnl = [0.0_f64; 24];
    let mut hour_has = [false; 24];

    for_each_scored_swap(ordered, horizon_secs, window_end_unix, |c| {
        hour_pnl[c.hour_utc] += c.amount_usd * c.frac;
        hour_has[c.hour_utc] = true;
    });

    let mut out = [None; 24];
    for h in 0..24 {
        if hour_has[h] && hour_pnl[h].is_finite() {
            out[h] = Some(hour_pnl[h]);
        }
    }
    out
}

fn utc_hour(timestamp_unix: i64) -> usize {
    let secs = timestamp_unix.rem_euclid(86_400);
    (secs / 3_600) as usize
}

fn flow_imbalance(ordered: &[&PoolSwapRecord], total_usd: f64) -> Option<f64> {
    if total_usd <= 0.0 || !total_usd.is_finite() {
        return None;
    }
    let mut up = 0.0_f64;
    let mut down = 0.0_f64;
    for s in ordered {
        if s.taker_direction > 0 {
            up += s.amount_usd;
        } else {
            down += s.amount_usd;
        }
    }
    let denom = up + down;
    if denom <= 0.0 || !denom.is_finite() {
        return None;
    }
    let imb = (up - down).abs() / denom;
    if imb.is_finite() { Some(imb) } else { None }
}

fn address_diversity(
    ordered: &[&PoolSwapRecord],
    total_usd: f64,
) -> (Option<u64>, Option<f64>, Option<f64>) {
    if ordered.is_empty() {
        return (None, None, None);
    }
    let mut by_origin: HashMap<Address, (u64, f64)> = HashMap::new();
    for s in ordered {
        let entry = by_origin.entry(s.origin).or_insert((0, 0.0));
        entry.0 += 1;
        entry.1 += s.amount_usd;
    }
    let distinct = by_origin.len() as u64;
    if distinct == 0 {
        return (None, None, None);
    }
    let swaps_per = (ordered.len() as f64) / (distinct as f64);
    let top_share = if total_usd > 0.0 && total_usd.is_finite() {
        let max_vol = by_origin.values().map(|(_, v)| *v).fold(0.0_f64, f64::max);
        let share = max_vol / total_usd;
        if share.is_finite() { Some(share) } else { None }
    } else {
        None
    };
    let swaps_per = if swaps_per.is_finite() {
        Some(swaps_per)
    } else {
        None
    };
    (Some(distinct), swaps_per, top_share)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy::primitives::address;

    fn swap(
        ts: i64,
        log_index: u64,
        tick: i32,
        amount_usd: f64,
        taker_direction: i8,
        origin: Address,
    ) -> PoolSwapRecord {
        PoolSwapRecord {
            entity_id: format!("{ts}-{log_index}"),
            pool: address!("0x0000000000000000000000000000000000000aaa"),
            timestamp_unix: ts,
            tick,
            amount_usd,
            amount0: if taker_direction < 0 { 1.0 } else { -1.0 },
            amount1: 0.0,
            origin,
            log_index,
            taker_direction,
        }
    }

    /// Window large enough that 5/30/60m horizons fit for early swaps.
    const W_END: i64 = 10_000;

    #[test]
    fn empty_stream_all_unavailable() {
        let m = compute_flow_composition(&[], 0, W_END);
        assert!(m.markout_5m.is_none());
        assert!(m.markout_30m.is_none());
        assert!(m.markout_60m.is_none());
        assert!(m.flow_imbalance.is_none());
        assert!(m.distinct_origin_count.is_none());
        assert!(m.swaps_per_origin.is_none());
        assert!(m.top_origin_volume_share.is_none());
        assert!(m.markout_pnl_usd_by_hour_utc.iter().all(|h| h.is_none()));
    }

    #[test]
    fn zero_total_usd_rates_unavailable_r8() {
        // Non-empty stream, all size weights zero (pure-function path; live U1
        // parse rejects non-positive amountUSD). Rates must be None (R8), not 0.0.
        let a = address!("0x0000000000000000000000000000000000000b01");
        let b = address!("0x0000000000000000000000000000000000000b02");
        let swaps = vec![
            swap(0, 0, 0, 0.0, -1, a),
            swap(100, 1, 10, 0.0, 1, b),
            swap(200, 2, 5, 0.0, -1, a),
        ];
        let m = compute_flow_composition(&swaps, 0, W_END);
        assert!(m.markout_5m.is_none());
        assert!(m.markout_30m.is_none());
        assert!(m.markout_60m.is_none());
        assert!(m.flow_imbalance.is_none());
        assert!(m.top_origin_volume_share.is_none());
        assert!(m.markout_pnl_usd_by_hour_utc.iter().all(|h| h.is_none()));
        // Origin counts are not size rates — still observable with zero USD.
        assert_eq!(m.distinct_origin_count, Some(2));
        assert!((m.swaps_per_origin.unwrap() - 1.5).abs() < 1e-12);
    }

    #[test]
    fn hour_bucket_pnl_matches_30m_total_when_all_same_hour() {
        // Shared scorer: sum of hour buckets must equal 30m horizon pnl_usd
        // when every scored swap falls in one UTC hour.
        let a = address!("0x0000000000000000000000000000000000000b01");
        let swaps = vec![
            swap(3_600, 0, 0, 100.0, -1, a),
            swap(3_650, 1, 10, 50.0, -1, a),
            swap(3_700, 2, 20, 1.0, 1, a),
        ];
        let m = compute_flow_composition(&swaps, 0, W_END);
        let total = m.markout_30m.expect("30m").pnl_usd;
        let hour_sum: f64 = m
            .markout_pnl_usd_by_hour_utc
            .iter()
            .filter_map(|x| *x)
            .sum();
        assert!(
            (total - hour_sum).abs() < 1e-9,
            "30m pnl {total} vs hour sum {hour_sum}"
        );
        assert_eq!(m.markout_pnl_usd_by_hour_utc.iter().filter(|h| h.is_some()).count(), 1);
    }

    #[test]
    fn ae4_short_stream_60m_unavailable_5m_resolves() {
        // Swap at t=0, later print at t=400 (within 5m=300? no — need <= 300)
        // 5m = 300s: need later swap by t=300. Use later at 200.
        // 60m = 3600: later at 200 is within 3600, so 60m would also score...
        // For 60m unavailable: no later swap within 60m, OR horizon past window.
        // Use window_end = 350 so 5m from t=0 fits (deadline 300 <= 350),
        // 60m deadline 3600 > 350 → excluded.
        let a = address!("0x0000000000000000000000000000000000000b01");
        let swaps = vec![
            swap(0, 0, 0, 100.0, -1, a),
            swap(200, 1, 10, 100.0, -1, a),
        ];
        let m = compute_flow_composition(&swaps, 0, 350);
        assert!(m.markout_5m.is_some(), "5m should score");
        assert!(m.markout_60m.is_none(), "60m horizon past window end");
    }

    #[test]
    fn full_mean_reversion_positive_markout_for_lp() {
        // Taker pushed tick down (d=-1) from 100 → post-swap tick 90; later reverts to 100.
        // markout_ticks = -(-1)*(100-90) = 10 > 0 ⇒ LP gained.
        let a = address!("0x0000000000000000000000000000000000000b01");
        let swaps = vec![
            swap(0, 0, 90, 1_000.0, -1, a),
            swap(100, 1, 100, 1.0, 1, a),
        ];
        let m = compute_flow_composition(&swaps, 0, W_END);
        let h = m.markout_5m.expect("scored");
        assert!(h.pnl_usd > 0.0, "mean reversion should be LP-positive");
        assert!((h.ticks_avg - 10.0).abs() < 1e-9);
        let expected_frac = markout_frac_from_ticks(10.0);
        assert!((h.pnl_usd - 1_000.0 * expected_frac).abs() < 1e-6);
    }

    #[test]
    fn sustained_drift_negative_markout() {
        // Taker pushed down (d=-1), price keeps falling: t_s=0, t_h=-50.
        // markout_ticks = -(-1)*(-50-0) = -50 < 0.
        let a = address!("0x0000000000000000000000000000000000000b01");
        let swaps = vec![
            swap(0, 0, 0, 500.0, -1, a),
            swap(100, 1, -50, 1.0, -1, a),
        ];
        let m = compute_flow_composition(&swaps, 0, W_END);
        let h = m.markout_5m.expect("scored");
        assert!(h.pnl_usd < 0.0);
        assert!((h.ticks_avg - (-50.0)).abs() < 1e-9);
    }

    #[test]
    fn markout_is_size_weighted() {
        let a = address!("0x0000000000000000000000000000000000000b01");
        // t_h is the *last* swap at or before the horizon (not only the next swap).
        // s0 (size 1000): d=-1, t_s=0, t_h=-90 → ticks=-90
        // s1 (size 1):    d=-1, t_s=-100, t_h=-90 → ticks=10
        let swaps = vec![
            swap(0, 0, 0, 1000.0, -1, a),
            swap(50, 1, -100, 1.0, -1, a),
            swap(100, 2, -90, 1.0, -1, a),
        ];
        let m = compute_flow_composition(&swaps, 0, W_END);
        let h = m.markout_5m.expect("scored");
        let expected =
            1000.0 * markout_frac_from_ticks(-90.0) + 1.0 * markout_frac_from_ticks(10.0);
        assert!(
            (h.pnl_usd - expected).abs() < 1e-4,
            "pnl {} vs expected {}",
            h.pnl_usd,
            expected
        );
        assert!(h.pnl_usd < 0.0, "large adverse should dominate");
    }

    #[test]
    fn tick_to_fraction_per_swap_not_on_average() {
        let a = address!("0x0000000000000000000000000000000000000b01");
        // Isolate two scored swaps with different tick moves by staggering
        // horizons so each has a distinct last-within-horizon print:
        // s0 at t=0 scores against s1 only (s2 is after s0's 5m if we use tight window...
        // Use successive pairs with 5m horizon and spacing < 300s, but force
        // different t_h by only two swaps per isolated pair windows via
        // per-swap last print: three swaps where s0's last-in-horizon is s1
        // (exclude s2 by window_end between s1 and s2 for... no that drops s1.
        //
        // Instead: s0→s1 path 0→10 and s2→s3 path 0→100 with separate times
        // far enough that horizons don't cross.
        // Large tick asymmetry so Jensen gap is obvious (1 vs 500 ticks).
        let swaps = vec![
            swap(0, 0, 0, 100.0, -1, a),
            swap(10, 1, 1, 1.0, 1, a),
            swap(1_000, 2, 0, 100.0, -1, a),
            swap(1_010, 3, 500, 1.0, 1, a),
        ];
        let m = compute_flow_composition(&swaps, 0, W_END);
        let h = m.markout_5m.expect("scored");
        // s0 last-in-5m = s1: ticks=1; s2 last-in-5m = s3: ticks=500
        let per_swap =
            100.0 * markout_frac_from_ticks(1.0) + 100.0 * markout_frac_from_ticks(500.0);
        let avg_ticks = (100.0 * 1.0 + 100.0 * 500.0) / 200.0;
        let wrong = 200.0 * markout_frac_from_ticks(avg_ticks);
        assert!(
            (h.pnl_usd - per_swap).abs() < 1e-6,
            "pnl {} vs per_swap {}",
            h.pnl_usd,
            per_swap
        );
        // 1.0001^x is nearly linear at modest ticks; still must not match the
        // averaged-tick conversion (Jensen gap is small but nonzero).
        assert!(
            (h.pnl_usd - wrong).abs() > 1e-3,
            "must not convert averaged ticks (pnl={}, wrong={})",
            h.pnl_usd,
            wrong
        );
    }

    #[test]
    fn both_taker_directions_signed_correctly() {
        let a = address!("0x0000000000000000000000000000000000000b01");
        // Same tick path 0 → 10; down-taker (d=-1) gets +10 ticks markout;
        // up-taker (d=+1) gets -10.
        let down = vec![swap(0, 0, 0, 50.0, -1, a), swap(60, 1, 10, 1.0, 1, a)];
        let up = vec![swap(0, 0, 0, 50.0, 1, a), swap(60, 1, 10, 1.0, -1, a)];
        let m_down = compute_flow_composition(&down, 0, W_END)
            .markout_5m
            .unwrap();
        let m_up = compute_flow_composition(&up, 0, W_END).markout_5m.unwrap();
        assert!((m_down.ticks_avg - 10.0).abs() < 1e-9);
        assert!((m_up.ticks_avg - (-10.0)).abs() < 1e-9);
        assert!(m_down.pnl_usd > 0.0);
        assert!(m_up.pnl_usd < 0.0);
    }

    #[test]
    fn flow_imbalance_balanced_and_one_way() {
        let a = address!("0x0000000000000000000000000000000000000b01");
        let b = address!("0x0000000000000000000000000000000000000b02");
        let balanced = vec![
            swap(0, 0, 0, 100.0, 1, a),
            swap(1, 1, 0, 100.0, -1, b),
        ];
        let one_way = vec![
            swap(0, 0, 0, 100.0, 1, a),
            swap(1, 1, 0, 50.0, 1, b),
        ];
        let imb_b = compute_flow_composition(&balanced, 0, W_END)
            .flow_imbalance
            .unwrap();
        let imb_o = compute_flow_composition(&one_way, 0, W_END)
            .flow_imbalance
            .unwrap();
        assert!((imb_b - 0.0).abs() < 1e-12);
        assert!((imb_o - 1.0).abs() < 1e-12);
    }

    #[test]
    fn address_diversity_when_one_dominates() {
        let big = address!("0x0000000000000000000000000000000000000b01");
        let small = address!("0x0000000000000000000000000000000000000b02");
        let swaps = vec![
            swap(0, 0, 0, 90.0, 1, big),
            swap(1, 1, 0, 5.0, -1, big),
            swap(2, 2, 0, 5.0, 1, small),
        ];
        let m = compute_flow_composition(&swaps, 0, W_END);
        assert_eq!(m.distinct_origin_count, Some(2));
        assert!((m.swaps_per_origin.unwrap() - 1.5).abs() < 1e-12);
        assert!((m.top_origin_volume_share.unwrap() - 0.95).abs() < 1e-12);
    }

    #[test]
    fn hour_of_day_buckets_none_when_empty() {
        let a = address!("0x0000000000000000000000000000000000000b01");
        // 3600 = 01:00 UTC; later at 3700
        let swaps = vec![
            swap(3_600, 0, 0, 100.0, -1, a),
            swap(3_700, 1, 5, 1.0, 1, a),
        ];
        let m = compute_flow_composition(&swaps, 0, W_END);
        assert!(m.markout_pnl_usd_by_hour_utc[1].is_some());
        assert!(m.markout_pnl_usd_by_hour_utc[0].is_none());
        assert!(m.markout_pnl_usd_by_hour_utc[2].is_none());
    }

    #[test]
    fn no_later_swap_unscored_not_zero() {
        // Single swap: no strictly later print → all markouts None (not zero).
        let a = address!("0x0000000000000000000000000000000000000b01");
        let swaps = vec![swap(0, 0, 0, 100.0, -1, a)];
        let m = compute_flow_composition(&swaps, 0, W_END);
        assert!(m.markout_5m.is_none());
        assert!(m.markout_30m.is_none());
        assert!(m.markout_60m.is_none());
    }

    #[test]
    fn hand_computed_tick_fraction_fixture() {
        // 1 tick LP-positive: markout_frac = 1.0001^1 - 1
        let expected = 1.0001_f64.powi(1) - 1.0;
        assert!((markout_frac_from_ticks(1.0) - expected).abs() < 1e-15);
        let a = address!("0x0000000000000000000000000000000000000b01");
        let swaps = vec![
            swap(0, 0, 0, 250.0, -1, a),
            swap(10, 1, 1, 1.0, 1, a),
        ];
        let h = compute_flow_composition(&swaps, 0, W_END)
            .markout_5m
            .unwrap();
        assert!((h.pnl_usd - 250.0 * expected).abs() < 1e-9);
        assert_eq!(h.scored_swaps, 1);
    }
}
