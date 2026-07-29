# Select layer

**Audience:** someone new to Apogee who needs to run, read, or extend pool
discovery without reverse-engineering the crate.

**Living doc:** when Select behavior or its handoffs to Operate/Learn change,
update this page **and** the system overview in [`README.md`](README.md) in the
same change. Start there for how the three layers form one loop.

**Status:** Select is **read-only**. It never loads a wallet, never signs, never
opens a position. Its job is to turn indexed Uniswap V3 market data into a
ranked table (or JSON) an operator can act on in **Operate**.

| | |
|--|--|
| **CLI** | `apogee screener` |
| **Code** | `src/screening/` (+ Graph adapter under `src/api/the_graph/`) |
| **Policy** | `configs/screening/default.toml` |
| **Depends on** | HTTP RPC per chain + `THE_GRAPH_API_KEY` |

---

## 1. What Select is for

### The problem it answers

A sub-kilodollar fee harvester cannot “spray and pray” across every Uniswap V3
pool. Fee intensity (gross APR) alone is a trap: many high-APR pools are also
where informed flow extracts from LPs (**toxic flow** / adverse selection).
Select’s product thesis is:

> **Measure whether fees still look good after a short-horizon markout estimate
> of LP-adverse price move — and surface that as a selectable ranking key
> (`net-edge`) while keeping gross APR as the safe default until validation
> proves net edge is better.**

That measurement is **net edge rate**. Gross fee APR remains a column and the
default sort until a passing `apogee learn validate` run says otherwise
(two-stage landing).

### What Select can do today

| Capability | Notes |
|------------|--------|
| Multi-chain discovery | Base, Ethereum, Arbitrum, BNB (not Polygon — no screener Subgraph) |
| Policy-driven junk + edge filters | TOML floors/ceilings; CLI overrides for run knobs |
| Hourly aggregation | Volume, fees, txs, TVL, gross APR over an indexed lookback |
| Swap enrichment (Base v1) | Per-pool swaps under a cost cap → composition + net edge |
| Ranking | `--sort-by apr \| volume \| fees-tvl \| tvl \| net-edge` |
| Table + JSON output | Composition columns; stderr notes for cap / failures |
| CSV export | `--output path.csv` — same columns as the table; stdout unchanged |
| Partial multi-chain success | Healthy chains still rank if some fail |

### What Select deliberately does **not** do

- Open, close, or rebalance positions (that is **Operate**)
- Quote or execute swaps (OKX / swap CLI)
- Write the Learn ledger (Operate hooks Learn after capital success)
- Guarantee profit — metrics are ranking heuristics, not expected LP return
  (they omit IL, LVR, range placement, gas, slippage, taxes)

---

## 2. Why the pipeline is shaped this way

```text
  Cost & noise control          Toxicity estimate              Operator surface
  ─────────────────          ──────────────────              ────────────────
  Subgraph hours (cheap)  →  Base swaps (expensive)  →  Table / JSON + notes
  junk + edge filters        under enrichment_cap
                             micro-TVL band first
```

1. **Hours first** — poolHourDatas are one paginated query per chain; they give
   TVL, volume, fees, txs for every active pool in the lookback.
2. **Filter early** — drop trash and low-pay majors *before* spending Graph
   budget on swaps.
3. **Enrich under a cap** — swap pagination is the expensive path. Only up to
   `enrichment_cap` pools (default 50) get composition metrics; prefer the
   **micro-TVL band** the product actually targets.
4. **Net-edge gate last** — only pools that already have an attached net-edge
   rate can fail `min_net_edge_rate`. Unenriched / non-Base / failed fetches
   pass through as `N/A` (they must not vanish silently).
5. **Sort + limit** — global rank across chains, then `limit`.

---

## 3. End-to-end flow

### Single chain

```mermaid
flowchart TD
  A[Load policy TOML + CLI overrides] --> B[RPC: validate chain id + head]
  B --> C[Graph: subgraph _meta]
  C --> D{Freshness OK vs RPC head?}
  D -->|no| X[Error that chain]
  D -->|yes| E[Fetch poolHourDatas at pinned block]
  E --> F[Aggregate hourly window]
  F --> G[Junk + edge filters]
  G --> H{Chain is Base?}
  H -->|no| I[Skip enrichment; composition N/A]
  H -->|yes| J[Select enrichment targets under cap]
  J --> K[Fetch swaps per pool concurrent batches]
  K --> L[Composition + net_edge_rate]
  I --> M[min_net_edge_rate gate]
  L --> M
  M --> N[Sort by --sort-by]
  N --> O[Apply limit]
  O --> P[Table or JSON + stderr notes]
```

### Multi-chain

```mermaid
flowchart LR
  subgraph per_chain [Each chain independently]
    D1[Discover + enrich]
  end
  D1 --> M[Merge sources + pools]
  M --> S[One global sort]
  S --> L[Global limit]
  L --> Out[Report]
  F[Failed chains] --> Err[errors array / stderr note]
  Err --> Out
```

- Exit is non-zero only when **every** selected chain fails.
- A **single-chain** run still hard-fails on that chain’s error.

---

## 4. Concepts (selection criteria & unique ideas)

### 4.1 Indexed hourly window (not wall-clock rolling)

Lookback is derived from the Subgraph’s **indexed** tip timestamp `T`:

```text
window_end   = floor(T / 3600) × 3600     # start of the current partial hour
window_start = window_end − (N − 1) × 3600
```

So `lookback_hours = 24` means: the incomplete tip hour plus 23 prior complete
hours. It is **not** “last 24 hours of wall clock to the second.”

**Swap enrichment** uses the same hour-aligned **start**, but ends at the
**indexed tip second** (`meta.block_timestamp_unix`), so the open tip hour’s
swaps are not truncated while fees still include that partial hour.

### 4.2 Subgraph freshness

Before trusting hours/swaps, Select:

1. Validates the RPC chain id matches the requested chain.
2. Reads RPC head block.
3. Compares head to Subgraph indexed block.
4. Errors if the Subgraph is **ahead** of RPC, or lag **>** the chain’s
   `max_index_lag_blocks` (per-descriptor constant).

There is **no** “use stale data anyway” fallback.

### 4.3 Junk floors vs edge floors

| Class | Role | Examples in default policy |
|-------|------|----------------------------|
| **Junk** | Drop dead / brand-new / empty pools | `min_tvl_usd`, `min_volume_usd`, `min_pair_age_hours`, `min_transaction_count` |
| **Edge** | Drop low-pay or too-large oceans without a token allowlist | `max_tvl_usd`, `min_gross_fee_apr_percent`, `min_fees_tvl_ratio` |

Non-positive TVL is always dropped. Volume/tx and fee gates are **window totals**
for `lookback_hours` — retune them when you change lookback.

### 4.4 Gross fee APR (diagnostic ranking key)

```text
gross_fee_apr_percent ≈ (fees_usd / tvl_usd) × (24 / lookback_hours) × 365 × 100
```

- **Is:** a crude fee-intensity screen annualized for comparison.
- **Is not:** expected LP return (no IL, LVR, range, gas, taxes).

Default `--sort-by` remains **`apr`** until Learn validation says net edge is a
better ranker (R6 two-stage landing).

### 4.5 Flow composition (swap-level metrics)

After enrichment, each pool may attach `FlowCompositionMetrics`:

| Metric | Idea |
|--------|------|
| **Markout** (5m / 30m / 60m) | After a swap, did price move for or against the LP over the horizon? |
| **Flow imbalance** | \|net directional volume\| / total volume |
| **Origin diversity** | Distinct EOAs, swaps/origin, top-origin volume share |
| **UTC hour buckets** | 30m markout PnL by hour-of-day (diurnal structure) |

Unavailable metrics are **`None` / `N/A`**, never silent zeros (R8).

### 4.6 Markout — the toxicity estimate (unique)

Ticks are log-price. For each swap `s` with post-swap tick `t_s`, USD size
`v_s`, taker direction `d_s` (`+1` tick up, `−1` tick down), and horizon `h`:

```text
# Find a strictly later swap at or before s.timestamp + h → tick t_h
# If none exists inside the window, s is *unscored* for that horizon (not zero)

# Stages 1–3 (per scored swap → pool totals)
markout_ticks(s, h) = -d_s × (t_h − t_s)          # Stage 1
markout_frac(s, h)  = 1.0001 ^ markout_ticks − 1  # Stage 2
markout_pnl_usd(h)  = Σ (v_s × markout_frac)      # Stage 3 (scored only)
```

**Sign convention (important):**

- Positive markout PnL ⇒ price came back toward the LP fill ⇒ **LP gained**
- Negative ⇒ taker stayed right ⇒ **LP lost**

So **Stage 4** (net edge, next section) **adds** markout PnL to fees (a loss is
already negative). Never “fees minus abs(markout)” with a flipped sign.

**Why 30 minutes feeds ranking:** long enough for arb reversion to show, short
enough that most swaps in a 24h window still have a later swap inside the
window for scoring. 5m and 60m stay diagnostics.

**Why “scored swaps only”:** a one-shot print with silence through the horizon
must not rank as “zero toxicity.” Sparse micro-TVL pools would otherwise look
free.

### 4.7 Net edge rate — the ranking key under test (unique)

```text
net_edge_rate = (fees_usd + markout_pnl_usd(30m)) / tvl_usd
```

| Property | Detail |
|----------|--------|
| Units | Dimensionless **window rate**, not APR percent |
| `None` when | No 30m markout, non-positive TVL, non-finite inputs |
| Denominator | **Pool TVL**, not operator size — concentrated positions scale fees and adverse selection together, so TVL keeps pools comparable |
| Sort | `--sort-by net-edge`; defined values sort before `None`, then fees, then pool key |

**Do not read `NET_EDGE` next to `GROSS_APR` as the same scale.** Gross APR is
annualized **percent**; net edge is roughly “fees + 30m markout PnL over this
lookback, as a fraction of TVL.” A tiny positive like `0.0002` means fees only
barely covered estimated toxic flow on that window — not “0.02% APR.” Compare
pools **within** net-edge (or look at fees vs markout components), not by
eyeballing net-edge as if it were APR.

**Post-enrichment gate** (`min_net_edge_rate`, shipped `0.0`):

- Only **finite attached** rates are compared to the floor.
- `None` **passes** — unenriched, non-Base, fetch failure, or unscorable 30m
  must not be wiped by the gate.

### 4.8 Enrichment cap & micro-TVL band (unique cost control)

Swap history is expensive. After junk/edge filters:

1. Prefer pools with TVL in **`[$20k, $500k]`** (inclusive), sorted by window
   volume descending (then pool key).
2. Fill remaining seats with **out-of-band** pools by volume.
3. Take at most **`enrichment_cap`** (default **50**).
4. Cap leftovers keep composition / net edge **unavailable** (`N/A`).
5. Concurrent fetches run in batches of **`ENRICHMENT_CONCURRENCY` (8)**.
6. **Base only** in v1 — other chains skip enrichment entirely
   (`skipped_non_base` on stderr notes).

**Shipped junk floor vs band:** default `min_tvl_usd = 50_000` runs **before**
enrichment, so under shipped policy the live enrichment preference band is
effectively **`[$50k, $500k]`**. The $20k lower bound only matters after you
lower the junk TVL floor.

**Why band-first, not APR-first for the cap:** ordering by APR would put the
cost budget on the toxicity axis the product is trying to *measure*, starving
the micro-TVL universe it cares about.

### 4.9 Multi-chain merge semantics

- Per-chain discovery → merge pools → **one** sort → **one** global limit.
- `--chain` **replaces** the policy chain list for that run (does not append).
- Failed chains populate `errors` in JSON and a stderr note in table mode.

### 4.10 Unavailable vs zero (R8)

Anything that cannot be computed is **unavailable**:

| Situation | Surface |
|-----------|---------|
| Past enrichment cap | `N/A` columns; stderr “enrichment cap” |
| Non-Base chain | `N/A`; stderr “non-Base … skipped” |
| Swap fetch failed | `N/A` for that pool; stderr fetch-failure count |
| No scored 30m swaps | `net_edge_rate` None |

Never invent a neutral zero markout that would rank dormant pools as free edge.

---

## 5. How to run it (live)

### 5.1 Prerequisites

```bash
# From repo root
cp .env.example .env   # if you have not already
```

Minimum env for Select:

| Variable | Purpose |
|----------|---------|
| `THE_GRAPH_API_KEY` | Graph Network gateway |
| `BASE_HTTP_RPC_URL` | (and/or ETH / ARB / BNB) for each chain you screen |
| Optional `*_UNISWAP_V3_SUBGRAPH_ID` | Override compiled Subgraph ids |

No wallet / keystore / OKX keys are required for the screener.

```bash
cargo build
# or: make reinstall
```

### 5.2 Commands

```bash
# Policy defaults (chains, lookback, limit, filters)
apogee screener

# Explicit policy path (path is relative to cwd)
apogee screener --policy configs/screening/default.toml

# Override chains only (replaces policy list)
apogee screener --chain base

# Smaller table, JSON, sort by net edge
apogee screener --chain base --limit 20 --sort-by net-edge --json

# Spreadsheet-friendly CSV (stdout still prints the table)
apogee screener --chain base --limit 50 --output pools.csv

# Multi-chain
apogee screener --chain base --chain ethereum --limit 30
```

### 5.3 Reading the table

Stdout (TSV-ish columns) includes roughly:

```text
CHAIN  POOL  PAIR  FEE  TVL_USD  VOLUME_USD  FEES_USD  TXS
VOL/TVL  FEES/TVL  GROSS_APR  NET_EDGE  MARKOUT_30M  IMBALANCE  ORIGINS  INDEXED_BLOCK
```

Stderr (for piping purity of stdout):

```text
pools: N
note: … enrichment cap … ; … non-Base … ; … fetch failure(s) …
```

**JSON** (`--json`): full `PoolDiscoveryReport` — `sources[]`, `pools[]`,
optional `errors[]`, optional `enrichment` summary. Cap/failure notes still go
to **stderr**.

**CSV** (`--output PATH`): flat pool rows only (not the full report graph).
Same column set as the table header. Creates parent directories if needed.
Stderr prints `wrote: PATH` after a successful write.

### 5.4 Policy knobs (operator mental model)

File: `configs/screening/default.toml`

```toml
[run]
chains = ["base", "ethereum", "bnb"]
lookback_hours = 24    # 1–168
limit = 500            # 1–500

[filters]
enrichment_cap = 50
min_tvl_usd = 50000.0
max_tvl_usd = 10000000.0
min_volume_usd = 10000.0
min_pair_age_hours = 24.0
min_transaction_count = 25
min_gross_fee_apr_percent = 50.0   # kept pre-validation
min_net_edge_rate = 0.0            # post-enrichment; omit key to disable
```

CLI only overrides when flags are passed: `--chain`, `--lookback-hours`,
`--limit`, `--policy`, `--sort-by`, `--json`, `--output`.

### 5.5 Sanity-check a row on-chain

```bash
apogee pool inspect --chain base --pool-address 0x…
```

Token addresses and fee tier should match. Tick / TVL may differ slightly:
inspect is **RPC head**; screener is pinned to the Subgraph **indexed** block.

---

## 6. How to test it (without burning Graph quota)

### 6.1 Offline unit tests (default CI)

```bash
cargo test --lib screening::
cargo test --lib cli::commands::screener
cargo clippy --all-targets --all-features -- -D warnings
```

These cover aggregation windows, filters, markout/net-edge math, enrichment
selection, concurrent batching stubs, CLI parsing — **no live RPC or Graph**.

### 6.2 Live smoke (needs credentials)

```bash
# Cheap Base-only smoke
apogee screener --chain base --limit 10

# Confirm composition columns populate on Base
apogee screener --chain base --limit 10 --sort-by net-edge

# JSON shape for tooling
apogee screener --chain base --limit 5 --json | head -c 2000

# Multi-chain partial failure behavior (if one RPC is down)
apogee screener --chain base --chain ethereum --limit 10
```

What “healthy” looks like:

- Exit 0 with at least one chain succeeding.
- Base rows often show numeric `NET_EDGE` / `MARKOUT_30M` under the cap.
- Non-Base rows show `N/A` for composition; stderr may note non-Base skip.
- If the cap bites, stderr mentions enrichment cap.

### 6.3 Ranking validation (Learn, Base history)

Select’s net-edge story is judged offline by Learn:

```bash
apogee learn validate
apogee learn validate --json
```

See [Learn layer](learn.md). Edge gates are forced **off** for that run so the
comparison is not biased by shipped APR/net-edge floors.

---

## 7. Code map (where to change what)

```text
src/screening/
  policy.rs      TOML load, validation, MICRO_TVL_BAND_*, ENRICHMENT_CONCURRENCY
  filter.rs      junk/edge passes_policy; passes_min_net_edge (post-enrich)
  metrics.rs     aggregate hours, gross APR, net_edge_rate, sort_pool_snapshots
  flow.rs        pure markout / imbalance / origins / hour buckets
  enrichment.rs  target selection, concurrent Base swap attach
  service.rs     discover pipeline, freshness, multi-chain merge helpers
  types.rs       snapshots, composition types, EnrichmentSummary, report

src/api/the_graph/uniswap_v3/
  fetch.rs / swaps.rs / window.rs / descriptor.rs
                 Graph queries, pagination, hourly window, lag constants

src/cli/commands/screener.rs
                 CLI, multi-chain accumulate, table/JSON, stderr notes

configs/screening/default.toml
                 Shipped operator defaults
```

**Purity rule:** `flow.rs` and most of `metrics.rs` are pure and unit-tested.
I/O and chain branching stay in the Graph adapter + `service.rs` + CLI.

---

## 8. Worked example (reading a result)

Suppose Base returns (fabricated numbers):

```text
base  0xabc…  MEME/USDC  1%  TVL=80_000  FEES=40  GROSS_APR=180  NET_EDGE=0.0002  MARKOUT_30M=-24
base  0xdef…  STABLE/USDC 0.05% TVL=5e6  FEES=200 GROSS_APR=3    NET_EDGE=N/A
```

How to think about it:

1. **MEME/USDC** survived junk floors and was enriched (micro-TVL band). Fees 40
   with markout −24 → net edge \((40 + (−24)) / 80000 = 0.0002\). That is a
   **window fraction of TVL**, not APR: positive but thin — fees only barely
   cover estimated toxic flow on the 30m horizon. Do not rank it against the
   180 `GROSS_APR` column as if both were percents.
2. **STABLE/USDC** may fail edge floors (low APR) or sit past the enrichment
   cap / outside Base rules — `NET_EDGE` unavailable means **do not** treat it
   as “zero toxicity.”
3. Default sort by **APR** would put MEME first; `--sort-by net-edge` ranks
   defined net edges first, then falls back to fees.

---

## 9. Failure modes operators hit

| Symptom | Likely cause |
|---------|----------------|
| Empty table | Filters too tight for lookback; lower APR floor or volume floors |
| All `NET_EDGE` = N/A | Non-Base only run, or enrichment cap 0, or all Base swap fetches failed |
| `subgraph not found: no allocations` (BNB) | Community Subgraph; set `BNB_UNISWAP_V3_SUBGRAPH_ID` or drop `bnb` |
| Freshness error | RPC lagging or Graph far behind; check RPC URL / Graph status |
| Only some chains in multi-chain | Partial failure; read stderr / JSON `errors` |

---

## 10. Related docs

| Doc | Use |
|-----|-----|
| [System overview](README.md) | How Select fits Operate and Learn |
| [Operate](operate.md) | Capital path after you pick a pool |
| [Learn](learn.md) | Ledger + `learn validate` |
| Root [README.md](../../README.md) | Operator quickstart |
| `AGENTS.md` | Contributor stage vocabulary |
| `docs/plans/2026-07-28-007-feat-flow-edge-table-selection-plan.md` | Full product contract (R1–R19, KTDs, U1–U10) |

---

## 11. Glossary

| Term | Meaning here |
|------|----------------|
| **Select** | Read-only pool ranking/filter stage |
| **Gross APR** | Annualized fees/TVL heuristic |
| **Markout** | Short-horizon post-swap price move vs LP-friendly sign |
| **Net edge rate** | `(fees + 30m markout PnL) / TVL` |
| **Enrichment** | Fetching swaps + attaching composition |
| **Micro-TVL band** | $20k–$500k TVL preferred for enrichment |
| **R8** | Unavailable metrics stay unavailable, never fake zero |
| **Two-stage landing** | APR default until validate flips net-edge default |
