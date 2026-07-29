# Learn layer

**Audience:** someone new to Apogee who needs to understand outcome memory and
ranking validation — without reverse-engineering the crate.

**Living doc:** when Learn (ledger or validate) or its handoffs change, update
this page **and** the system overview in [`README.md`](README.md) in the same
change. Read that overview first for how Learn closes the loop with Select and
Operate.

**Status:** Learn has two jobs that must not be confused:

1. **Ledger** — append-only record of successful opens/closes (written by
   Operate hooks).
2. **Validate** — read-only historical check that Select’s **net edge** ranking
   predicts a reference LP outcome better than **gross APR** (no wallet).

| | |
|--|--|
| **CLI** | `apogee learn list`, `apogee learn validate` |
| **Code** | `src/learn/` (`store`, `types`, `validate`) |
| **Ledger path** | `data/trades.jsonl` or `APOGEE_LEARN_PATH` |
| **Depends on (list)** | Local filesystem only |
| **Depends on (validate)** | Base RPC + `THE_GRAPH_API_KEY` (same class of deps as Select) |

---

## 1. What Learn is for

### The problem it answers

Without memory, every screen and every mint is a one-off story. Without proof,
**net edge** is just a clever formula. Learn answers:

> **What did we actually open and close?**  
> **And does net edge beat gross APR as a ranker of later LP-like outcomes on
> history — before we treat it as capital truth?**

That is why Learn sits **after** Operate in the narrative loop but **beside**
Select for validation: the ledger needs capital events; the capital gate needs
Select’s math and Graph history.

### What Learn can do today

| Capability | Notes |
|------------|--------|
| Append open events | Hooked from `PositionManager::open_position` after successful mint |
| Append close events | Hooked from `close_position` (CLI and strategies share this path) |
| List closed / all events | Text or tagged JSON |
| Path override | `APOGEE_LEARN_PATH` |
| Strict mode | `APOGEE_LEARN_STRICT=1` — nonzero exit **after** capital success if write failed |
| Retrospective validate | Base-only; dual window; paired Spearman; edge gates off |

### What Learn deliberately does **not** do

- Open, close, or rebalance positions  
- Reverse or delay capital success when the ledger fails  
- Auto-edit Select’s `default.toml` when validate is green  
- Tax-grade P&L, IL curves, or multi-writer concurrency  
- Treat unscoreable pools as zero outcome (same spirit as Select’s R8)  
- Claim a green validate fully licenses **ambush** geometry (walk ≠ one-sided
  ambush — see §4.6)

---

## 2. Why Learn is split into ledger + validate

```text
  LEDGER                              VALIDATE
  ──────                              ────────
  Needs Operate success               Needs Select formulas + Graph
  Append-only JSONL                   Dual-window Base history
  Operator diary / automation hook    Ranking science / capital gate input
  Never blocks chain                  Never loads wallet
```

Putting both under **Learn** keeps “things that inform future Select/Operate
judgment” together, without making the ledger a chain coordinator or the
validator a position bot.

---

## 3. End-to-end flows

### 3.1 Ledger write path (Operate → Learn)

```mermaid
flowchart TD
  A[Operate: mint or close succeeds] --> B[Build OpenedRecord / ClosedRecord]
  B --> C[record_best_effort]
  C --> D{Write JSONL line}
  D -->|ok| E[LearnWriteOutcome::Recorded]
  D -->|err| F[Log error]
  F --> G{APOGEE_LEARN_STRICT=1?}
  G -->|yes| H[Stash for take_strict_failure]
  G -->|no| I[Capital still Ok]
  H --> I
  E --> I
  I --> J[CLI prints capital success]
  J --> K{Strict failure pending?}
  K -->|yes| L[Exit non-zero after success output]
  K -->|no| M[Exit 0]
```

**Invariant:** the capital `Result` is decided **before** Learn is consulted.
Learn may only add noise (logs) or a **post-success** exit code under STRICT.

### 3.2 List path

```mermaid
flowchart LR
  A[learn list] --> B[LearnStore::from_env_or_default]
  B --> C{--all?}
  C -->|no| D[Closed events only]
  C -->|yes| E[All TradeEvent lines]
  D --> F{--json?}
  E --> F
  F -->|yes| G[Pretty JSON array]
  F -->|no| H[Text lines + path header]
```

### 3.3 Validate path (Learn + Select building blocks)

```mermaid
flowchart TD
  A[learn validate] --> B[Load screening policy]
  B --> C[validation_screening_policy: Base, 48h, edge gates OFF, cap 100]
  C --> D[RPC head + Graph meta + freshness]
  D --> E[Fetch hours covering ranking + scoring]
  E --> F[Aggregate ranking window → junk filter]
  F --> G[Enrich up to VALIDATE_ENRICHMENT_CAP micro-TVL first]
  G --> H[For each target: scoring swaps + walk_reference_position]
  H --> I[Keep only paired: finite net_edge ∧ APR ∧ walk]
  I --> J{sample ≥ VALIDATE_MIN_POOLS 20?}
  J -->|no| K[InsufficientSample — no capital-gate green light]
  J -->|yes| L[Spearman ρ net-edge vs outcome, APR vs outcome]
  L --> M{ne_rho > apr_rho?}
  M -->|yes| N[NetEdgeOutranks]
  M -->|no| O[AprOutranksOrTie]
```

Validate **reuses** Select code (`filter_snapshots`, enrichment selection,
`apply_swaps_to_pool`, Stage 4 net edge). It must not invent a second formula.

---

## 4. Concepts

### 4.1 Trade identity

```text
trade_id = "{chain}:{token_id}"
```

Open and close events for the same NFT share this id. Example: `base:12345`.

### 4.2 Event types (JSONL)

Each line is one JSON object, tagged:

```json
{ "event": "opened", "trade_id": "base:1", "chain": "base", "token_id": "1", ... }
{ "event": "closed", "trade_id": "base:1", "token_id": "1", "collected_amount0": "...", ... }
```

| Field group | Opened | Closed |
|-------------|--------|--------|
| Identity | trade_id, chain, token_id | trade_id, chain, token_id |
| Pool / tokens | pool?, token0, token1, fee_tier? | — |
| Size | liquidity, amount0, amount1, price_lower?, price_upper? | collected_amount0/1 |
| Chain proof | tx_hash | close_tx_hash, swap_tx_hash? |
| Context | source (e.g. `"manual"`) | outcome_note? |
| Time | `at` RFC3339 | `at` RFC3339 |

Amounts are **decimal strings of raw integer quantities** (avoid float ledger
math and chain-type coupling).

### 4.3 Inventory delta snapshot (not P&L)

v1 close outcome is:

- Collected token amounts at close  
- Burn (and optional liquidation swap) hashes  

It is **not**:

- Mark-to-market P&L  
- Impermanent loss  
- Gas accounting  
- Settlement-token balance delta across the whole episode (planned)

Use `outcome_note` for human caveats when numbers are incomplete.

### 4.4 Append-only, single operator

- No rewrite of past lines.  
- No multi-writer locking.  
- Default path `data/trades.jsonl` (gitignored).  
- Override with `APOGEE_LEARN_PATH` for experiments or machines.

### 4.5 STRICT mode

| Env | Behavior |
|-----|----------|
| unset / not `1` | Learn write failure → log only; CLI exit follows capital success |
| `APOGEE_LEARN_STRICT=1` | Same capital success, then CLI can exit non-zero so automation detects missing diary lines |

Use STRICT in scripts that **require** a complete ledger; leave it off for
interactive grind sessions where a disk glitch must not look like a failed mint.

### 4.6 Validation geometry (KTD12)

| Window | Half-open interval | Role |
|--------|-------------------|------|
| Ranking | `[tip−48h, tip−24h)` | Compute net edge + gross APR |
| Scoring | `[tip−24h, tip)` | Walk reference LP → `outcome_score` |

Windows are **adjacent and non-overlapping** by construction.

**Reference walk (summary):**

- Unit liquidity (`1e18` scale) in a **±5%** price range around start spot  
- Start spot = last swap **strictly before** scoring start  
- Range snapped to fee-tier tick spacing  
- `fees_attributed = window_fees × in_range_volume_share`  
- Inventory PnL from geometric amounts → human token1 (decimals-aware) → USD  
- `outcome_score = fees_attributed_usd + inventory_pnl_usd`  
- No scoring swaps / missing start / bad spacing → **unscoreable** (`None`), not zero  

**Paired Spearman sample:** a pool enters the comparison only if it has:

- finite `net_edge_rate`,  
- finite `gross_fee_apr_percent`, and  
- a successful walk  

Both rhos use the **same** `n`. Refuse capital-style verdict below
`VALIDATE_MIN_POOLS` (**20**).

**Validation policy integrity (R12):**

- Junk floors from policy still apply  
- **`min_gross_fee_apr_percent` forced off**  
- **`min_net_edge_rate` forced off**  
- `enrichment_cap = VALIDATE_ENRICHMENT_CAP` (**100**), micro-TVL band first  
- Base only  

Rationale: comparing net edge only among pools the APR floor already liked
attenuates disagreement; dropping negative net edge censors the metric’s
strongest adverse predictions.

**Residual:** walk is a **two-sided continuous ±5% LP**. Planned live posture is
often a **one-sided ambush**. A green `NetEdgeOutranks` is a **necessary** input
for flipping Select’s default ranking / capital gate — **not** a full proof that
ambush PnL matches the walk. Keep that caveat when interpreting verdicts.

### 4.7 Verdicts

| Verdict | Meaning |
|---------|---------|
| `InsufficientSample` | `n < 20` or Spearman undefined (e.g. zero variance) — **do not** green-light |
| `NetEdgeOutranks` | Paired ρ(net edge, outcome) **>** ρ(APR, outcome) |
| `AprOutranksOrTie` | APR wins or ties — keep APR as default trust |

Validate does **not** currently rewrite `configs/screening/default.toml`. The
two-stage landing is a **process** that uses this report as evidence.

### 4.8 Planned episode completeness

| Planned field | Why |
|---------------|-----|
| Net edge + composition at entry | Close the loop on “why we entered” (R18) |
| Settlement balance delta + gas | Realized net without reconstructing chain (R19) |

Until those ship, the ledger is a **lifecycle diary**, not a full research
dataset for ranking.

---

## 5. How to run it

### 5.1 List (no network)

```bash
apogee learn list                 # closed only
apogee learn list --all           # opened + closed
apogee learn list --json
apogee learn list --all --json

# Custom ledger
APOGEE_LEARN_PATH=/tmp/trades.jsonl apogee learn list --all
```

### 5.2 After an Operate session

```bash
apogee position open …    # writes opened on success
apogee position close …   # writes closed on success
apogee learn list --all
```

Strategy closes that go through `PositionManager::close_position` also write
closed events.

### 5.3 Validate (Base history — read-only)

```bash
# Needs Base RPC + THE_GRAPH_API_KEY (and Graph access)
apogee learn validate
apogee learn validate --json
apogee learn validate --policy configs/screening/default.toml
```

**No wallet.** Edge gates in the policy file are **ignored** for candidate
construction; junk floors still apply.

What a healthy text report includes:

- Ranking and scoring window bounds  
- Candidates after junk / enrichment attempted / scoreable count  
- Paired sample size  
- Net-edge and APR Spearman ρ (or n/a if below min sample)  
- Verdict + note that edge gates were disabled  

### 5.4 STRICT automation pattern

```bash
export APOGEE_LEARN_STRICT=1
apogee position open …    # still prints success on mint
# exit code may be non-zero if ledger write failed after success
```

---

## 6. How to test it

### 6.1 Offline unit tests

```bash
cargo test --lib learn::
cargo test --lib cli::commands::learn
cargo clippy --all-targets --all-features -- -D warnings
```

Covered without network:

- Trade id / record builders  
- Store append + list  
- Best-effort / STRICT stash behavior  
- Walk fixtures (in-range fees, out-of-range, partial share, unscoreable)  
- Decimal-aware inventory USD  
- Paired Spearman / min sample / hour lookback coverage  
- `validation_screening_policy` disables edge gates  
- CLI parse for `learn validate`

### 6.2 Live validate smoke

```bash
apogee doctor --chain base
apogee learn validate --json | head -c 3000
```

Expect either a sample-size refusal (honest) or rhos + verdict. Graph cost is
higher than a small screener run (dual window, cap 100).

### 6.3 Ledger integration smoke

Use dust capital on a test wallet: open → close → `learn list --all --json` and
confirm both events share `trade_id`.

---

## 7. Code map

```text
src/learn/
  mod.rs       Stage docs; re-exports
  types.rs     OpenedRecord, ClosedRecord, TradeEvent, trade_id
  store.rs     LearnStore, record_best_effort, STRICT, path env
  validate.rs  Windows, walk, Spearman, validation policy, run_validate

src/dex/uniswap_v3/position_manager.rs
               Calls record_open/close_after_success after capital success

src/cli/commands/learn.rs
               list + validate subcommands
src/cli/commands/chain.rs
               take_strict_failure after position success output
```

**Purity rule:** walk + Spearman + policy transform are unit-tested pure (or
policy-only) paths; `run_validate` is the thin Base runner with Graph/RPC I/O.

---

## 8. Failure modes

| Symptom | Likely cause |
|---------|----------------|
| Empty `learn list` | No successful opens/closes yet, or wrong `APOGEE_LEARN_PATH` / cwd |
| Open on chain, no ledger line | Write failed (permissions, disk); check logs; STRICT for scripts |
| Validate freshness error | Base RPC lag vs Graph; same as Select |
| Always InsufficientSample | Cap/attrition, missing net edge (swap failures), or thin Base set |
| Net edge N/A on many pools in validate | Ranking-window enrich failed or unscorable 30m markout |
| Green validate, bad live ambush | Residual geometry mismatch — expected caveat, not a ledger bug |
| JSON list missing `"event"` | Pretty JSON has spaces: `"event": "closed"` |

---

## 9. Related docs

| Doc | Use |
|-----|-----|
| [System overview](README.md) | Learn↔Select↔Operate contracts |
| [Select](select.md) | Net edge / markout formulas validate reuses |
| [Operate](operate.md) | Who writes ledger events and when |
| Root [README](../../README.md) | Env + command summary |
| Plan `…-007-…` | R9–R12, R18–R19, U5/U10 |

---

## 10. Glossary

| Term | Meaning here |
|------|----------------|
| **Learn** | Ledger + ranking validation stage |
| **trade_id** | `{chain}:{token_id}` |
| **Inventory delta snapshot** | v1 close outcome (collected amounts + txs) |
| **Best-effort record** | Ledger failure does not fail capital |
| **STRICT** | Post-success nonzero exit if ledger failed |
| **Paired sample** | Same pools for net-edge ρ and APR ρ |
| **outcome_score** | Walk fees attributed + inventory PnL USD |
| **NetEdgeOutranks** | Validate verdict favoring net edge on history |
| **Two-stage landing** | APR default until validate-backed flip to net edge |
