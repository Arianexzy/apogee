---
title: Multi-Chain Screener and Policy Config - Plan
type: feat
date: 2026-07-28
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
product_contract_source: ce-plan-bootstrap
execution: code
deepened: 2026-07-28
---

# Multi-Chain Screener and Policy Config - Plan

## Goal Capsule

- **Objective:** Expand Uniswap V3 pool research screening from Base-only to Ethereum L1 and Arbitrum (BNB when a verified Subgraph exists); load junk-filter criteria from a versionable TOML policy file (not CLI flags); support screening multiple chains in one command with merged ranking.
- **Authority:** This plan; repo `AGENTS.md` / coding conventions; existing Base screener patterns under `src/api/the_graph/` and `src/screening/`.
- **Out of scope stop:** Token allow/deny lists, stable-only pairing, true LP return / IL modeling, position management, Polygon, non-Uniswap-V3 DEXes.
- **Execution profile:** Standard feature work; unit tests offline; optional live smoke only with real Graph key and RPCs.
- **Tail ownership:** Implementer runs verification gates; do not commit unless the user asks.

---

## Product Contract

### Summary

Ship multi-chain Uniswap V3 research screening for Base, Ethereum, BNB, and Arbitrum, driven by a shared TOML screening policy that hard-filters junk before ranking. CLI remains for run knobs (chains, lookback, limit, JSON, policy path), not for min-TVL-style thresholds.

### Problem Frame

Live Base runs return top-N lists dominated by low-TVL / high fee-tier noise because ranking is raw gross fee APR with no quality gates. Criteria like min TVL belong in a durable config, not long CLI flag lists. Expanding to other chains already wired in the app (Ethereum, BNB, Arbitrum) requires Subgraph descriptors and multi-chain report/orchestration shapes the Base-only pipeline does not have yet.

### Requirements

**Multi-chain sources**

- R1. Uniswap V3 Subgraph descriptors exist for Base, Ethereum, and Arbitrum, each with a default Subgraph id, max index lag in chain blocks, and optional env override of the Subgraph id. BNB is a first-class expansion target: register a descriptor only when a healthy public V3 Subgraph is verified at implementation; otherwise leave fail-closed (R2) and document as incomplete delivery, not full success.
- R2. Chains without a descriptor fail with a clear screener-source-not-configured error (Polygon remains unsupported; BNB until verified).
- R3. Descriptor lag thresholds are per-chain (block times differ); freshness checks stay hard-fail with no stale fallback.

**Screening policy**

- R4. Screening criteria load from a TOML policy file (versionable in-repo example + path override via CLI).
- R5. CLI does not expose min-TVL / min-volume / min-age style flags; those live only in the policy.
- R6. Policy hard-filters apply after aggregation and before the display limit so junk never fills top-N. Pipeline order is always: aggregate → filter → (merge if multi) → sort by gross fee APR → limit.
- R7. Policy supports at least: minimum TVL USD, minimum window volume USD, minimum pair age (from pool `createdAtTimestamp` vs indexed tip), minimum window transaction count, and optional minimum volume/TVL ratio. Non-positive TVL and non-finite ranking metrics are always dropped in code (not optional policy toggles).
- R8. Missing or invalid policy file fails the command with a clear error; optional fields use documented defaults when omitted. Policy path is explicit or defaults to the repo example path with an error that explains CWD/install if the file is missing.

**Multi-chain run**

- R9. One `research pools` invocation can target multiple supported screener chains.
- R10. Results merge across chains into one ranked list (same gross fee APR sort rules, including chain in `PoolKey` tie-break). Per-chain discovery returns **all** policy-passing pools (no per-chain limit); only the orchestrator applies the global limit after merge+sort.
- R11. Each chain's Subgraph provenance is retained in the report. `SourceMetadata` includes `chain` so multi-source rows map cleanly (not a single global source only).

**CLI / UX**

- R12. CLI keeps lookback hours, limit, and JSON output; adds policy path and multi-chain selection (`--chain` repeated). Require at least one chain; reject duplicates; default when omitted remains `base` for compatibility.
- R13. README documents policy shape, policy path / repo-root vs installed-binary behavior, multi-chain usage, lookback vs window-threshold coupling, and per-chain env/RPC requirements.

### Key Flows

- F1. Single-chain policy screen
  - **Trigger:** Operator runs research pools for one chain with a policy path.
  - **Steps:** Load policy → resolve descriptor → RPC head + freshness → hourly fetch → aggregate → filter → sort → limit → table/JSON.
  - **Outcome:** Top-N contains only pools that pass the policy gates.
- F2. Multi-chain merged screen
  - **Trigger:** Operator selects two or more screener-supported chains.
  - **Steps:** Load policy once → per-chain discovery (freshness + fetch + aggregate + filter) → merge snapshots → global sort → limit → emit report with per-chain sources.
  - **Outcome:** Cross-chain top-N ranked by gross fee APR under the same policy.

### Acceptance Examples

- AE1. Covers R6, R7. Given pools with TVL below `min_tvl_usd`, when discovery completes, then those pools are absent from the report even if their APR ranks highest.
- AE2. Covers R9, R10. Given Base and Ethereum both return qualifying pools, when multi-chain research runs, then the table includes rows for both chains ordered by gross fee APR.
- AE3. Covers R4, R5, R8. Given a malformed TOML policy, when the command starts, then it exits with an error before Graph/RPC traffic for discovery.
- AE4. Covers R11. Given two selected chains that complete discovery, when JSON is emitted, then `sources` has length 2, each entry includes its `chain`, and table `INDEXED_BLOCK` resolves per pool chain.

### Success Criteria

- Research works for Base, Ethereum, and Arbitrum with verified descriptors. BNB works when verified; if not, fail-closed is documented as incomplete delivery (not full multi-chain intent met).
- Default/example policy meaningfully reduces junk vs unfiltered Base top-50 behavior observed in prior live runs.
- Unit tests cover policy parse/validation, filter application, multi-chain merge/limit, and multi-descriptor registry without live network.

### Scope Boundaries

**In scope**

- Descriptor registry expansion; TOML policy load/validate; pure filter stage; multi-chain orchestration and report shape; CLI + README.

**Out of scope / deferred**

- Token symbol/address allowlists or denylists; fee-tier allowlists; stablecoin-only pairing rules.
- Scriptable policy engines (Rhai, Lua, embedded Rust scripts).
- True expected LP return, IL, LVR, range optimization.
- Polygon research support; Uniswap V2/V4; non-Graph data sources.
- Parallelism tuning beyond a simple concurrent per-chain fetch if sequential is simpler first (implementer may concurrentize when safe).

### Dependencies

- Existing The Graph client, Base Uniswap V3 hourly adapter, screening metrics/service, chain modules with HTTP RPC env vars, `THE_GRAPH_API_KEY`.
- New crate dependency: TOML serde support (not present in `Cargo.toml` today).

---

## Planning Contract

### Key Technical Decisions

- KTD1. **TOML policy file** (session-settled: user-directed — chosen over scriptable policy: versionable thresholds without a second language runtime). Parse with a small `ScreeningPolicy` struct via `serde` + `toml` crate; ship `configs/screening/default.toml` as the checked-in example. CLI `--policy` defaults to that relative path; missing file errors must tell the operator to pass an absolute path or run from the repo (binary install does not ship the config).
- KTD2. **Multi-chain one command** (session-settled: user-directed — chosen over single-chain-only: shared policy across chains with merged ranks). CLI accepts repeated `--chain` values; require at least one chain; **reject duplicates** (error, do not silent-dedupe). Default when flag omitted: `base`.
- KTD3. **Hard gates only in v1 filters.** Policy fields are numeric thresholds; no token lists; no fee-tier allowlist in v1. Pair age = indexed tip timestamp − pool `created_at` ≥ `min_pair_age_hours`. Always drop non-positive TVL and non-finite ranking metrics in code.
- KTD4. **Pipeline order.** Per chain: aggregate → filter (all survivors). Multi: merge survivors → sort by existing gross fee APR comparator → global limit. Never apply a per-chain display limit before merge (that can drop a cross-chain winner). Export the sort comparator from metrics (or a `merge_and_rank` helper) so multi-chain reuses single-chain ordering.
- KTD5. **Report shape for multi-chain.** Evolve `PoolDiscoveryReport` to `sources: Vec<SourceMetadata>` + flat `pools`. Add `chain: ChainName` on `SourceMetadata`. Single-chain is a one-element `sources` list. **Breaking JSON** vs current singular `source` — no dual shim. Table rows resolve `INDEXED_BLOCK` via `sources` keyed by `pool.key.chain`.
- KTD6. **Layering.** Heterogeneous `Chain`/`Network` types stay in CLI (or a thin CLI-adjacent helper): match each selected chain, resolve RPC head, run single-chain discovery without limit. Pure merge/sort/limit + multi-`sources` assembly live in `screening`. Fail the whole run if any selected chain fails (name the chain). Partial multi-chain success is deferred.
- KTD7. **Subgraph IDs.** Register published Network ids with per-chain env overrides. Starting points (verify live at implementation):
  - Ethereum mainnet V3: `5zvR82QoaXYFyDEKLZ9t6v9adgnptxYpKpSbxtgVENFV`
  - Arbitrum V3: `FbCGRftH4a3yZugY7TnbYgPJVEv2LvMT6oF1fxPe9aJM`
  - Base: existing `43Hwfi3dJSoGpyas9VwNoDAv55yjgGrPpNSmbQZArzMG`
  - BNB: resolve via Graph Explorer; do not invent an id. Fail-closed + README gap if no healthy public V3 subgraph — counts as incomplete delivery for full multi-chain intent.
- KTD8. **Max index lag + page cap.** Per-chain lag constants (Base 300 remains). During U1/U4 live probe, measure `poolHourDatas` page counts for eth/arb at default lookback; if near `POOL_HOUR_MAX_PAGES` (100 × 1000 rows), raise the cap carefully or document chain/lookback limits — never silently truncate.
- KTD9. **Example default thresholds (tunable, not sacred).** Starters in `default.toml` assume CLI default lookback (24h): e.g. min TVL $50k, min window volume $10k, min age 24h, min txs 25. Volume/tx gates are window totals — retune when changing lookback. Shared absolute thresholds across chains are intentional v1 simplicity (per-chain overrides deferred).

### High-Level Technical Design

```mermaid
flowchart TB
  CLI[research pools CLI] --> Policy[Load TOML ScreeningPolicy]
  CLI --> Chains[Resolve chain list]
  Policy --> Orch[Multi-chain orchestrator]
  Chains --> Orch
  Orch --> C1[Per chain: RPC head + meta + freshness]
  C1 --> C2[Fetch poolHourDatas]
  C2 --> C3[aggregate_pool_hours]
  C3 --> C4[apply_screening_policy]
  C4 --> Merge[Merge snapshots]
  Merge --> Sort[Sort by gross fee APR]
  Sort --> Limit[apply limit]
  Limit --> Out[Table or JSON report]
```

Directional filter semantics (not implementation code):

```text
always drop: tvl_usd <= 0 OR non-finite ranking metrics
then pass if:
  tvl_usd >= min_tvl_usd
  AND volume_usd >= min_volume_usd
  AND pair_age_hours >= min_pair_age_hours
  AND transaction_count >= min_transaction_count
  AND (min_volume_tvl_ratio is None OR volume_tvl_ratio >= min)
```

### Implementation Constraints

- Follow `AGENTS.md`: Rust 2024, snake_case, typed errors/`Result`, no panics on RPC/config paths; tests offline without live credentials.
- Keep Graph auth and secrets out of policy files; policy is non-secret thresholds only.
- Do not extend `archive/`.
- Prefer pure functions for policy apply (easy unit tests) and thin CLI wiring.

### Sequencing

1. Descriptors (unblocks multi-chain I/O).
2. Policy type + TOML load (unblocks filters and CLI).
3. Filter pure function + service integration for single chain.
4. Multi-chain orchestration + report shape.
5. CLI multi-chain + policy path.
6. README + example policy polish.

### Product Contract preservation

Product Contract created in this bootstrap plan (no upstream brainstorm). Scope matches confirmed Phase 0.7 synthesis: TOML policy, multi-chain one command, hard junk gates; token lists deferred.

---

## Implementation Units

### U1. Multi-chain Uniswap V3 Subgraph descriptors

- **Goal:** Register Ethereum and Arbitrum alongside Base with lag + env overrides; BNB only if verified.
- **Requirements:** R1, R2, R3
- **Dependencies:** None
- **Files:**
  - `src/api/the_graph/constants.rs` (modify)
  - `src/api/the_graph/uniswap_v3/descriptor.rs` (modify)
  - `src/api/the_graph/uniswap_v3/descriptor.rs` tests (modify)
- **Approach:**
  1. Add default Subgraph id + max-lag constants per supported chain.
  2. Per-chain env override names; pure resolver takes override for the resolved chain (not Base-only API).
  3. Expand match arms; Polygon / unverified BNB stay on source-not-configured.
  4. Verify eth/arb ids live; probe BNB `_meta` + one hourly page before registering; note page-cap risk for denser chains (KTD8).
- **Patterns to follow:** Existing Base-only descriptor module and constants comments.
- **Test scenarios:**
  - Happy path: Base, Ethereum, Arbitrum resolve default id and lag.
  - Env override replaces default for each supported chain.
  - Blank override falls back to default.
  - Polygon (and BNB if not registered) returns clear source-not-configured error.
- **Verification:** Unit tests green; optional live probe for ids/page counts is operator-side.

### U2. Screening policy TOML load and validation

- **Goal:** Typed `ScreeningPolicy` loaded from disk with validation and documented defaults.
- **Requirements:** R4, R8
- **Dependencies:** None (can parallelize with U1)
- **Files:**
  - `Cargo.toml` (add `toml` dependency)
  - `src/screening/policy.rs` (create)
  - `src/screening/mod.rs` (export)
  - `configs/screening/default.toml` (create example)
  - `src/screening/policy.rs` tests (in-module)
- **Approach:**
  1. Define serde struct with optional fields and a `validated()` / `from_path` API.
  2. Reject negative thresholds, non-finite numbers, empty path, unreadable file, invalid TOML; missing-file errors name the path.
  3. Comment fields in the example file, including 24h lookback assumption for volume/tx floors.
- **Patterns to follow:** `src/config/the_graph.rs` validation style (clear errors, no panics); serde on screening types.
- **Test scenarios:**
  - Happy path: load example TOML from tempfile / fixture content.
  - Omitted optional keys apply defaults.
  - Invalid: negative min_tvl, garbage TOML, missing file.
- **Verification:** `cargo test` policy module passes.

### U3. Apply screening policy to snapshots

- **Goal:** Pure filter stage that drops junk before limit.
- **Requirements:** R6, R7; AE1
- **Dependencies:** U2
- **Files:**
  - `src/screening/policy.rs` or `src/screening/filter.rs` (create/extend)
  - `src/screening/service.rs` (wire filter into single-chain pipeline)
  - `src/screening/metrics.rs` (export sort helper if needed for re-sort)
  - tests beside filter/service
- **Approach:**
  1. `filter_snapshots(policy, snapshots, indexed_at) -> Vec` (order-agnostic).
  2. Single-chain pipeline: aggregate → filter → sort → limit; pass `meta` timestamp for age; always drop non-positive TVL.
  3. Pass `&ScreeningPolicy` separately from `DiscoveryRequest` (keep request Copy-friendly).
- **Patterns to follow:** Pure `metrics.rs` style; service injectability for tests.
- **Test scenarios:**
  - Happy path: pool meeting all gates kept.
  - Edge: TVL exactly at min kept; just below dropped; non-positive TVL always dropped.
  - Edge: pair age exactly at min hours kept.
  - Edge: missing volume_tvl_ratio fails optional min ratio when configured.
  - Integration: high-APR low-TVL excluded so lower-APR high-TVL wins at limit=1.
- **Verification:** Unit tests cover AE1 without network.

### U4. Multi-chain report shape and pure merge/rank

- **Goal:** Multi-source report type + pure merge/sort/limit of filtered per-chain results.
- **Requirements:** R9, R10, R11; AE2, AE4
- **Dependencies:** U1, U3
- **Files:**
  - `src/screening/types.rs` (`sources`, `SourceMetadata.chain`)
  - `src/screening/service.rs` and/or `metrics.rs` (`merge_and_rank` helper; single-chain builds one-element `sources`)
  - tests in service/types/metrics
- **Approach:**
  1. Change report to `sources: Vec<SourceMetadata>` with `chain` on each source; update single-chain builder.
  2. Export sort / `merge_and_rank_snapshots(sources, pools, limit)`.
  3. Per-chain discovery returns unlimited filtered pools; CLI (U5) loops chains and calls merge.
  4. Fail naming is CLI-owned when a chain errors mid-loop.
- **Patterns to follow:** Existing sort tie-breaks including chain; pure functions unit-tested offline.
- **Test scenarios:**
  - Happy path: two chains merge; higher APR from chain B ranks first.
  - Limit applies only after merge.
  - AE4: sources length and chain fields on constructed multi-source report.
  - Empty survivors → empty pools, sources still listed when provided.
- **Verification:** Offline unit tests for merge helper and serialization.

### U5. CLI multi-chain selection and policy path

- **Goal:** User-facing `research pools` supports multi-chain + `--policy`; owns heterogeneous chain I/O loop.
- **Requirements:** R5, R12; AE3
- **Dependencies:** U2, U4
- **Files:**
  - `src/cli/commands/research.rs`
  - `src/cli/app.rs` tests if present
- **Approach:**
  1. Add `--policy` defaulting to `configs/screening/default.toml` with clear missing-file guidance.
  2. `--chain` multi (repeated); default `[base]`; reject duplicates; fail if empty after parse.
  3. Load policy once; for each chain match `SupportedChain`, resolve head, single-chain discover without limit; then `merge_and_rank`.
  4. Update table/JSON for `sources` (per-chain indexed block lookup); update/remove old singular `source` JSON tests.
- **Patterns to follow:** Existing clap Args and per-variant chain match; wallet-free.
- **Test scenarios:**
  - Parse: multiple chains + policy path; single chain; default base.
  - Reject: duplicate chains.
  - AE3: bad policy path fails in handler before discovery I/O.
- **Verification:** `cargo test` CLI parse + JSON shape tests; `--help` shows new flags.

### U6. Documentation and operator defaults

- **Goal:** README and example policy explain multi-chain screening and junk filters.
- **Requirements:** R13
- **Dependencies:** U1–U5 behavior settled
- **Files:**
  - `README.md`
  - `configs/screening/default.toml` (comments)
  - `.env.example` if new Subgraph override envs should be listed
- **Approach:**
  1. Replace Base-first research section with multi-chain + policy docs.
  2. Document gross fee APR caveat, freshness, policy path (repo root vs install), lookback vs window thresholds, JSON `sources` break.
  3. List RPC env vars per chain and Graph key; document BNB status (supported or incomplete).
- **Test expectation:** none — docs only.
- **Verification:** README examples match actual CLI flags; example TOML loads with U2 tests.

---

## Verification Contract

| Gate | Command / check | Applies |
|------|-----------------|---------|
| Unit tests | `cargo test` | All units with tests |
| Format | `cargo fmt --all -- --check` | Before handoff |
| Lint | `cargo clippy --all-targets --all-features -- -D warnings` | Before handoff |
| Live smoke (optional) | `apogee research pools --chain base --chain ethereum --policy configs/screening/default.toml --limit 20` with `.env` Graph key + RPCs | Operator only; not required for CI |

No funded wallet or OKX credentials required for research paths.

---

## Definition of Done

- [ ] R1–R13 satisfied for Base, Ethereum, and Arbitrum. BNB either registered and working, or fail-closed with explicit incomplete-delivery note in README (not claimed as full success).
- [ ] U1–U6 complete with listed tests green offline.
- [ ] `cargo test`, `fmt --check`, and clippy clean.
- [ ] Example policy in repo; CLI usable multi-chain for Base + Ethereum + Arbitrum.
- [ ] README documents multi-chain + policy path behavior; no CLI min-TVL flags; JSON `sources` documented.
- [ ] Abandoned experimental code removed from the tree.

---

## Risks & Dependencies

| Risk | Mitigation |
|------|------------|
| BNB / community Subgraph unhealthy or schema drift | Verify at impl; fail-closed incomplete delivery; same GraphQL fields as Base |
| Ethereum/Arbitrum page-cap on full hourly scan | Live probe page counts; raise `POOL_HOUR_MAX_PAGES` or document lookback limits (KTD8) |
| Multi-chain Graph rate limits | Sequential chain discovery first; concurrent only if stable |
| Report JSON `source` → `sources` breaks scripts | Document break; update CLI tests; no dual shim |
| Default policy path missing outside repo | Error message + README; operators pass absolute `--policy` |
| Shared thresholds uneven across chains | Accept in v1; per-chain overrides deferred |
| Default thresholds too tight/loose | Document as starting point; policy is user-editable |
| Lag constants wrong per chain | Calibrate wall-clock; document constants |

---

## Open Questions

- Deferred: Partial multi-chain success when one chain fails.
- Deferred: Token allow/deny lists; fee-tier allowlists; per-chain threshold overrides.
- Implementation-time: Exact BNB Subgraph id, final lag constants, and eth/arb page-cap needs after live probe.

---

## Sources & Research

- Existing Base pipeline: `src/api/the_graph/uniswap_v3/`, `src/screening/{service,metrics,types}.rs`, `src/cli/commands/research.rs`.
- Pool age already in hourly rows via `pool.createdAtTimestamp` → `created_at` on snapshots.
- Uniswap subgraph overview (Ethereum mainnet V3 id `5zvR82QoaXYFyDEKLZ9t6v9adgnptxYpKpSbxtgVENFV`); Arbitrum explorer deployment `FbCGRftH4a3yZugY7TnbYgPJVEv2LvMT6oF1fxPe9aJM`.
- Confirmed product forks: TOML policy; multi-chain one command; hard gates without token lists.
)
