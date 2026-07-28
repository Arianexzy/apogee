---
title: Fix BNB Uniswap V3 Subgraph Source - Plan
type: fix
date: 2026-07-28
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
product_contract_source: ce-plan-bootstrap
execution: code
---

# Fix BNB Uniswap V3 Subgraph Source - Plan

## Goal Capsule

- **Objective:** Restore BNB research screening by pointing at a Graph Network Subgraph that has live allocations, and fail with actionable guidance if BNB cannot be queried. Optionally soften multi-chain so one broken chain does not wipe successful chains.
- **Authority:** This plan; current BNB registration in `src/api/the_graph/constants.rs` / `descriptor.rs`.
- **Stop:** Do not switch to PancakeSwap-only data as “Uniswap V3 BNB”; do not invent subgraph IDs without a live `_meta` probe.
- **Tail:** Live smoke against The Graph after the ID change; commit only if asked.

---

## Product Contract

### Summary

`apogee research pools` fails on BNB with `subgraph not found: no allocations` because the compiled BNB Subgraph id has no active indexers. Replace it with a healthy public Uniswap V3 (BSC) deployment, verify the hourly GraphQL schema still matches, document the override env, and decide multi-chain failure policy when one chain’s source is dead.

### Problem Frame

Live error (user):

```text
Error: pool discovery failed for bnb
Caused by:
  0: failed to fetch Subgraph _meta for bnb
  1: The Graph GraphQL error for operation=SubgraphMeta: subgraph not found: no allocations
```

Root cause: `DEFAULT_BNB_UNISWAP_V3_SUBGRAPH_ID` is currently `2uChMXCXdR5Dp97MLTXxN9ZicRvKxQR5qsYyVoV2ge7M` (community “Uniswap v3 - BNB chain”). Explorer/network state reports **no allocations** → gateway returns GraphQL “subgraph not found: no allocations”. Base/Ethereum work because their ids still have indexers.

This is an **external index availability** issue, not RPC or policy parsing. Multi-chain fail-all then aborts the entire run when BNB is in `run.chains`.

### Requirements

- R1. BNB research uses a Subgraph id that successfully answers `_meta` (and preferably one page of `poolHourDatas` with the existing query document) on The Graph Network with a normal API key.
- R2. `BNB_UNISWAP_V3_SUBGRAPH_ID` continues to override the compiled default without recompile.
- R3. Unit tests assert the registered default id (and env override path) still resolve for `ChainName::Bnb`.
- R4. Docs (README and/or default.toml comments) note that BNB relies on a community Network subgraph and can be overridden if allocations disappear again.
- R5. If no healthy Uniswap V3 BNB subgraph can be verified at implementation time, fail-closed: remove BNB from research capability (descriptor error) and document — do not ship another dead id.
- R6. **Multi-chain resilience (in scope):** when multiple chains are selected, a failure on one chain (missing allocations, stale index, missing RPC) must not discard successful chains’ results. Emit a non-zero exit only if **all** selected chains fail; otherwise print/table successful pools and report per-chain failures on stderr (or in JSON report metadata). Single-chain runs still hard-fail.

### Acceptance Examples

- AE1. Covers R1. Given a valid Graph API key and BNB RPC, when `apogee research pools --chain bnb` runs, discovery completes without “no allocations”.
- AE2. Covers R6. Given policy `chains = ["base", "bnb"]` and BNB still broken but Base OK, when `research pools` runs, Base pools appear and BNB failure is reported without aborting the whole command as the only outcome.
- AE3. Covers R2. Given `BNB_UNISWAP_V3_SUBGRAPH_ID=<other>`, descriptor uses the override.

### Scope Boundaries

**In scope:** BNB subgraph id swap + live verification of schema; multi-chain partial success; docs/tests.

**Out of scope:** PancakeSwap as a protocol; custom hosted service endpoints; automatic subgraph health probing at startup beyond normal discovery errors; changing Base/Eth/Arb ids unless a live probe shows they also lack allocations.

---

## Planning Contract

### Key Technical Decisions

- KTD1. **Primary candidate id** (verify live before shipping): Graph Explorer “Uniswap V3 BNB” on network `bsc`:
  - `G5MUbSBM7Nsrm9tH2tGQUiAF4SZDGf2qeo1xPLYjKr7K`
  - Current dead id: `2uChMXCXdR5Dp97MLTXxN9ZicRvKxQR5qsYyVoV2ge7M` (same family of community deploys; no allocations).
  - Implementation step 0: with real `THE_GRAPH_API_KEY`, `POST` `_meta` (and optional small `poolHourDatas` page) against both ids; ship only an id that returns data. If neither works, fail-closed per R5.
- KTD2. **Schema check:** Existing GraphQL in `POOL_HOUR_DATAS_QUERY` assumes Uniswap V3 subgraph entities (`poolHourDatas`, `pool.createdAtTimestamp`, `feeTier`, etc.). If the healthy BNB deploy uses a divergent schema, either adjust the BNB adapter path or fail-closed—do not silently map wrong fields.
- KTD3. **Partial multi-chain (R6):** In `research` CLI loop, catch per-chain errors, push successes into merge, log failures with chain name + cause to stderr; if `sources` non-empty after loop, merge/rank and exit 0; if empty, exit with combined error. Aligns with research UX when one community subgraph dies.
- KTD4. **No new dependencies.** Constant + CLI loop only.

### Sequencing

1. Live-probe candidate BNB ids; pick one or fail-closed.
2. Update `DEFAULT_BNB_UNISWAP_V3_SUBGRAPH_ID` + tests/docs.
3. Multi-chain partial success in research CLI.
4. Smoke: `--chain bnb` and multi-chain policy including bnb.

---

## Implementation Units

### U1. Replace / verify BNB Subgraph default id

- **Goal:** Compiled BNB id has allocations and answers our GraphQL.
- **Requirements:** R1–R5; AE1, AE3
- **Files:**
  - `src/api/the_graph/constants.rs`
  - `src/api/the_graph/uniswap_v3/descriptor.rs` (tests if they hardcode old id)
  - `README.md` / `.env.example` note if needed
- **Approach:**
  1. Live probe `G5MUbSBM7Nsrm9tH2tGQUiAF4SZDGf2qeo1xPLYjKr7K` (and current id for contrast).
  2. On success: set `DEFAULT_BNB_UNISWAP_V3_SUBGRAPH_ID` to the working id; keep lag constant unless probe shows otherwise.
  3. On failure of all candidates: remove BNB match arm success path (source-not-configured) and document.
- **Test scenarios:**
  - Unit: Bnb descriptor resolves to new default id; env override still works; Polygon still unsupported.
  - Live (manual): AE1.
- **Verification:** Unit tests offline; operator live smoke for AE1.

### U2. Multi-chain partial success for research CLI

- **Goal:** One dead chain does not discard the rest of the screen.
- **Requirements:** R6; AE2
- **Dependencies:** None (can ship with U1)
- **Files:**
  - `src/cli/commands/research.rs`
  - optional: `PoolDiscoveryReport` / JSON field for `errors` if clean (prefer stderr-only if JSON shape should stay simple—**prefer** add optional `errors: Vec<{chain, message}>` on report for JSON consumers)
- **Approach:**
  1. Loop chains; on `Err`, record message, `tracing`/`eprintln!` with chain name.
  2. On `Ok`, extend sources/pools.
  3. If no successes: return aggregated error listing each chain failure.
  4. If any success: merge/rank/limit; include errors in JSON when `--json` if field added.
- **Test scenarios:**
  - Pure helper or mocked path: two chains, one error, one snapshots → report has survivors.
  - All fail → error mentions both chains.
- **Verification:** unit tests without network where possible.

### U3. Docs

- **Goal:** Operators know BNB subgraph can die and how to override.
- **Requirements:** R4
- **Files:** `README.md`, policy/default.toml comment optional
- **Approach:** Document `BNB_UNISWAP_V3_SUBGRAPH_ID`, “no allocations” meaning, multi-chain partial behavior.

---

## Verification Contract

| Gate | Check |
|------|--------|
| Unit | `cargo test` |
| Lint | `cargo fmt --check`, `clippy -D warnings` |
| Live | `apogee research pools --chain bnb --limit 5` with Graph key + `BNB_HTTP_RPC_URL` |
| Live multi | Policy or CLI with base + bnb: base rows present even if bnb still fails mid-fix |

---

## Definition of Done

- [ ] BNB either works live under the new default id, or is fail-closed with clear docs (no silent dead id).
- [ ] Multi-chain partial success implemented and tested.
- [ ] Tests + clippy clean; README updated.

---

## Risks

| Risk | Mitigation |
|------|------------|
| Candidate G5MU… also has no allocations or wrong schema | Live probe before commit; fail-closed |
| Community subgraph schema drift vs Base query | Probe `poolHourDatas` fields used by parse.rs |
| Partial success hides total misconfig | Still fail hard when every chain fails; stderr lists failures |

---

## Sources

- Live error: `subgraph not found: no allocations` on BNB `_meta`.
- Current code: `DEFAULT_BNB_UNISWAP_V3_SUBGRAPH_ID = 2uChMXCXdR5Dp97MLTXxN9ZicRvKxQR5qsYyVoV2ge7M`.
- Explorer candidates: `2uChMX…` (no allocations / not healthy), `G5MUbSBM7Nsrm9tH2tGQUiAF4SZDGf2qeo1xPLYjKr7K` (Uniswap V3 BNB, network bsc — verify live).
