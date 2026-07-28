---
title: Soft-Skip Bad Screener Pool Rows - Plan
type: fix
date: 2026-07-28
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
product_contract_source: ce-plan-bootstrap
execution: code
---

# Soft-Skip Bad Screener Pool Rows - Plan

## Goal Capsule

- **Objective:** When a single Uniswap V3 `poolHourDatas` row cannot be parsed (e.g. empty token symbol), skip that row and keep screening the rest of the chain so healthy ethereum/base/bnb pools still appear.
- **Authority:** This plan; user confirmation to soft-skip all per-row parse failures (not only empty symbols).
- **Stop:** Do not weaken GraphQL transport, page `_meta` pin, pagination integrity, or conflicting-duplicate fail-closed rules into soft skips.
- **Tail:** Unit tests on the fetch loop prove mixed good/bad pages still return good rows; live `apogee screener` smoke is optional confirmation only.

---

## Product Contract

### Summary

Multi-chain discovery already soft-fails **whole chains**, but a single dirty Subgraph row aborts **that chain’s entire** `poolHourDatas` fetch. Soft-skip unparseable rows inside the pagination loop so one bad pool cannot zero out ethereum (or any other chain).

### Problem Frame

Live symptom:

```text
warning: pool discovery failed for ethereum: failed to fetch poolHourDatas for ethereum: pool 0x9963536672d5037B986a4CBe00780b1937F79e91 has empty token symbol
```

Then the ranked table contains **no ethereum pools** while base/bnb still rank. Multi-chain accumulation in `src/cli/commands/screener.rs` is working; the failure is **inside** the chain:

1. `parse_pool_hour_row` correctly rejects empty symbols (`src/api/the_graph/uniswap_v3/parse.rs`).
2. `fetch_pool_hours_with` uses `parse_pool_hour_row(chain, row)?`, so the first bad row aborts pagination and returns `Err` for the whole chain (`src/api/the_graph/uniswap_v3/fetch.rs`).
3. CLI records ethereum as a chain-level discovery failure and continues other chains — ethereum contributes zero pools.

Subgraph data regularly includes malformed token metadata; fail-closed on one row is the wrong reliability trade for a screener.

### Requirements

- R1. A single unparseable `poolHourDatas` row must not abort discovery for that chain; remaining valid rows must still aggregate and rank.
- R2. Soft-skip applies to **all** per-row parse failures (empty symbol, invalid address, non-finite USD, bad decimals, missing fields, etc.), not only empty symbols. `(session-settled: user-directed — chosen over empty-symbol-only: broader resilience to dirty Subgraph data.)`
- R3. Operators must still learn that rows were dropped: warn with enough identity (chain, pool address when available, short cause) without requiring a fatal exit.
- R4. Transport / GraphQL errors, page `_meta` mismatches, non-advancing cursors, page-cap exhaustion, and conflicting-duplicate / pool-metadata-change integrity errors still fail the chain (hard fail).
- R5. If every row on a chain is unparseable, discovery may complete with an empty pool list for that chain (source metadata still present when `_meta` and pagination succeeded) rather than hard-failing solely because zero rows survived.
- R6. Typed parse helpers keep rejecting invalid rows; soft-skip is a **fetch-loop** policy, not a relaxation of `PoolHourRecord` invariants.

### Acceptance Examples

- AE1. Covers R1, R2. Given a page with one empty-symbol pool and several valid pools, when `fetch_pool_hours` runs, valid pools are returned and the empty-symbol pool is omitted.
- AE2. Covers R1, R2. Given a page mixing one invalid-address row and valid rows, when fetch runs, valid rows remain and the invalid row is skipped.
- AE3. Covers R4. Given a GraphQL transport error on a page request, when fetch runs, the call returns `Err` (no silent empty success).
- AE4. Covers R3. Given at least one skipped row, when fetch runs, a warning is emitted that includes the pool identity or row cause (not a silent drop).

### Scope Boundaries

**In scope:** Fetch-loop soft-skip for parse failures; warning UX; unit tests on `fetch_pool_hours_with` (and parse tests unchanged for hard-reject semantics).

**Out of scope:** Changing multi-chain CLI accumulation (already correct); fixing Subgraph indexing quality; inventing placeholder symbols; changing aggregation/ranking policy; softening integrity conflicts inside `ingest_record`.

**Deferred to Follow-Up Work:** Structured skipped-row counts on `PoolDiscoveryReport` / JSON output (today: stderr/tracing warnings only); dedupe of repeated warnings across many hourly rows of the same bad pool if noise becomes a problem after shipping.

---

## Planning Contract

### Key Technical Decisions

- KTD1. **Soft-skip at the fetch loop, not in parse.** Keep `parse_pool_hour_row` fail-closed so typed records stay trustworthy. In `fetch_pool_hours_with`, on `Err` from parse, log and `continue` to the next wire row. `(session-settled: user-directed — chosen over empty-symbol-only skip: all per-row parse errors.)`
- KTD2. **Hard-fail surface stays hard.** Failures from `fetch_page`, `validate_page_meta`, pagination cursor/cap rules, and `ingest_record` integrity checks continue to use `?` / return `Err`. Soft-skip is only “this wire row did not become a `PoolHourRecord`.”
- KTD3. **Warning channel.** Use `tracing::warn!` with chain + error message (same style as The Graph client retries in `src/api/the_graph/client.rs`). CLI default log level is `info` (`src/cli/app.rs`), so `warn` appears on stderr without `-v`. Do not escalate skipped rows into chain-level `ChainDiscoveryError` (that would again drop the chain’s successful pools).
- KTD4. **Cursor uses wire ids.** Pagination already advances on last wire row `id`; skipped parses must not change cursor selection — full pages still page even if some rows were dropped.
- KTD5. **No new dependencies.** Local `match` / log / continue only.

### High-Level Technical Design

```mermaid
flowchart TB
  page[Fetch page GraphQL] --> meta{validate_page_meta}
  meta -->|fail| hard[Err chain]
  meta -->|ok| rows[For each wire row]
  rows --> parse{parse_pool_hour_row}
  parse -->|Err| warn[warn + skip row]
  parse -->|Ok| ingest{ingest_record}
  ingest -->|conflict| hard
  ingest -->|ok| keep[Keep record]
  warn --> next[Next row / next page]
  keep --> next
  next --> more{More pages?}
  more -->|yes| page
  more -->|no| ok[Ok records]
```

### Sequencing

1. Change fetch loop soft-skip + warnings.
2. Add mixed good/bad fetch unit tests (empty symbol + another parse failure + transport still fails).
3. Confirm parse unit tests still reject bad rows at the typed boundary.

---

## Implementation Units

### U1. Soft-skip unparseable rows in pool-hour fetch

- **Goal:** One bad wire row no longer fails the chain’s hourly fetch.
- **Requirements:** R1–R6; AE1–AE4
- **Dependencies:** None
- **Files:**
  - `src/api/the_graph/uniswap_v3/fetch.rs` (loop + tests)
  - `src/api/the_graph/uniswap_v3/parse.rs` (read-only for behavior; only touch if a small test helper is needed — prefer not)
- **Approach:**
  1. In `fetch_pool_hours_with`, replace `parse_pool_hour_row(chain, row)?` with match: `Ok` → `ingest_record(...)?`; `Err` → warn (chain, error) and continue.
  2. Leave `ingest_record` failures hard (integrity).
  3. Document in module/`fetch_pool_hours` docs that dirty rows are skipped.
  4. Update `fetch.rs` module error docs so “invalid rows” no longer means whole-fetch abort.
- **Patterns to follow:** Multi-chain soft-fail messaging in `src/cli/commands/screener.rs` (`accumulate_chain_result`); existing injectable `fetch_pool_hours_with` tests in the same file; fail-closed parse tests in `parse.rs`.
- **Test scenarios:**
  - Happy path: page of only valid rows still returns the same records as today.
  - Covers AE1: one empty-symbol row among valid rows → fetch `Ok`, valid count unchanged minus the bad pool’s hours, bad pool absent.
  - Covers AE2: one invalid-address (or NaN USD) row among valid rows → same soft-skip behavior.
  - Covers AE3: page fetcher returns `Err` → overall fetch `Err`.
  - Covers AE4: skipped row path is observable in tests via returned data shape (and optionally by capturing logs if the repo already has a tracing test helper; otherwise rely on integration smoke for log text).
  - Edge: all rows unparseable on a short page → `Ok(vec![])`, not `Err`.
  - Regression: conflicting-duplicate / metadata-change still `Err` after successful parse.
- **Verification:** `cargo test` covering `api::the_graph::uniswap_v3::fetch` (and existing parse tests still green). Optional: live `apogee screener` no longer prints `pool discovery failed for ethereum` solely for empty-symbol rows, and ethereum pools appear when other ethereum data is healthy.

### U2. (Optional if U1 tests are insufficient) Parse fixture coverage for empty symbol

- **Goal:** Explicit unit that empty symbol remains a parse `Err` so soft-skip policy stays at the fetch boundary.
- **Requirements:** R6
- **Dependencies:** U1
- **Files:**
  - `src/api/the_graph/uniswap_v3/parse.rs` (tests only)
- **Approach:** Add `rejects_empty_token_symbol` mirroring `rejects_invalid_address` / `rejects_non_finite_usd` if not already present.
- **Test scenarios:**
  - Empty `token0.symbol` or `token1.symbol` → parse error mentioning empty token symbol.
- **Verification:** Parse tests pass; implementer may fold this into U1 if already covered.

**Test expectation for pure docs-only follow-ups:** none — not in this plan’s active units.

---

## Verification Contract

| Gate | Command / check | Applies to |
|------|-----------------|------------|
| Unit tests | `cargo test` (at least the_graph uniswap_v3 fetch/parse) | U1, U2 |
| Lint posture | Prefer `cargo clippy --all-targets --all-features -- -D warnings` if touching production paths | U1 |
| Live smoke (optional) | `apogee screener` with Graph key; ethereum warning for empty symbol must not zero the chain when other pools exist | U1 |

---

## Definition of Done

- [ ] Fetch loop soft-skips all per-row parse failures with a visible warning.
- [ ] Hard failures (transport, meta, pagination integrity, ingest conflicts) unchanged.
- [ ] Unit tests cover mixed good/bad pages and at least one non-symbol parse failure.
- [ ] Parse layer still rejects empty symbols / invalid rows.
- [ ] No abandoned experiment code left in the diff.
- [ ] Live screener (when credentials available) shows ethereum pools despite dirty rows that previously aborted the chain.
