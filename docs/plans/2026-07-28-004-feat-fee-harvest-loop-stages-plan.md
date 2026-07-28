---
title: Fee-Harvest Loop Stages - Plan
type: feat
date: 2026-07-28
topic: fee-harvest-loop-stages
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
product_contract_source: ce-brainstorm
execution: code
---

# Fee-Harvest Loop Stages - Plan

## Goal Capsule

- **Objective:** Establish Apogee as a three-stage fee-harvest loop (Select → Operate → Learn) and implement the first skeleton slice: durable trade records on position open/close with minimal retrieval.
- **Authority:** Product Contract below; repo conventions in `AGENTS.md`.
- **Stop:** No strategy rewrite, no web research, no multi-strategy platform, no Operate redesign beyond logging hooks.
- **Tail:** Offline tests; live open/close only if user chooses; commit only if asked.

---

## Product Contract

### Summary

Apogee’s fee-harvest product is a closed loop of three stages. The first build is **Learn**: record open/close of Uniswap V3 positions so trades are comparable later. Select stays the screener; Operate stays existing position flows with thin hooks.

### Problem Frame

Strategy thrash without feedback: capital goes on without a durable answer to which pairs/chains paid. More layers without Learn reorganize losses. The missing skeleton piece is outcome memory.

### Key Decisions

- **Three stages only** (session-settled: user-directed — chosen over five named layers). Select / Operate / Learn. Governs R1–R3.
- **Skeleton before strategy quality** (session-settled: user-directed). Governs R4.
- **Research not a separate stage** (session-settled: user-approved). Governs R10, Scope.
- **Execute + manage = Operate** (session-settled: user-approved). Governs R2.
- **Accounting + analysis = Learn** (session-settled: user-approved). Governs R3, R5–R8.
- **First slice is Learn** (session-settled: user-directed — chosen over Operate-handoff-first). Governs R5–R9.

### Requirements

**Product shape**

- R1. Product is Select → Operate → Learn (not five peer layers).
- R2. Open, size/risk, manage, close are Operate phases (not separate mandatory product stages).
- R3. Outcome recording and later comparison are Learn.

**Skeleton posture**

- R4. Prioritize closed-loop skeleton over new strategy algorithms.
- R5. First skeleton slice is Learn on open/close.

**Learn (first slice)**

- R6. On open: record trade/position identity, chain, pool/pair identity, fee tier if known, open time, and selection context if available.
- R7. On close: record close time, close path if known, and a comparable money outcome.
- R8. Operator can list closed trades with those fields without scraping logs.
- R9. Learn hooks into existing open/close paths without rewriting screener or strategies (strategy closes should also record when they call the same close path).

**Select / Operate context**

- R10. Select remains current screener + policy for this slice.
- R11. Operate remains current position open/close (plus existing strategy use of those APIs) except Learn hooks.

### Key Flows

- F1. Open → learn open record (R6, R9).
- F2. Close → learn close + outcome (R7–R8).
- F3. List closed trades (R8).

### Acceptance Examples

- AE1. Open via `position open` → learn open record with chain + pool.
- AE2. Close via `position close` → closed trade listable with outcome field.
- AE3. Screener and open/close still work; no strategy redesign required.

### Success Criteria

- Language Select/Operate/Learn used consistently in this plan’s delivery.
- Manual open→close yields at least one complete closed trade in Learn.
- No R forces web research or a new strategy algorithm.

### Scope Boundaries

**In:** three-stage shape; Learn ledger + list; thin Operate hooks.

**Deferred:** Select scoring beyond screener; Select→Operate auto handoff; Operate daemon redesign; rich analytics; strategy rewrite.

**Outside:** web research stage; five-layer microservices; ML ranking.

### Outstanding Questions

**Deferred to Planning** (resolved below in Planning Contract where possible)

- Storage, P&L definition, fail behavior, CLI name — see KTDs.

**Resolve Before Planning:** none.

---

## Planning Contract

### Product Contract preservation

Product Contract meaning preserved from requirements-only brainstorm; enrichment adds HOW only. Session-settled product decisions remain on Key Decisions with Governs links.

### Key Technical Decisions

- KTD1. **Append-only JSONL ledger** (chosen over sqlite/postgres for v1). Path default `data/trades.jsonl` (or env `APOGEE_LEARN_PATH`). One JSON object per line; open event and close event (or single row updated by rewriting is forbidden—prefer open line + close line keyed by `token_id`+`chain`, or one mutable “active” map is more complex—**prefer two event types** `opened` / `closed` with shared `trade_id` = `{chain}:{token_id}`). No new heavy DB dependency.
- KTD2. **Module `src/learn/`** pure record + file I/O; CLI thin. Not under `screening/`.
- KTD3. **Hooks at success sites:** after successful `open_position` / `close_position` in `execute_position` (`src/cli/commands/chain.rs`). Strategy paths that call `manager.close_position` need the same recorder—prefer a single wrapper on `PositionManager` methods or a small `record_open`/`record_close` called from manager after success so strategies inherit hooks. **Prefer manager-level hooks** so strategy closes satisfy R9 without duplicating CLI-only instrumentation.
- KTD4. **Comparable outcome v1:** store raw amounts available at close (collected token0/token1 if present, tx hashes) plus optional simple USD fields only if already cheap to compute; do **not** invent full IL/gas accounting in v1. Document that v1 outcome is “inventory delta snapshot,” not tax-grade P&L. Planning leaves a `outcome_note` string field for human interpretation if numbers incomplete.
- KTD5. **Fail behavior:** capital path wins—if learn write fails after successful on-chain open/close, log loud stderr / tracing error and **do not** reverse the trade. Optionally set nonzero only if `APOGEE_LEARN_STRICT=1` (default off).
- KTD6. **CLI:** `apogee learn list` (or `apogee trades list`) listing closed (and optionally open) records as table/JSON. Prefer `apogee learn list` under new top-level `Learn` command with one subcommand to leave room for later.
- KTD7. **Selection context v1:** on open, store pool address, token0/token1, chain, ticks/prices if in params; `source: "manual"` default. Screener linkage (pool was in last screen) is deferred—no requirement to join screener output yet.
- KTD8. **gitignore** `data/` trade files; ship `.gitkeep` or document path only.

### High-Level Technical Design

```mermaid
flowchart LR
  Select[Select: screener] -.->|later handoff| Operate
  Operate[Operate: position open/close] --> LearnWrite[Learn: append JSONL]
  LearnWrite --> LearnList[apogee learn list]
```

Directional event shape (not implementation lock):

```text
{"event":"opened","trade_id":"base:123","chain":"base","pool":"0x…","token_id":"123","at":"…",…}
{"event":"closed","trade_id":"base:123","at":"…","outcome":{…},…}
```

### Sequencing

1. Learn types + JSONL store + unit tests.
2. Hook PositionManager (or equivalent) open/close success.
3. CLI `learn list`.
4. README / AGENTS note on stages and data path.

---

## Implementation Units

### U1. Learn store and types

- **Goal:** Append-only ledger API for open/close events and list closed trades.
- **Requirements:** R3, R5–R8
- **Files:**
  - `src/learn/mod.rs`, `src/learn/store.rs`, `src/learn/types.rs` (create)
  - `src/lib.rs` (export module)
  - unit tests in store
- **Approach:**
  1. Define `TradeEvent` / opened / closed structs with serde.
  2. `LearnStore::from_env_or_default()` → path; `record_opened`, `record_closed`, `list_closed`.
  3. `trade_id = "{chain}:{token_id}"`.
  4. Tests with tempfile.
- **Test scenarios:**
  - Append open then close → list_closed length 1 with outcome.
  - Missing file → empty list.
  - Corrupt line → skip or error clearly (prefer skip bad lines with count, or hard error—choose hard error on read for v1 simplicity if file small).
- **Verification:** `cargo test` learn module.

### U2. Operate hooks on open/close success

- **Goal:** Every successful mint/close path writes Learn without strategy rewrites.
- **Requirements:** R6, R7, R9, R11; AE1–AE2
- **Dependencies:** U1
- **Files:**
  - `src/dex/uniswap_v3/position_manager.rs` (and types for outcomes if needed)
  - optional thin adapter if manager must stay free of I/O—then inject `Option<&LearnStore>` or callback; **prefer** store call from CLI + strategy call sites only if manager injection is too invasive—**actually prefer manager post-success hooks with store resolved inside learn module** to cover strategies.
- **Approach:**
  1. After successful open, build opened event from params + `MintOutcome`.
  2. After successful close, build closed event from `CloseOutcome` + any amounts.
  3. Unit test with mock store trait if needed; else integration-style tempfile behind a test-only path override.
- **Test scenarios:**
  - With test path env, open_position success path records (if pure unit hard, test recorder pure functions from outcomes).
  - Pure: `opened_event_from_mint(...)` field mapping tests.
- **Verification:** unit tests; manual open/close optional.

### U3. CLI `learn list`

- **Goal:** Operator retrieves closed trades.
- **Requirements:** R8; F3
- **Dependencies:** U1
- **Files:**
  - `src/cli/commands/learn.rs` (create)
  - `src/cli/commands/mod.rs`, `src/cli/app.rs`
- **Approach:** `LearnCommands::List { json }`; table or pretty JSON.
- **Test scenarios:** parse `apogee learn list`; parse `--json`.
- **Verification:** clap tests.

### U4. Docs

- **Goal:** Document three stages and Learn path.
- **Requirements:** R1, R4
- **Files:** `README.md` short section; `.gitignore` for `data/`
- **Test expectation:** none.
- **Verification:** docs match CLI.

---

## Verification Contract

| Gate | Check |
|------|--------|
| Unit | `cargo test` |
| Lint | `fmt --check`, `clippy -D warnings` |
| Manual optional | open then close a tiny position; `apogee learn list` shows row |

---

## Definition of Done

- [ ] R1–R11 satisfied for the Learn first slice.
- [ ] U1–U4 complete; offline tests green.
- [ ] Manual path optional but AE1–AE2 demonstrable when run.
- [ ] No strategy algorithm rewrite in the diff.

---

## Risks

| Risk | Mitigation |
|------|------------|
| Incomplete P&L | KTD4: raw + note; full IL later |
| Strategy closes miss hooks | Manager-level hooks (KTD3) |
| Learn fail after chain success | Capital wins; loud error (KTD5) |
| JSONL concurrency | Single-operator CLI; document no multi-writer |

---

## Sources

- Product: brainstorm `docs/plans/2026-07-28-004-feat-fee-harvest-loop-stages-plan.md` (this file).
- Operate: `src/cli/commands/chain.rs` `execute_position`; `src/dex/uniswap_v3/position_manager.rs` open/close.
- Select: `src/screening/`, `apogee screener`.
