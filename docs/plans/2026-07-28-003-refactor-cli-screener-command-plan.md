---
title: Rename CLI research to screener - Plan
type: refactor
date: 2026-07-28
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
product_contract_source: ce-plan-bootstrap
execution: code
---

# Rename CLI `research` to `screener` - Plan

## Goal Capsule

- **Objective:** Expose pool discovery as `apogee screener …` instead of `apogee research …`, with matching type/module names and docs.
- **Authority:** This plan; current CLI in `src/cli/`.
- **Stop:** Do not rename the `src/screening/` library module or change discovery behavior.
- **Tail:** Offline tests + help text; commit only if asked.

---

## Product Contract

### Summary

Operators run the market screener via **`apogee screener`** (flat command — no nested `pools` subcommand). Same flags and policy as today’s `research pools`. The word `research` is removed from the user-facing CLI surface.

### Problem Frame

The feature is a **screener** (policy-driven ranking), but the top-level command is still `research`, which is vague and mismatches module/docs language (`screening`, policy path, etc.).

### Requirements

- R1. Top-level clap command is `screener` (not `research`).
- R2. **Flat command:** `apogee screener` carries the former `pools` flags directly (`--chain`, `--lookback-hours`, `--limit`, `--policy`, `--json`) with the same behavior. No nested `pools` subcommand.
- R3. `apogee research` and `apogee screener pools` do not appear in `--help` (hard rename + flatten).
- R4. Rust CLI identifiers match: module/file `screener`, args type e.g. `ScreenerArgs`.
- R5. README, `configs/screening/default.toml` comments, and `.env.example` use `apogee screener`.
- R6. Unit tests parse `["apogee", "screener", …]` (not `research` / nested `pools`).

### Acceptance Examples

- AE1. Covers R1–R2. `apogee screener --help` shows policy flags on the screener command itself.
- AE2. Covers R3. `apogee research` and `apogee screener pools` fail to parse.
- AE3. Covers R6. CLI parse tests pass for `["apogee", "screener"]`.

### Scope Boundaries

**In scope:** CLI enum, command module rename, tests, operator-facing docs/comments.

**Out of scope:** Renaming `src/screening/`; changing policy schema; Graph/discovery logic; historical plan docs under `docs/plans/` (leave as historical).

**Deferred:** clap `alias = "research"` for transition (add only if you want a soft migration).

---

## Planning Contract

### Key Technical Decisions

- KTD1. **Command path (session-settled: user-directed — chosen over nested `screener pools`):** flat `apogee screener` with Args on the top-level variant (only one action today; nest later if a second screener action appears).
- KTD2. **Hard break:** no `research` alias in this change (clean help surface). One-line note in README if useful: “formerly `research`”.
- KTD3. **File rename:** `src/cli/commands/research.rs` → `src/cli/commands/screener.rs`; update `mod.rs`, `app.rs` imports and `Commands::Screener`.
- KTD4. **Library stays `screening`:** domain module name is already correct; only the CLI verb changes.

### Sequencing

1. Rename module + clap variants + handler match.
2. Fix tests.
3. Update README / default.toml / `.env.example` strings.

---

## Implementation Units

### U1. CLI rename (module + clap)

- **Goal:** Binary accepts `screener` and routes to the same pools handler.
- **Requirements:** R1–R4; AE1–AE2
- **Files:**
  - `src/cli/commands/research.rs` → rename to `screener.rs`
  - `src/cli/commands/mod.rs`
  - `src/cli/app.rs`
- **Approach:**
  1. Rename file and `ResearchCommands` → `ScreenerCommands`, `ResearchPoolsArgs` → `ScreenerPoolsArgs` (or keep pools args private name consistent).
  2. `Commands::Screener(ScreenerCommands)` with about text still describing discovery/ranking.
  3. Update match arm in `run()`.
- **Test scenarios:**
  - Parse `screener pools` succeeds (with/without flags as existing tests).
  - Parse `research pools` fails.
  - Existing range/json/policy parse tests updated to new prefix.
- **Verification:** `cargo test` CLI tests.

### U2. Docs and comment strings

- **Goal:** Operators only see `screener` in docs and config comments.
- **Requirements:** R5
- **Files:**
  - `README.md`
  - `configs/screening/default.toml` (override path comment)
  - `.env.example` (The Graph comment)
- **Approach:** Replace user-facing `research pools` / `apogee research` examples. Leave internal “research-capable chains” phrasing only if still accurate, or reword to “screener-capable” for consistency in policy errors/docs (prefer align to “screener” in operator-facing strings; internal rustdoc can say “pool screening”).
- **Test expectation:** none for docs.
- **Verification:** grep for `apogee research` in repo (exclude `docs/plans/` and archive if desired) returns none in active product paths.

---

## Verification Contract

| Gate | Check |
|------|--------|
| Unit | `cargo test` |
| Lint | `cargo fmt --check`, `clippy -D warnings` |
| Help | `apogee screener --help`, `apogee screener pools --help` |

---

## Definition of Done

- [ ] `apogee screener pools` is the documented and implemented path.
- [ ] `research` top-level command gone from clap.
- [ ] Tests and docs updated; offline quality gates green.

---

## Risks

| Risk | Mitigation |
|------|------------|
| Muscle memory / scripts using `research` | Hard break by design; optional follow-up alias |
| Incomplete string replace | Grep active tree for `research pools` / `Commands::Research` |
