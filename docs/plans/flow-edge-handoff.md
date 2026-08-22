---
artifact_contract: "ce-handoff/v1"
created_at: "2026-07-29T05:04:04Z"
title: "Flow-edge Select through U5; run learn validate next"
summary: "U1–U5 net-edge Select path landed on flow-edge-table-selection; living layer docs + screener --output CSV; next milestone is live apogee learn validate (R12), not ambush/Operate capital."
keywords: ["apogee", "select", "net-edge", "u5", "learn-validate", "screener", "layers", "r12", "flow-edge"]
cwd: "/home/ken/coding/apogee"
resume_focus: "Run live apogee learn validate on Base (or help interpret results); only then decide ranking/capital posture. Do not treat U6–U10 as the next milestone unless user asks."
repository: "apogee"
repo_root_sha: "6abe64b1"
branch: "flow-edge-table-selection"
head: "c6acf40"
---

# Handoff: flow-edge Select → U5 verdict

## Objective and user intent

Implement and land the **flow-edge table selection** arc (plan 007): Select measures toxic flow / **net edge**, Learn can **validate** whether net edge outranks gross APR on Base history before capital treats ranking as truth (R12).

User paused for **living layer documentation**, then asked for **screener `--output` CSV**. Most recent product judgment: the honest first milestone is **U5 returning a live verdict**, not opening positions on net-edge. User was advised to run `apogee learn validate` when Base RPC + Graph are ready.

## Work completed (this lineage)

Committed on branch `flow-edge-table-selection` (HEAD `c6acf40`; tracking `origin/flow-edge-table-selection` with clean index except local CSV artifacts):

| Commit area | Notes |
|-------------|--------|
| **U1** | Per-pool swap pagination (The Graph) — earlier on branch |
| **U2** | Flow composition / markout pure metrics |
| **U3** | `net_edge_rate`, `PoolSortBy::NetEdge`, `min_net_edge_rate`, None pass-through gate |
| **U4** | Base-only enrichment under cap, micro-TVL band, concurrent fetch, tip-second swap window, EnrichmentSummary → stderr notes, table columns |
| **U5** | `src/learn/validate.rs` walk + paired Spearman; `apogee learn validate`; review fixes: decimal-aware USD, paired NE/APR universe, 49h hour lookback when tip hour-aligned |
| **Docs** | `docs/layers/` system overview + full Select / Operate / Learn guides; living-doc contract |
| **CSV** | `apogee screener --output PATH` → flat pool CSV; stdout still table/json; stderr `wrote: PATH` |
| **Misc** | GraphQL transient indexer retry (`c6acf40`) |

Plan authority: `docs/plans/2026-07-28-007-feat-flow-edge-table-selection-plan.md`.

## Decisions and constraints

- **R12 / two-stage landing:** default sort stays **APR** until validate says net edge outranks; net-edge is selectable now (`--sort-by net-edge`).
- **Capital vs bookkeeping:** Learn ledger write is best-effort; never reverse on-chain success (`APOGEE_LEARN_STRICT=1` only affects post-success exit).
- **U5 geometry residual:** validate walk is two-sided ±5% continuous LP; ambush is different — green validate ≠ ambush capital license.
- **Validate policy:** junk floors on; **both** `min_gross_fee_apr_percent` and `min_net_edge_rate` forced **off**; Base only; `VALIDATE_ENRICHMENT_CAP=100`; `VALIDATE_MIN_POOLS=20`; **paired** sample only.
- **Enrichment:** Base-only v1; micro-TVL $20k–$500k first; cap 50 interactive; unavailable ≠ zero (R8).
- **Layer docs are living:** update `docs/layers/*` when handoffs/behavior change.
- **Do not auto-commit** unless user asks (user previously said stop committing mid-stream; later work may already be committed on branch).

## Current state

- **Branch:** `flow-edge-table-selection` @ `c6acf40`
- **Worktree:** clean of source changes; **untracked machine-local only:**
  - `/home/ken/coding/apogee/pools.csv` (likely screener export)
  - `/home/ken/coding/apogee/.~lock.pools.csv#` (LibreOffice lock — ignore)
- **Live validate:** advised but **not confirmed run/result in this session**.

## Authoritative references

- Plan: `docs/plans/2026-07-28-007-feat-flow-edge-table-selection-plan.md`
- Layers: `docs/layers/README.md`, `select.md`, `operate.md`, `learn.md`
- Select code: `src/screening/`, Graph `src/api/the_graph/`
- Learn: `src/learn/{store,types,validate}.rs`, CLI `src/cli/commands/learn.rs`
- Screener CLI: `src/cli/commands/screener.rs`
- Policy: `configs/screening/default.toml`
- Contributor stages: `AGENTS.md`

## Unfinished / next

1. **Primary:** Run `apogee doctor --chain base` then `apogee learn validate` (or `--json`). Interpret `NetEdgeOutranks` | `AprOutranksOrTie` | `InsufficientSample`.
2. **If green:** process discussion only (flip default sort / gates) — no auto policy rewrite; still no ambush capital solely from walk.
3. **If APR wins / thin sample:** keep APR default; retune or re-run; do not fund net-edge ranking thesis.
4. **U6–U10** (one-sided guard, sellability, ambush, episodes) only if user continues the plan **after** ranking verdict discipline.
5. Optional cleanup: ignore/delete local `pools.csv` lock junk; do not commit CSV dumps.

## Verification already done (in session history)

- Unit tests + clippy green for U4/U5 review fixes, screener CSV tests.
- Live Graph validate **not** verified here.

## Suggested next commands (for the human or a resumed agent after approval)

```bash
cd /home/ken/coding/apogee
apogee doctor --chain base
apogee learn validate
# apogee learn validate --json
```

Needs: `THE_GRAPH_API_KEY`, `BASE_HTTP_RPC_URL`. No wallet.

## Skills that may help

- `ce-work` — implement later units from plan 007
- `ce-code-review` — review uncommitted or PR diffs
- `ce-explain` / layer docs — already produced; keep living
- Do **not** invent capital path from green validate without user intent

