# Operate layer

**Audience:** someone new to Apogee who needs to put capital on Uniswap V3,
manage it, and exit — without reverse-engineering the crate.

**Living doc:** when Operate behavior or its handoffs (← Select, → Learn)
change, update this page **and** the system overview in [`README.md`](README.md)
in the same change. Read that overview first for how the three layers form one
loop.

**Status:** Operate is the **only layer that spends capital**. It loads a
keystore, signs transactions, and waits for receipts. Select never does this;
Learn never does this.

| | |
|--|--|
| **CLI** | `apogee position …`, `apogee strategy …`, `apogee swap …`, `apogee risk`, `apogee pool inspect`, `apogee doctor` |
| **Code** | `src/dex/uniswap_v3/` (+ OKX under `src/api/okx/`, risk under `src/utils/`) |
| **Depends on** | HTTP RPC per chain, keystore + password, wallet balances; OKX credentials for swaps/liquidation |
| **Chains** | Ethereum, Base, Arbitrum, Polygon, BNB (positions/swaps — wider than Select’s screener set) |

---

## 1. What Operate is for

### The problem it answers

Select can only **point** at pools. Money moves when someone mints a
concentrated-liquidity NFT, collects fees, rebalances, swaps inventory, and
burns the empty position. Operate is that capital path — built for a
**hands-on operator** at sub‑$1k size, not an unattended autonomous fund.

Product posture (including planned ambush work):

> **Spend as little as possible on entry friction, enforce hard guards before
> irreversible mints, manage exits with explicit strategies, and always leave a
> Learn trail after success — without ever undoing a confirmed on-chain result
> because bookkeeping failed.**

### What Operate can do today

| Capability | Command / surface |
|------------|-------------------|
| Inspect pool state (RPC head) | `apogee pool inspect` |
| Pre-trade downside sketch (offline) | `apogee risk` |
| Open NFT position | `apogee position open` |
| Estimate uncollected fees | `apogee position fees` |
| Collect fees (+ swap volatile → settlement; no decrease/burn) | `apogee position collect` |
| Full close (decrease → collect → optional swap → burn) | `apogee position close` |
| Burn empty NFT | `apogee position burn` |
| Exact / whole-balance swaps via OKX | `apogee swap exact`, `all-to-settlement` |
| Time-limited exit strategy | `apogee strategy static-active` |
| Depth-gated rebound exit | `apogee strategy static-inactive` |
| Range-following rebalance | `apogee strategy dynamic` |
| RPC health check | `apogee doctor` |
| Learn hooks on open/close | Automatic after successful manager open/close |

### What Operate deliberately does **not** do

- Rank the universe of pools (that is **Select**)
- Own ledger format or rewrite history (that is **Learn**)
- Reverse or hide a confirmed mint/close if the ledger write fails
- Auto-open the top screener row (human chooses the pool)
- Tax-grade P&L, IL accounting, or multi-operator coordination
- Ambush one-sided guards / sellability veto (planned — see §4.9)

---

## 2. Why the capital path is shaped this way

```text
  Decide          Guard                Commit              Remember
  ──────          ─────                ──────              ────────
  Select table    risk / balances      mint / swap /       Learn JSONL
  + pool inspect  + slippage mins      decrease/collect    (best-effort)
  + operator      + pair rules         + receipt wait
```

1. **Human selection** — screener (or any known pool) → inspect → operator
   judgment. No silent automation from rank to mint.
2. **Local guards before gas** — price range validity, tick snap, balances,
   slippage minima, reference/volatile pair rules on close.
3. **Confirmed receipts** — after a tx hash exists, wait for that tx; do not
   blindly resubmit the same submission.
4. **Non-atomic multi-step closes** — decrease, collect, swap, burn are
   sequential; a mid-sequence failure can leave assets in the wallet. Design
   assumes the operator can finish by hand if needed.
5. **Learn after success only** — open/close hooks fire when the chain path
   succeeded; ledger failure is loud but non-fatal to capital.

---

## 3. End-to-end flows

### 3.1 Open a position

```mermaid
flowchart TD
  A[Operator: pool from screener or known address] --> B[pool inspect optional]
  B --> C[position open params]
  C --> D{price_lower < price_upper?}
  D -->|no| X[bail]
  D -->|yes| E[Read pool + decimals + balances]
  E --> F[Snap prices to tick spacing]
  F --> G{tick_lower < tick_upper after snap?}
  G -->|no| X
  G -->|yes| H[Approve NFPM + mint]
  H --> I[Wait IncreaseLiquidity receipt]
  I --> J[Learn: record Opened best-effort]
  J --> K[Return token_id / amounts / tx]
```

### 3.2 Close a position

```mermaid
flowchart TD
  A[position close / strategy close] --> B[Read NFT position]
  B --> C{At least one configured reference asset?}
  C -->|no| X[bail — no reference asset]
  C -->|yes| D[Decrease all liquidity]
  D --> E[Collect tokens]
  E --> F{Volatile side present?}
  F -->|yes| G[Swap collected volatile → settlement via OKX]
  F -->|no ref/ref| H[Skip liquidation swap]
  G --> I[Burn empty NFT]
  H --> I
  I --> J[Learn: record Closed best-effort]
  J --> K[Return CloseOutcome]
```

Settlement token is **USDC** on most chains and **USDT** on BNB. **Reference
assets** include the chain’s settlement/stable tokens **and often WETH / native
wrappers** (see chain metadata `reference_assets`) — not “stables only.”
Reference/reference pairs (both tokens in that set) **skip** liquidation;
pairs with **no** configured reference asset are rejected **before** liquidity
is removed. Strategies still require **exactly one volatile** (non-reference)
side for stop/profit geometry.

### 3.3 Strategy runner (shared rules)

```mermaid
stateDiagram-v2
  [*] --> Validate: NFT + pool match
  Validate --> Poll: every ~3 min
  Poll --> Decide: pure decision fn
  Decide --> Poll: wait
  Decide --> Close: stop / profit / duration / rebound
  Decide --> Rebalance: dynamic only
  Close --> [*]: decrease collect swap burn + Learn
  Rebalance --> Poll: new NFT in memory
  Poll --> [*]: Ctrl-C without close
```

Shared operational rules (from `strategies/mod.rs`):

- Prices/ticks use Uniswap **token1-per-token0**.
- Exactly **one** asset must be the chain’s configured **reference** (stable);
  the other is **volatile**.
- Reads use bounded retries; **writes do not** blindly resubmit.
- `Ctrl-C` stops monitoring **without** closing the NFT.
- Process restart resets timers / in-memory thresholds (static-active tightening
  is not on-chain).

---

## 4. Concepts (Operate-specific)

### 4.1 Human prices vs ticks

Operators pass **human-readable token1-per-token0** prices (`--price-lower`,
`--price-upper`, strategy stop/profit prices). Operate converts with token
decimals and snaps to pool **tick spacing**. If snap collapses the range
(`tick_lower >= tick_upper`), the open fails before mint.

### 4.2 Desired amounts vs minima

- `--amount0-desired` / `--amount1-desired`: decimal **token units** (human).
- `--amount0-min` / `--amount1-min`: raw base units; **`0` means derive from
  slippage** (`APOGEE_SLIPPAGE_PERCENT`, default band 0.01–5.00%).

### 4.3 Reference vs volatile (pair classification)

Close and strategies classify each token against the chain’s
`reference_assets` list (settlement stables **plus** WETH/native on most
chains — not “stables only”).

| Role | Meaning |
|------|---------|
| **Reference** | Token in `reference_assets` for that chain |
| **Volatile** | The non-reference side (if exactly one side is non-reference) |

- **Close:** fails only when **neither** token is a reference. Both-reference
  pairs close and **skip** the OKX liquidation step.
- **Strategies:** require **exactly one volatile** so stop/profit tick geometry
  is defined (inverted when volatile is token1, because quotes are always
  token1/token0).

### 4.4 Close is not a single transaction

`close_position` is a **pipeline**:

1. Decrease liquidity to zero  
2. Collect  
3. Swap only the **collected volatile** amount to settlement (OKX)  
4. Burn NFT  
5. Learn `Closed` event  

If step 3 or 4 fails after 1–2, tokens may sit in the wallet — **not** rolled
back on-chain. Treat incomplete closes as operator recovery work.

### 4.5 Swap safety (OKX path)

- Calldata, sender, target, chain, and native value are validated before send.
- Once a **transaction hash exists**, Apogee waits for **that** hash and does
  **not** retry the same submission.
- Swap amounts on `swap exact` are **raw base units**.
- Native token uses OKX sentinel `0xEeeeeEeeeEeEeeEeEeEeeEEEeeeeEeeeeeeeEEeE`.

### 4.6 Three strategies (when to use which)

All three strategies require an **already-minted** NFT (`--token-id`) and a
matching pool. They manage/exit **after** `position open` — they are not
alternate mint commands.

| When (after mint) | Strategy | Key behavior |
|-------------------|----------|--------------|
| Already in-range harvest | **static-active** | Time-boxed exit; at half life, tighten stop **or** profit to midpoint (in-memory only); never remints |
| Out-of-range / wait for adverse fill then rebound | **static-inactive** | Idle until adverse cross; 25% tick-space penetration enables rebound exit; stop always live once active |
| Chase favorable expansion | **dynamic** | Close on adverse boundary; on favorable boundary, collect → half-swap → mint **same width** new NFT; excludes unrelated wallet balances |

Poll interval: **`STRATEGY_POLL_INTERVAL`** (documented as every three minutes in
the root README). Latency can execute past a price/time threshold.

### 4.7 Offline risk

`apogee risk` is pure math: initial size, entry, stop, upper — **no RPC, no
wallet**. Use it before open to sketch downside; it does not bind on-chain
behavior.

### 4.8 Learn handoff (capital wins)

```text
mint/close succeeds on chain
        │
        ▼
record_open_after_success / record_close_after_success
        │
        ├─ OK  → ledger line appended
        └─ ERR → log error; capital Result still Ok
                 if APOGEE_LEARN_STRICT=1 → CLI may exit non-zero AFTER printing success
```

Hooks live on **`PositionManager`** so strategy closes inherit the same Learn
behavior as CLI closes.

### 4.9 Planned: ambush posture (not shipped as default path yet)

Product plan (ambush entry arc) adds:

- One-sided range entirely off spot as default entry  
- Side guard after tick snap (reject straddle when side declared)  
- Sellability quote gate (OKX quote-only, no approve/send)  
- Expiry if never filled; handoff to exit management if penetrated  

Until those land, opens are **two-sided range mints** with operator-chosen
prices. Do not assume ambush guards exist in current code.

---

## 5. How to run it (live)

### 5.1 Prerequisites

```bash
cp .env.example .env
# RPC for the chain you will use
# BASE_HTTP_RPC_URL=...

# Wallet
# APOGEE_KEYSTORE_NAME=apogee
# BANANA=...                      # keystore password (prefer interactive entry)
# APOGEE_WALLET_ADDRESS=0x...     # optional assertion
# APOGEE_SLIPPAGE_PERCENT=0.5

# For swaps / close liquidation
# OKX_API_KEY= OKX_SECRET_KEY= OKX_API_PASSPHRASE= OKX_PROJECT_ID=
```

```bash
apogee keystore create apogee   # if needed
apogee doctor --chain base
cargo build   # or make reinstall
```

**Warning:** Operate submits **irreversible** transactions. Verify chain, pool,
tokens, amounts, and slippage with a small wallet first.

### 5.2 Typical path from Select

Select’s table is **not** a mint form. Map identity from Select/inspect; choose
range and size yourself (token1-per-token0 prices, human token amounts):

| Source | Open flag |
|--------|-----------|
| Screener `POOL` | `--pool-address` |
| Inspect / pair (token addresses) | `--token0`, `--token1` |
| Your range decision around inspect spot | `--price-lower`, `--price-upper` |
| Your size decision | `--amount0-desired`, `--amount1-desired` |

```bash
# 1) Discover (Select — no wallet)
apogee screener --chain base --limit 20 --sort-by net-edge
# copy POOL; note NET_EDGE vs N/A (do not invent “safe” from missing composition)

# 2) Confirm live pool state (Operate read)
apogee pool inspect --chain base --pool-address 0x…
# confirm token0/token1/fee match; note spot for range choice

# 3) Optional offline risk sketch
apogee risk --initial-size 100 --entry-price 0.05 \
  --stop-price 0.03 --upper-price 0.07

# 4) Open
apogee position open --chain base \
  --token0 0x... --token1 0x... --pool-address 0x... \
  --price-lower 0.04 --price-upper 0.06 \
  --amount0-desired 1000 --amount1-desired 50

# 5) Manage
apogee position fees --chain base --token-id 12345
apogee strategy static-active --chain base \
  --token-id 12345 --pool-address 0x... --max-duration-minutes 2880

# 6) Exit
apogee position close --chain base --token-id 12345

# 7) Remember (Learn)
apogee learn list --all
```

### 5.3 Swaps only

```bash
apogee swap exact --chain base \
  --from-token 0x... --to-token 0x... --amount 1000000

apogee swap all-to-settlement --chain base --from-token 0x...
```

### 5.4 Strategy cheat sheet

```bash
# Time box + halfway tighten
apogee strategy static-active --chain base \
  --token-id 12345 --pool-address 0x... \
  --max-duration-minutes 2880 \
  [--stop-loss-price …] [--profit-taker-price …]

# Out-of-range / rebound (25% penetration gate)
apogee strategy static-inactive --chain base \
  --token-id 12345 --pool-address 0x... \
  [--stop-loss-price …] [--profit-taker-price …]

# Follow favorable expansion
apogee strategy dynamic --chain base \
  --token-id 12345 --pool-address 0x...
```

Omit stop/profit prices to derive from the NFT’s range boundaries (with the
volatile-side inversion described above).

---

## 6. How to test it

### 6.1 Offline (default CI)

```bash
cargo test --lib dex::
cargo test --lib utils::
cargo test --lib api::okx::   # signing/helpers; no live OKX required in unit tests
cargo clippy --all-targets --all-features -- -D warnings
```

Strategy modules keep **pure decision functions** separate from async runners so
boundary behavior can be unit-tested without RPC or funded wallets.

### 6.2 Live smoke (funded wallet — use dust sizes)

```bash
apogee doctor --chain base
apogee pool inspect --chain base --pool-address 0x…

# Only with capital you accept losing:
# apogee position open …   # dust amounts
# apogee position fees --token-id …
# apogee position close --token-id …
# apogee learn list --all  # confirm Opened/Closed lines
```

Never put mainnet keys in CI. Live Operate tests are **manual** and
environment-specific.

### 6.3 Learn coupling check

After a successful open then close:

```bash
apogee learn list --all --json
```

Expect `event: opened` and `event: closed` sharing `trade_id` =
`{chain}:{token_id}`. If the chain succeeded but no line appears, check disk
permissions / `APOGEE_LEARN_PATH` and stderr for learn errors.

---

## 7. Code map

```text
src/dex/uniswap_v3/
  position_manager.rs   open/close/collect/burn; Learn hooks after success
  reader.rs             pool + NFT reads
  pricing.rs            pricing helpers
  types.rs              OpenPositionParams, outcomes
  strategies/
    mod.rs              shared rules
    static_active.rs    time-limited + halfway tighten
    static_inactive.rs  depth-gated rebound
    dynamic.rs          same-width remint on favorable expansion

src/api/okx/            swap / liquidation routing
src/utils/
  helpers.rs            stop/rebalance tick helpers, asset pair
  tick_math.rs          price ↔ tick, snap
  calculate_risk.rs     offline risk
  constants.rs          poll interval, etc.

src/cli/commands/chain.rs   position / strategy / swap / pool / doctor CLI
src/cli/commands/risk.rs    risk CLI
```

**Purity rule:** strategy **decision** logic is unit-testable without chain I/O;
runners own polling, retries, and multi-tx sequences.

---

## 8. Failure modes operators hit

| Symptom | Likely cause |
|---------|----------------|
| Lower price must be &lt; upper | Params inverted or equal |
| Range collapses after snap | Prices too tight for tick spacing |
| Balance / allowance errors | Underfunded wallet or missing approve path |
| Pair classification failed | Two stables, two volatiles, or missing reference config |
| Close stuck mid-pipeline | Non-atomic steps; finish collect/swap/burn manually |
| OKX validation failed | Calldata/sender/chain mismatch; credentials wrong |
| Strategy never fires | Volatile side / tick direction misunderstanding; poll latency |
| Ctrl-C left NFT open | By design — close explicitly |
| Learn missing after success | Write failed; capital still real — check path/STRICT |

---

## 9. Related docs

| Doc | Use |
|-----|-----|
| [System overview](README.md) | Operate in the fee-harvest loop |
| [Select](select.md) | How candidates are ranked before capital |
| [Learn](learn.md) | Ledger + validate after (and without) capital |
| Root [README](../../README.md) | Install, env, command cheat sheet |
| `AGENTS.md` | Stage placement for contributors |
| Plan `…-007-feat-flow-edge-…` | Ambush / sellability / episode metrics (U6–U10) |

---

## 10. Glossary

| Term | Meaning here |
|------|----------------|
| **Operate** | Capital path: mint, manage, swap, close |
| **NFPM** | Nonfungible Position Manager (Uniswap V3) |
| **Reference asset** | Configured stable / settlement side of a pair |
| **Volatile asset** | Non-reference token strategies track |
| **Settlement token** | Close liquidation target (USDC; USDT on BNB) |
| **static-active** | Time-boxed exit + halfway tighten |
| **static-inactive** | 25% penetration then rebound exit |
| **dynamic** | Remint same width on favorable expansion |
| **Best-effort Learn** | Ledger write must not fail the capital Result |
