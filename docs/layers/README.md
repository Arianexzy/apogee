# Product layers — system overview

> **Living document.** This folder is the operator- and contributor-facing map of
> Apogee’s fee-harvest product. When Select, Operate, or Learn behavior changes
> (CLI surface, metrics, gates, handoffs, defaults), update **this file** and the
> affected layer page in the same change. Treat drift here as a product bug:
> newcomers will learn the wrong system.

| Layer doc | Depth today |
|-----------|-------------|
| **[Select](select.md)** | Full newcomer guide |
| **[Operate](operate.md)** | Full newcomer guide |
| **[Learn](learn.md)** | Full newcomer guide (ledger + validate) |

Contributor stage vocabulary also lives in repository root [`AGENTS.md`](../../AGENTS.md).
Plans and requirements for the net-edge / ambush arc live under
[`docs/plans/`](../plans/) (especially `2026-07-28-007-feat-flow-edge-table-selection-plan.md`).

---

## 1. What the system is trying to do

### Uniswap V3 in one screen (prerequisite)

Apogee assumes this background (deeper V3 theory is out of scope here):

- A **concentrated** LP chooses a **price range** (ticks). Fees accrue only while
  pool price is **in range**; out of range the position is mostly one asset and
  idle for fees.
- Each position is an **NFT** (`token_id`) held by the wallet, not a fungible LP
  share of the whole pool.
- Human prices are **token1 per token0**; the protocol uses **ticks** snapped to
  the pool’s **fee-tier tick spacing**.
- **Fee harvest** here means collecting fees (and closing inventory) on that NFT
  — not running an unattended market-making firm.

Apogee is a **CLI for a single hands-on operator** harvesting Uniswap V3 fees at
**sub‑$1k capital**. At that size the binding constraints are not “more
automation” — they are:

1. **Finding pools where fees still look good after toxic flow** (Select).
2. **Entering and exiting with minimal swap friction and hard risk guards**
   (Operate).
3. **Remembering what happened and proving ranking ideas before trusting them
   with money** (Learn).

The product is not three unrelated tools bolted together. It is one **closed
loop** where each layer produces the inputs the next layer needs, and Learn is
designed (over time) to feed judgment back into Select.

```text
┌─────────────┐     candidates / metrics      ┌─────────────┐
│   SELECT    │ ────────────────────────────► │   OPERATE   │
│  (read-only │     operator chooses pool     │  (wallet +  │
│   screen)   │ ◄──────────────────────────── │   chain)    │
└──────▲──────┘     (future: bias from Learn) └──────┬──────┘
       │                                             │
       │     open/close ledger events (shipped)      │
       │     validate net-edge vs APR (shipped)      │
       │     (planned: entry metrics + settlement)   │
       │                                             ▼
       │                                      ┌─────────────┐
       ─ ─ ─ process: capital gate / sort flip ─ ─ ─│    LEARN    │
              after proven ranking (not auto) │ (ledger +   │
                                              │  validate)  │
                                              └─────────────┘
```

**The deliverable is a measured edge, not a fantasy income target.** Sub‑$1k
cannot produce meaningful dollar income at credible rates; what the loop
produces is **evidence** that a ranking and an entry posture are not self-delusion.

---

## 2. The three layers at a glance

| | **Select** | **Operate** | **Learn** |
|--|------------|-------------|-----------|
| **Question it answers** | “Which pools are even worth considering, and how toxic is the flow?” | “How do I put capital on, manage it, and get out?” | “What did we do, and does our ranking idea actually work?” |
| **Capital** | None | Yes (signs txs) | None for validate; ledger is post-trade |
| **Primary CLI** | `apogee screener` | `apogee position …`, `strategy …`, `risk …`, `swap …` | `apogee learn list`, `learn validate` |
| **Primary code** | `src/screening/`, `src/api/the_graph/` | `src/dex/uniswap_v3/`, risk/utils, OKX for swaps | `src/learn/` |
| **Policy / config** | `configs/screening/default.toml` | env RPCs, keystore, strategy flags | `APOGEE_LEARN_PATH`, validate constants |
| **Failure philosophy** | Degrade metrics to N/A; never fake zero edge | On-chain success wins over ledger | Never reverse capital path on write failure |

### 2.1 What works where (chains)

| Capability | Base | Ethereum | Arbitrum | BNB | Polygon |
|------------|:----:|:--------:|:--------:|:---:|:-------:|
| Screener hours + junk/edge filters | ✅ | ✅ | ✅ | ✅ | ❌ no Subgraph |
| Swap composition + net edge | ✅ v1 | ❌ N/A | ❌ N/A | ❌ N/A | ❌ |
| `learn validate` | ✅ | ❌ | ❌ | ❌ | ❌ |
| Positions / strategies / OKX swaps | ✅ | ✅ | ✅ | ✅ | ✅ |

Enrichment and validate are **Base-first** on purpose (cost + episode history).
Operate’s chain set is wider than Select’s screener set.

They share **infrastructure** (CLI shell, chain providers, Graph client, env)
but not **authority**:

- Select may not open positions.
- Learn may not open or close positions.
- Operate may not invent ledger format or ranking formulas — it **uses** Select
  metrics and **emits** Learn events.

---

## 3. How they form one congruent system

Congruence means the layers share a **vocabulary**, a **capital safety story**,
and **handoff contracts** so a newcomer can predict where a feature belongs.

### 3.1 Shared vocabulary (one language across the loop)

| Concept | Select’s use | Operate’s use | Learn’s use |
|---------|--------------|---------------|-------------|
| **Pool identity** | Ranked rows (`chain`, address, pair, fee) | Mint / strategy target | `trade_id`, optional pool on open |
| **Gross fee APR** | Default sort (pre-validation); diagnostic column | Operator may still glance at fee intensity | Baseline ranker in `learn validate` |
| **Net edge rate** | Selectable sort; post-enrichment floor | (Planned) entry evidence; process gate — do not treat net-edge rank as capital truth until validate passes (operator may still mint) | Spearman target vs reference walk; capital-gate evidence |
| **Flow composition** | Markout, imbalance, origins on table/JSON | (Planned) re-fetch at mint for evidence | (Planned) entry composition/net-edge on episodes; validate walk uses swap stream (shipped) |
| **Unavailable ≠ zero** | R8: N/A, never silent zero markout | Must not treat missing metrics as free edge | Validate refuses thin samples; unscoreable ≠ 0 outcome |
| **Base-first toxicity** | Swap enrichment Base-only v1 | Episodes historically Base-focused | Validate Base-only |

If a change invents a parallel name for the same idea (e.g. a second “toxicity
score” only Operate understands), the system stops being congruent — document
and reconcile it here.

### 3.2 Shared capital-safety story (two-stage landing)

The loop is deliberately **conservative about what may move money**:

```text
  TODAY (pre-validation)                AFTER a passing learn validate
  ─────────────────────                ──────────────────────────────
  Select default sort = APR            Select default sort may flip → net-edge
  net-edge selectable via CLI          APR remains selectable diagnostic
  min_gross_fee_apr still on           gross APR floor may drop from shipped policy
  min_net_edge_rate on (attached only) net-edge remains the ranking thesis
  Operate: operator judgment           Operate: capital may follow net-edge rank
  Learn validate: read-only proof      Learn: still records episodes forever
```

**R12 in product language:** do not commit capital *because of* net-edge ranking
until Learn’s retrospective check says net edge outranks gross APR on history.
Select can still *show* net edge; Operate can still open positions the operator
chooses; the **congruence** is that the **shipped default ranking** and the
**capital gate** wait on the same proof.

Important residual honesty (also in the plan): validate walks a **two-sided
±5% reference LP**, while the intended live posture is often a **one-sided
ambush**. A green validate is necessary for the ranking flip — **not** by itself
a full license for ambush PnL geometry. That tension is product debt, not a
layer boundary bug; keep it visible in this doc when either side changes.

### 3.3 Congruent data flow (what actually crosses the seams)

```mermaid
flowchart TB
  subgraph select [Select — read-only]
    P[Policy TOML]
    G[Graph hours + Base swaps]
    M[Metrics: APR, net edge, composition]
    T[Table / JSON report]
    P --> G --> M --> T
  end

  subgraph human [Operator]
    H[Reads table / JSON]
    C[Chooses pool, size, side, strategy]
  end

  subgraph operate [Operate — capital path]
    R[Risk / quotes / guards]
    X[Mint / manage / close / swap]
    R --> X
  end

  subgraph learn [Learn — memory + proof]
    L[Append-only JSONL ledger]
    V[learn validate — history only]
  end

  T --> H --> C
  C --> R
  X -->|after successful open/close| L
  M -.->|same formulas reused| V
  G -.->|hours + swaps, dual windows| V
  V -.->|verdict may flip Select defaults| P
  L -.->|future: bias / episode study| P
```

Solid arrows are **implemented or routine operator practice**.
Dashed arrows are **shared math / planned feedback** — still part of the
system design even when code paths are thin.

---

## 4. Pairwise interactions (how each supports the others)

### 4.1 Select → Operate

**What Select provides**

- A **shortlist**: junk and edge filters remove dead and low-pay noise.
- **Comparable metrics**: TVL, volume, fees, gross APR, and (when enriched)
  net edge + markout + imbalance + origins.
- **Provenance**: indexed block, source metadata, so Operate/debug can see
  whether the screen was fresh.
- **Honest holes**: N/A composition on non-Base, past-cap, or failed enrich —
  Operate must not read those as “safe zero toxicity.”

**What Operate needs from that**

- Enough signal to pick a pool without re-scanning the whole chain by hand.
- Metrics that mean the same thing at mint time if re-fetched (shared
  single-pool composition attach / future ambush pre-flight).

**What Select does *not* provide**

- Position parameters (ticks, amounts, side).
- Sellability of the fill token.
- A guarantee the pool is still good five minutes later (screen is indexed
  history, not a streaming book).

**Operator handoff today**

Select does **not** emit mint flags. The table gives identity + metrics; you
still choose range and size. Worked mapping:

| From Select / inspect | Into `position open` |
|-----------------------|----------------------|
| `POOL` address | `--pool-address` |
| Pair + fee (and inspect token addresses) | `--token0` / `--token1` (must match pool) |
| Inspect spot (token1 per token0) | Operator chooses `--price-lower` / `--price-upper` around or off spot |
| Operator capital judgment | `--amount0-desired` / `--amount1-desired` (human token units) |
| Net edge / markout columns | **Not** CLI flags — judgment only (re-fetch later for entry evidence is planned) |

```bash
apogee screener --chain base --limit 20 --sort-by net-edge
# note POOL, PAIR, FEE, NET_EDGE vs N/A

apogee pool inspect --chain base --pool-address 0x…   # tokens, fee, live tick/spot

apogee position open --chain base \
  --token0 0x… --token1 0x… --pool-address 0x… \
  --price-lower … --price-upper … \
  --amount0-desired … --amount1-desired …
# then optionally: strategy static-active|static-inactive|dynamic --token-id …
```

There is **no automatic** “open top row” path. That is intentional: the product
is a **grinder’s cockpit**, not an unattended bot. Congruence = Select narrows;
Operate executes under human judgment (and later hard guards).

### 4.2 Operate → Learn

**What Operate provides**

- The only layer that **creates economic reality**: mints, collects, closes,
  swaps, strategy exits.
- After **successful** capital ops, best-effort **ledger writes**:
  - open → `TradeEvent::Opened`
  - close → `TradeEvent::Closed` (inventory-delta snapshot, not tax-grade P&L)

**Hard rule (congruence under failure)**

```text
On-chain success  +  ledger write fails  →  still success for capital path
                                          →  loud error / optional strict exit
                                          →  NEVER reverse or hide the trade
```

Learn is **memory**, not a transaction coordinator. If that rule ever inverted,
Operate and Learn would stop supporting each other and start holding capital
hostage to disk.

**What Learn needs from Operate (and planned growth)**

| Today | Planned (episode completeness) |
|-------|--------------------------------|
| chain, token_id, amounts, tx hashes, source | Net-edge + composition that **justified entry** |
| close collect amounts | Settlement-token balance delta + gas across episode |

Without entry metrics on the episode, Learn can list trades but cannot close
the loop on “did the ranking reason match the outcome?”

### 4.3 Learn → Select

**Two different feedback channels**

| Channel | Mechanism | Status |
|---------|-----------|--------|
| **Ranking validation** | `apogee learn validate` reuses Select’s junk floors (edge gates off), dual-window enrich, net edge vs APR vs reference walk | **Implemented** (Base, read-only) |
| **Episode-driven bias** | Ledger analysis tilts policy, weights, or band | **Future** — Select does not read the ledger yet |

**How validate supports Select without owning Select**

1. Builds a **validation policy** from shipped junk floors but **disables**
   `min_gross_fee_apr_percent` and `min_net_edge_rate` so the test is not
   “does net edge win among pools APR already liked?”
2. Computes ranking metrics on window A with the **same Stage 4 formula** Select
   uses for `net_edge_rate`.
3. Scores window B with a pure walk (Learn-owned), **paired sample** for both
   Spearman rhos.
4. Emits a verdict that product policy may use to **flip Select’s default sort**
   and shipped gates (two-stage landing) — not an automatic config rewrite in v1.

So Learn **judges** Select’s ranking idea; it does not silently rewrite
`default.toml` today. The congruence is **human + process**: a green validate
is the named gate before trusting net-edge as default capital ranking.

### 4.4 Select → Learn (without Operate)

Validate is **not** “run screener and save the table.” It is a **second consumer**
of the same Select building blocks:

- Graph hours + swaps  
- `filter_snapshots` / enrichment selection / `apply_swaps_to_pool`  
- `compute_net_edge_rate` / composition  

That reuse is load-bearing: if validate reimplemented a different net-edge
formula, Learn would “support” a Select that does not exist. When you change
Stage 1–4 math in Select, **validate must stay aligned** (same formula, same
unavailable rules).

### 4.5 Operate → Select

Today the arrow is **weak and human-mediated**:

- Operator may re-run the screener after a bad episode and tighten policy
  (`min_tvl`, APR floor, `min_net_edge_rate`, chains).
- Future ambush pre-flight may re-call Select’s **single-pool composition
  attach** at mint time so Operate does not trust a stale table row.

Operate does **not** write into screening policy or Graph caches. Support is
“use Select’s measurement again at decision time,” not “Operate mutates Select.”

### 4.6 Learn → Operate

Today:

- Operator can `learn list` before sizing the next trade (discipline, not automation).
- Validate’s green/red is a **process gate** for whether net-edge ranking is
  allowed to drive capital posture.

Planned:

- Entry blocked or annotated when metrics that justified the open are missing
  (`--allow-missing-metrics` style), so Operate cannot pretend Learn will
  reconstruct intent later.

---

## 5. The loop as a day-in-the-life (congruent operation)

### 5.1 Daily grind (session cadence)

```text
1. SELECT
   apogee screener --chain base --limit 20
   → ranked candidates; note N/A vs real net-edge; note enrichment stderr

2. OPERATE decision
   pool inspect / risk / (future) sellability + side guard
   → mint or strategy with eyes open on missing metrics
   → map pool/tokens from inspect; choose prices and amounts yourself

3. OPERATE lifecycle
   manage / stop / close (ambush expiry is planned — see operate.md §4.9)
   → each successful open/close appends Learn events

4. LEARN review
   apogee learn list --all
   → compare outcome to what Select said; retune policy or posture

5. Back to SELECT with better priors
   edit default.toml or CLI filters; re-screen
```

### 5.2 Ranking-trust cadence (not every session)

`apogee learn validate` is a **heavier Base history job** (dual window, enrichment
cap 100). Use it when you are deciding whether **net-edge ranking** is allowed
to drive capital posture or Select’s default sort — not as a cheap pre-mint
checklist before every open.

```text
apogee learn validate
→ if net edge does not outrank APR, do not treat net-edge sort as capital truth
→ green validate is necessary for the ranking flip, not a full ambush PnL license
```

Skipping the daily grind’s Learn **list** step is easy under excitement; skipping
**validate** forever breaks the “prove ranking before default trust” thesis.

---

## 6. Authority matrix (who may touch what)

| Concern | Select | Operate | Learn |
|---------|:------:|:-------:|:-----:|
| Rank pools from Graph | ✅ | ❌ | ⚪ reuses Select pieces for validate |
| Sign / submit txs | ❌ | ✅ | ❌ |
| Own ledger format | ❌ | ❌ | ✅ |
| Write ledger after trade | ❌ | ✅ hook | ✅ store |
| Invert capital success on ledger fail | ❌ | ❌ forbidden | ❌ forbidden |
| Flip default sort / shipped gates | ⚪ process | ❌ | ⚪ validate evidence |
| Ambush side / sellability guards | ❌ | ✅ planned | ❌ |
| Fake zero for missing markout | ❌ | ❌ | ❌ |

✅ owns or performs · ⚪ consumes / evidences · ❌ must not

Use this table when reviewing PRs: a feature that crosses a ❌ is either in the
wrong layer or needs an explicit new contract documented here.

---

## 7. Cross-cutting infrastructure (not a fourth layer)

These serve all three layers and must not grow into a parallel product stage:

| Piece | Role for the loop |
|-------|-------------------|
| `src/cli/` | One binary; stage-shaped subcommands |
| `src/chains/` | RPC, chain id, providers for screen freshness + Operate |
| `src/api/the_graph/` | Indexed hours/swaps for Select + validate |
| `src/api/okx/` | Operate swaps / (planned) sellability quotes |
| `src/config/`, `.env` | Keys and endpoints — never stage logic |
| `src/contracts/` | Bindings for Operate, not ranking |

If a change is “pure plumbing,” it still belongs in this overview only when it
**changes a handoff** (e.g. Graph pin rules affect both screener and validate).

---

## 8. What exists vs what the loop still expects

Honest snapshot so the living doc does not over-claim:

| Loop piece | State |
|------------|--------|
| Multi-chain Select hours + filters | **Shipped** |
| Base swap enrichment, composition, net edge | **Shipped** |
| Select table/JSON + enrichment notes | **Shipped** |
| Position open/close, strategies, OKX swaps, risk | **Shipped** (Operate) |
| Learn ledger open/close | **Shipped** |
| Learn validate (paired Spearman, dual window) | **Shipped** (Base) |
| Auto flip of Select default sort from validate | **Process / planned**, not auto-applied by validate |
| Select reads ledger to bias ranks | **Not yet** |
| Ambush one-sided mint + side guard | **Planned (Operate)** |
| Sellability quote gate | **Planned (Operate)** |
| Entry metrics on Learn episodes | **Planned** |
| Gas + settlement delta on episodes | **Planned** |

When a planned row ships, move it here and expand the layer page — do not leave
this table stale.

---

## 9. Design principles that keep the layers congruent

1. **Select measures; Operate spends; Learn remembers and proves.**  
   Mixing those verbs is how the codebase becomes unteachable.

2. **Unavailable is a first-class result.**  
   Cap leftovers, non-Base, fetch failures, unscorable markout — all `N/A`,
   never “looks free.”

3. **Capital path outranks bookkeeping.**  
   Ledger and validate failures must not invent reverse-chain semantics.

4. **One formula for net edge.**  
   Screener, attach helpers, and validate Stage 4 must not diverge.

5. **Proof before default trust.**  
   Net edge may be visible early; it becomes **default ranking / capital
   posture** only after Learn’s check (and residual geometry caveats).

6. **Human in the loop is a feature.**  
   No silent “open top pool.” Reliability for full autonomy is out of scope
   until the measurement loop is boringly solid.

7. **Document handoffs when you change them.**  
   This file is the handoff contract for humans.

---

## 10. Where to go next

| If you want to… | Read |
|-----------------|------|
| Run and understand the screener end-to-end | **[select.md](select.md)** |
| Open/manage positions and strategies | **[operate.md](operate.md)** + root README Operate sections |
| Ledger + validate | **[learn.md](learn.md)** |
| Stage placement for code reviews | [`AGENTS.md`](../../AGENTS.md) |
| Full requirements (R1–R19) and ambush plan | [`docs/plans/2026-07-28-007-…`](../plans/2026-07-28-007-feat-flow-edge-table-selection-plan.md) |
| Install / env / command cheat sheet | [Root README](../../README.md) |

---

## 11. Maintenance checklist (for future changes)

When you touch the loop, ask:

- [ ] Does a **handoff** change (Select→Operate, Operate→Learn, Learn→Select)?  
      → Update **this README** §3–4 and the authority matrix.
- [ ] Does a **metric or formula** change (markout, net edge, walk)?  
      → Update **select.md** and **learn.md**; keep validate aligned in code.
- [ ] Does a **CLI** appear/disappear or change meaning?  
      → Layer page + this overview’s tables.
- [ ] Does a **planned row** in §8 ship?  
      → Move it to shipped; remove stale “future” language.
- [ ] Does a **boundary** soften (e.g. Select starts writing)?  
      → Explicit product decision + rewrite soft boundaries — do not sneak it in.

The three layer files and this overview are one system description. Prefer
updating them in the **same PR/commit** as the behavior change.
