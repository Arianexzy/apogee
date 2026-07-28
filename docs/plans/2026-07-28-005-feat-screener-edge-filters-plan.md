---
title: Screener Edge Metrics and Filters - Plan
type: feat
date: 2026-07-28
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
product_contract_source: ce-plan-bootstrap
execution: code
---

# Screener Edge Metrics and Filters - Plan

## Goal Capsule

- **Objective:** Extend the Uniswap V3 screener so operators can see and filter on fee-edge metrics (not only junk floors), targeting “too big / too boring to pay a small fee harvester” pools without token symbol lists.
- **Authority:** This plan; existing Select stage (`src/screening/`, policy TOML, `apogee screener`).
- **Stop:** No stablecoin denylists, no web research, no ranking formula overhaul beyond existing APR sort (unless filter forces re-check).
- **Tail:** Offline unit tests; commit only if asked.

---

## Product Contract

### Summary

Add a **fees/TVL** metric (window fees over latest TVL) as a first-class column and JSON field. Extend policy filters with **max TVL**, **min gross fee APR**, and **min fees/TVL**. Default policy gets sensible starters so low-APR majors and mega-TVL oceans drop out without CLI flags.

### Problem Frame

Current filters remove **trash** (tiny TVL, dead volume, young rugs). They do **not** remove **no-edge** pools: stable-stable and deep majors often clear min TVL/volume but yield tiny fee APR—or TVL so large a small wallet’s share of fees is dust. Operator wants fast-cash edge, not “safe” mega pools.

### Key Decisions

- KTD1. **fees/TVL metric** (session-settled: user-approved — chosen over fee-tier%/TVL). Define `fees_tvl_ratio = fees_usd / tvl_usd` for the lookback window (same fees sum and latest TVL as APR). Display as a table column (and JSON). Gross APR remains annualized; fees/TVL is the non-annualized edge intensity.
- KTD2. **Metrics-only “won’t make money” filters** (session-settled: user-directed — chosen over stable denylists). No symbol lists in v1. Use `max_tvl_usd`, `min_gross_fee_apr_percent`, and optional `min_fees_tvl_ratio`.
- KTD3. **Policy file owns new knobs** — same as existing filters; no new CLI threshold flags.
- KTD4. **Redundancy is OK:** min APR and min fees/TVL both gate fee/TVL family; APR is annualized and lookback-aware. Document that if lookback ≠ 24h, retune both. Default can set min APR only and leave min fees/TVL unset if preferred—plan includes both fields; shipped default.toml sets min APR and max TVL; min fees/TVL optional comment.

### Requirements

- R1. Each pool snapshot includes `fees_tvl_ratio: Option<f64>` (`None` when TVL ≤ 0 or non-finite), computed consistently with existing fee/TVL APR inputs.
- R2. Table and JSON expose fees/TVL (column name e.g. `FEES/TVL` / `fees_tvl_ratio`).
- R3. Policy supports optional/required-as-config: `max_tvl_usd`, `min_gross_fee_apr_percent`, `min_fees_tvl_ratio` (last may be omitted = no gate).
- R4. Filter drops pools with TVL **above** max when max is set; drops when APR missing or below min when min APR set; drops when fees/TVL missing or below min when that min set.
- R5. Existing min TVL / volume / age / txs / volume_tvl behavior unchanged unless a new key is set.
- R6. `configs/screening/default.toml` documents new keys and ships starter values aimed at “small fee harvester” (planning proposes defaults; operator tunes).
- R7. Unit tests cover metric computation and each new gate; table/JSON tests updated.

### Acceptance Examples

- AE1. Covers R1–R2. Snapshot with fees 100, TVL 10_000 → `fees_tvl_ratio` ≈ 0.01; appears in JSON and table.
- AE2. Covers R3–R4. Policy `min_gross_fee_apr_percent = 50`, pool APR 5% → excluded even if TVL/volume pass.
- AE3. Covers R4. Policy `max_tvl_usd = 5_000_000`, pool TVL 50M → excluded.
- AE4. Covers R5. Policy without new keys behaves as before for old filters.

### Scope Boundaries

**In:** metric + policy filters + table/JSON + default.toml + tests/docs.

**Out:** Token symbol denylists; fee-tier allowlists; changing default sort key (stay gross APR unless operator asks later); true LP return / IL; Learn ledger.

**Deferred:** Stable-stable exclusion lists; max capital share estimates; ranking by fees/TVL instead of APR.

### Thinking notes (product, not extra Rs)

| Failure mode | How metrics help | Limitation |
|--------------|------------------|------------|
| USDC/USDT low fee edge | min APR / min fees-TVL | Rare high-fee windows can pass; denylist later if needed |
| USDC/ETH mega pool | max TVL + min APR | Some mid-size majors with real edge remain—desired |
| Trash low TVL | existing min TVL | Unchanged |
| High APR rug | min age/TVL already | Not solved fully |

Gross APR disclaimer stays: ranking metric ≠ expected LP return.

---

## Planning Contract

### Key Technical Decisions

- KTD5. **Compute in `metrics.rs`** next to `volume_tvl_ratio` / `gross_fee_apr_percent`; same finite checks.
- KTD6. **Filter order:** keep early non-positive TVL drop; then min/max TVL; volume/txs/age; then APR and fees/TVL gates (pools without APR fail min APR when configured).
- KTD7. **Default.toml starters (tunable):** e.g. keep min TVL; add `max_tvl_usd` on order of 5e6–2e7; `min_gross_fee_apr_percent` on order of 20–100 (operator tunes for “fast cash”); leave `min_fees_tvl_ratio` commented with formula note. Exact numbers are documentation defaults, not sacred.
- KTD8. **Validation:** max_tvl ≥ 0; if both min and max TVL set, require min ≤ max; min APR and min fees_tvl ≥ 0 finite.

### Implementation Units

### U1. fees_tvl_ratio on snapshots

- **Goal:** Metric computed and serialized.
- **Requirements:** R1; AE1
- **Files:** `src/screening/types.rs`, `src/screening/metrics.rs` (+ tests)
- **Approach:** Compute `fees_usd / tvl_usd` when TVL > 0; attach to `PoolWindowMetrics`.
- **Test scenarios:** happy path ratio; TVL ≤ 0 → None; non-finite errors as today.
- **Verification:** unit tests.

### U2. Policy + filter gates

- **Goal:** max TVL, min APR, min fees/TVL in policy and filter.
- **Requirements:** R3–R6; AE2–AE4
- **Files:** `src/screening/policy.rs`, `src/screening/filter.rs`, `configs/screening/default.toml`
- **Approach:** Optional fields with validation; filter applies when `Some` / always for max if configured as Option or with sentinel—prefer `Option` for max (None = no max) and min APR (None = no min); same for min fees_tvl.
- **Test scenarios:** each gate alone; min > max TVL rejected at load; AE4 no new keys.
- **Verification:** unit tests.

### U3. CLI table/JSON + README

- **Goal:** Operator-visible column and docs.
- **Requirements:** R2, R6
- **Files:** `src/cli/commands/screener.rs`, `README.md`
- **Approach:** Add column after VOL/TVL or near FEES; update header string and tests.
- **Test scenarios:** table row contains fees/tvl format; JSON path present.
- **Verification:** cargo test.

---

## Verification Contract

| Gate | Check |
|------|--------|
| Unit | `cargo test` |
| Lint | `fmt --check`, `clippy -D warnings` |
| Manual optional | `apogee screener --limit 20` and confirm mega low-APR pools drop after default.toml tune |

---

## Definition of Done

- [ ] fees_tvl_ratio on snapshots + table/JSON
- [ ] max_tvl, min_apr, min_fees_tvl policy filters with tests
- [ ] default.toml documented; existing filters still work without new keys
- [ ] Quality gates green

---

## Risks

| Risk | Mitigation |
|------|------------|
| Min APR too high empties results | Document as starting point; easy TOML tune |
| fees/TVL vs APR confusion | Docs: APR = annualized fees/TVL family |
| Want stables out later | Deferred denylist; metrics-only v1 per user choice |
