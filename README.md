# Apogee

Apogee is a Rust CLI for inspecting Uniswap V3 pools, managing concentrated-liquidity NFT positions, liquidating inventory through the OKX DEX API, running automated position strategies, and (read-only) discovering Uniswap V3 pools via The Graph on Base, Ethereum, Arbitrum, and BNB. Supported networks for positions and swaps: Ethereum mainnet, Base, Arbitrum, Polygon, and BNB Chain.

> Apogee submits irreversible on-chain transactions for position, swap, and strategy commands. Verify chain, pool, token, amount, and slippage settings with a small wallet before using meaningful capital. Pool discovery is read-only and does not submit transactions.

## Product stages

Apogee’s fee-harvest product is a closed loop of three stages:

| Stage | Role | Commands (examples) |
|-------|------|---------------------|
| **Select** | Rank and filter pools worth considering (read-only screen; later research/scoring stays here) | `apogee screener` |
| **Operate** | Open, size/risk, manage/monitor, and close positions and strategies | `apogee position …`, `apogee strategy …`, `apogee risk …`, swaps |
| **Learn** | Record open/close outcomes for later comparison; retrospective net-edge validation | `apogee learn list`, `apogee learn validate` |

**Loop:** Select surfaces candidates → Operate runs the position → Learn records the outcome → (later) Learn may bias Select.

**Layer docs for newcomers:** [`docs/layers/`](docs/layers/) — start with the [system overview](docs/layers/README.md) (how Select, Operate, and Learn interact), then the full layer guides: [Select](docs/layers/select.md), [Operate](docs/layers/operate.md), [Learn](docs/layers/learn.md). These docs are **living**: update them when layer behavior or handoffs change.

Agent and contributor layout guidance lives in [`AGENTS.md`](AGENTS.md) (stage map and soft boundaries). Code is not required to live under folders named Select/Operate/Learn; Uniswap V3 Operate logic stays under `src/dex/uniswap_v3/` as the protocol adapter.

## Capabilities

- **Select:** Discover and rank Uniswap V3 pools on Base, Ethereum, Arbitrum, and BNB from indexed Subgraph data (`apogee screener`, TOML policy filters).
- **Operate:** Inspect pool price, fee tier, liquidity, and tick spacing; open, collect, close, and burn Uniswap V3 positions; estimate uncollected fees and pre-trade downside risk; route exact or whole-balance swaps through OKX; run static-active, static-inactive, and dynamic strategies.
- **Learn:** Record position open/close outcomes to a local trade ledger (`apogee learn list`); retrospective net-edge validation (`apogee learn validate`).
- Create and manage encrypted Alloy keystores.

## Install

Rust 1.95 is pinned in `rust-toolchain.toml` for a reproducible Alloy 2 toolchain.

```bash
cp .env.example .env
cargo build --release
./target/release/apogee --help

# Optional system-wide install
make reinstall
```

## Configuration

Apogee reads `./.env` by default. Pass `--config path/to/file.env` to load another file. Configuration is lazy: `risk`, `--help`, keystore commands, and pool inspection do not load signing, OKX, or The Graph credentials unless needed. `screener` loads The Graph settings only when that command runs.

Required RPC variables (per chain you use):

```text
ARBITRUM_HTTP_RPC_URL
BASE_HTTP_RPC_URL
BNB_HTTP_RPC_URL
ETHEREUM_HTTP_RPC_URL
POLYGON_HTTP_RPC_URL
```

Transaction commands use:

```text
APOGEE_KEYSTORE_NAME=apogee
BANANA=...                        # keystore password
APOGEE_WALLET_ADDRESS=0x...     # optional signer-address assertion
APOGEE_SLIPPAGE_PERCENT=0.5     # 0.5%, valid range 0.01-5.00
```

Swaps and liquidation workflows additionally require `OKX_API_KEY`, `OKX_SECRET_KEY`, `OKX_API_PASSPHRASE`, and `OKX_PROJECT_ID`. `OKX_BASE_URL` defaults to `https://web3.okx.com/api/v6/`.

Pool discovery (`screener`) additionally requires:

```text
THE_GRAPH_API_KEY=
THE_GRAPH_GATEWAY_URL=https://gateway.thegraph.com/api/subgraphs/id/
# Optional overrides of compiled Uniswap V3 subgraph ids
BASE_UNISWAP_V3_SUBGRAPH_ID=
ETHEREUM_UNISWAP_V3_SUBGRAPH_ID=
ARBITRUM_UNISWAP_V3_SUBGRAPH_ID=
BNB_UNISWAP_V3_SUBGRAPH_ID=
```

The API key is sent only as `Authorization: Bearer …`. Do not embed it in the gateway URL.

Junk-filter thresholds live in a TOML policy file (default `configs/screening/default.toml`), not CLI flags. Pass `--policy /absolute/path.toml` when the binary is not run from the repo root.

Never commit `.env`, keystore files, private keys, or API credentials.

## Command Overview

All chain-dependent commands accept `--chain ethereum|base|arbitrum|polygon|bnb`.

```bash
# Validate configured RPC endpoints
apogee doctor
apogee doctor --chain base

# Inspect a pool without loading a wallet
apogee pool inspect --chain base --pool-address 0x...

# Pure risk calculation; no chain or credentials required
apogee risk \
  --initial-size 100 \
  --entry-price 0.05 \
  --stop-price 0.03 \
  --upper-price 0.07

# Rank Uniswap V3 pools (read-only; needs RPC per chain + The Graph API key)
apogee screener
apogee screener --chain ethereum --chain arbitrum --limit 20
apogee screener --policy configs/screening/default.toml --json
```

### Select — pool discovery (screener)

`apogee screener` is the **Select** stage: a **read-only** market screen over Uniswap V3 hourly Subgraph data (formerly `apogee research pools`). It does not open positions, recommend trades, or load a wallet.

**One policy file owns session defaults.** Edit `configs/screening/default.toml` for chains, lookback, limit, and junk filters. CLI flags override only when you pass them.

```bash
apogee screener                                          # all defaults from policy file
apogee screener --policy configs/screening/default.toml  # same, explicit path
apogee screener --chain ethereum --chain arbitrum        # override chains only
apogee screener --limit 20 --lookback-hours 12 --json    # override run knobs
apogee screener --sort-by volume                         # rank by window volume (default: apr)
apogee screener --chain base --limit 50 --output pools.csv   # CSV for spreadsheets
```

`--sort-by` values: `apr` (default until a passing net-edge validation), `volume`, `fees-tvl`, `tvl`, `net-edge` (always highest first). Net edge is selectable now; the shipped default sort stays `apr` until `apogee learn validate` reports net edge outranking gross APR (R6 two-stage landing).

**`--output PATH`** writes the ranked pool rows as **CSV** (same columns as the table) so you can open them in a spreadsheet. It does **not** replace stdout: you still get the usual table (or `--json` report). A `wrote: PATH` line goes to stderr.

Default policy path: `configs/screening/default.toml` (relative to cwd; use an absolute `--policy` path if the binary is not run from the repo). That file’s header lists every screener-capable chain and the **exact lowercase spelling** to use. Shipped defaults include `lookback_hours = 24`, `limit = 500`, plus filter thresholds. Valid ranges: lookback `1–168`, limit `1–500`. Duplicate chains are rejected. Any `--chain` **replaces** the policy chain list for that run (does not append).

**Screener-capable chains** (exact spellings for `run.chains` and `--chain`):

| Spelling     | Network        |
|--------------|----------------|
| `arbitrum`   | Arbitrum One   |
| `base`       | Base           |
| `bnb`        | BNB Chain      |
| `ethereum`   | Ethereum L1    |

`polygon` is valid for positions/swaps but **not** for the screener (no Subgraph). Invalid names fail at policy load with this list in the error.

**Requirements:** HTTP RPC for each selected chain and `THE_GRAPH_API_KEY`. No wallet or OKX credentials.

**Screening policy (TOML):**

```toml
[run]
# spellings: "arbitrum" | "base" | "bnb" | "ethereum"
chains = ["base"]
lookback_hours = 24
limit = 500

[filters]
min_tvl_usd = 50000.0
max_tvl_usd = 10000000.0          # optional: drop mega-pools
min_gross_fee_apr_percent = 50.0  # optional: drop low-edge majors/stables (kept pre-validation)
min_net_edge_rate = 0.0           # optional: post-enrichment floor on (fees+markout)/tvl
# min_fees_tvl_ratio = 0.001      # optional: non-annualized fees/TVL floor
# ...
```

Hard filters run after aggregation and before the display limit:

- **Junk floors:** min TVL, min window volume, min pair age, min txs, optional min volume/TVL  
- **Edge floors:** optional max TVL, min gross fee APR, min fees/TVL (kill low-pay oceans / sleepy majors without token lists)
- **Net-edge floor** (`min_net_edge_rate`): window rate `(fees_usd + 30m markout PnL) / tvl_usd`, not APR percent. Applied **after** swap-level enrichment; only pools with a **finite attached** net-edge rate are gated. Pools without composition (not enriched, non-Base, fetch failure) are **not** dropped. Omit the key to disable. Shipped starter `0.0` means attached rates must be at least zero (fees cover estimated markout PnL).
- **Swap enrichment (Base v1):** after junk/edge filters, up to `enrichment_cap` (default 50) pools are swap-enriched, preferring micro-TVL `$20k–$500k` by volume. Non-Base chains skip enrichment. Cap leftovers show `N/A` for composition columns; stderr notes when the cap bites.

Non-positive TVL is always dropped. Volume/tx and fee-edge gates are **window totals** for `lookback_hours` — retune when you change lookback. `GROSS_APR` is annualized fees/TVL; `FEES/TVL` is the same fee intensity **before** annualization.

**Metrics (ranking only, not investment advice):**

- `GROSS_APR` / `gross_fee_apr_percent` — fee over latest TVL, annualized for the lookback (`× (24 / lookback_hours) × 365 × 100`). Crude fee/TVL screen — **not** expected LP return (excludes IL, LVR, range, gas, slippage, taxes).
- `NET_EDGE` / `net_edge_rate` — `(fees_usd + markout_30m.pnl_usd) / tvl_usd` when composition is available (`N/A` otherwise). Selectable via `--sort-by net-edge`; default sort remains APR until validation flips it.
- `MARKOUT_30M` / `IMBALANCE` / `ORIGINS` — table diagnostics from swap composition (full horizons + hour buckets in `--json` only).
- `FEES/TVL` / `fees_tvl_ratio` — window `fees_usd / tvl_usd` (non-annualized).
- `VOL/TVL` — window volume divided by latest TVL (`N/A` when TVL is not positive).
- Sort order (default): gross APR descending (pools without APR last), then fees USD descending, then full pool key (chain, protocol, address).

**Multi-chain:** one invocation can screen several chains. Each chain is discovered independently (RPC head + Subgraph freshness + hourly fetch + policy filter). Survivors are merged, sorted once, then limited globally. If some chains fail (missing RPC, dead Subgraph allocations, etc.) the command still prints successful chains, warns on stderr, and includes an `errors` array in `--json`. Exit is non-zero only when **every** selected chain fails. A single-chain run still hard-fails on error.

**Indexed query window:** the lookback is built from the Subgraph’s indexed block timestamp: the current partial hour plus the preceding complete hours. It is an indexed hourly window, not a second-precise rolling wall-clock interval.

**Subgraph freshness:** Apogee validates the RPC chain ID, reads the RPC head, and compares it to the Subgraph indexed block. Max lag is **per chain** (in chain blocks). There is no fallback to stale index data.

**Supported screener chains:** Base, Ethereum, Arbitrum, BNB. Subgraph ids are compiled defaults with optional env overrides (see Configuration). **BNB** uses a community Graph Network deployment; if you see `subgraph not found: no allocations`, set `BNB_UNISWAP_V3_SUBGRAPH_ID` to another healthy Uniswap V3 BSC subgraph id (or drop `bnb` from `run.chains` until one is available).

**Illustrative table output** (fabricated; not live market data):

```text
CHAIN   POOL                                          PAIR       FEE     TVL_USD    VOLUME_USD  FEES_USD  TXS  VOL/TVL   FEES/TVL   GROSS_APR   INDEXED_BLOCK
base    0x00000000000000000000000000000000000000A1   MEME/USDC   1.00%   150000.00   25000.00    75.00     42   0.1667    0.000500  182.5000    20000000
bnb     0x00000000000000000000000000000000000000B2   TOKEN/USDT  0.30%   300000.00   12000.00    40.00     90   0.0400    0.000133  48.6667     11250000
```

With `--json`, stdout is a pretty-printed `PoolDiscoveryReport` with a `sources` array (one entry per chain: `chain`, `provider`, `subgraph_id`, `deployment`, `indexed_block`, `indexed_at`, `rpc_head_block`) and the ranked `pools` array. This replaces the older singular `source` field.

Cross-check a row against live RPC state:

```bash
apogee pool inspect --chain base --pool-address 0x...
```

Token addresses and fee tiers should match. Tick, TVL, or liquidity may differ because `pool inspect` reads the current RPC head while the screener is pinned to the Subgraph’s indexed block (often slightly older).

### Operate — positions

```bash
apogee position open --chain base \
  --token0 0x... --token1 0x... --pool-address 0x... \
  --price-lower 0.04 --price-upper 0.06 \
  --amount0-desired 1000 --amount1-desired 50

apogee position fees --chain base --token-id 12345
apogee position collect --chain base --token-id 12345
apogee position close --chain base --token-id 12345
apogee position burn --chain base --token-id 12345
```

Position prices are human-readable token1-per-token0 values; desired amounts are decimal token units. Explicit minimums use raw base units, while `0` derives the minimum from configured slippage.

`position close` withdraws and collects the position, swaps only the collected volatile amount into the chain settlement token, then burns the empty NFT. The settlement token is USDC except on BNB Chain, where it is USDT. Reference/reference pairs skip liquidation; pairs with no configured reference asset are rejected before liquidity is removed.

### Operate — swaps

```bash
apogee swap exact --chain base \
  --from-token 0x... --to-token 0x... --amount 1000000

apogee swap all-to-settlement --chain base --from-token 0x...
```

Swap amounts use raw token base units. The whole-balance command also supports the chain-native token using OKX's `0xEeeeeEeeeEeEeeEeEeEeeEEEeeeeEeeeeeeeEEeE` sentinel.

OKX transaction calldata, sender, target, chain, and native value are validated before submission. Once a transaction hash exists, Apogee waits for that transaction and never retries the submission.

### Operate — strategies

```bash
apogee strategy static-active --chain base \
  --token-id 12345 --pool-address 0x... --max-duration-minutes 2880

apogee strategy static-inactive --chain base \
  --token-id 12345 --pool-address 0x...

apogee strategy dynamic --chain base \
  --token-id 12345 --pool-address 0x...
```

Strategies poll every three minutes. `Ctrl-C` stops monitoring without closing the position. Static-active tightens one exit at half duration; static-inactive enables its rebound exit after 25% range penetration; dynamic retains the position width and half-swap rebalancing policy.

### Learn — trade ledger

**Learn** is the third product stage (see [Product stages](#product-stages)): an append-only JSONL ledger of trade outcomes. Every successful `position open` and `position close` — including strategy closes, which use the same close path — appends one event keyed by `trade_id` (`{chain}:{token_id}`).

```bash
apogee learn list            # closed trades with outcome snapshot
apogee learn list --all      # include open events
apogee learn list --json     # JSON array of tagged TradeEvent objects
apogee learn list --all --json

apogee learn validate        # Base-only retrospective: net-edge vs APR vs reference walk
apogee learn validate --json
```

`--json` on `list` always emits a JSON array of tagged events (`"event": "opened" | "closed"`). Without `--all`, only closed events are included.

**`learn validate`** (read-only, Base only) scores pools by walking a fixed ±5% reference range through a later 24h swap window (`outcome_score`), then reports Spearman rank correlation of ranking-window **net edge** and **gross APR** against that score. Edge gates (`min_gross_fee_apr_percent`, `min_net_edge_rate`) are **disabled** for the candidate screen so the comparison is not biased; junk floors still apply. Enrichment prefers the micro-TVL band with `VALIDATE_ENRICHMENT_CAP = 100`. Statistics require at least 20 scoreable pools. No wallet, signing, or position is used. A green net-edge verdict is necessary for flipping the default sort / capital gate later — not sufficient by itself for live ambush capital (see plan residual on two-sided walk vs ambush geometry).

The ledger defaults to `data/trades.jsonl` (gitignored; override with `APOGEE_LEARN_PATH`). Records are single-operator, append-only — no concurrent writers.

A Learn write failure never reverses a completed on-chain trade: the capital path still returns success (token id / tx hashes print as usual). It logs a loud error on stderr. Set `APOGEE_LEARN_STRICT=1` to also exit non-zero **after** that success output, so automation can detect a missing ledger line without treating the trade itself as failed.

The v1 close outcome is an **inventory delta snapshot** (collected token amounts at close plus transaction hashes), not tax-grade P&L — impermanent-loss and gas accounting are deferred.

### Keystores

```bash
apogee keystore create apogee
apogee keystore list
apogee keystore info apogee
apogee keystore delete apogee
```

Interactive key/password entry is preferred because CLI flags may be visible in process listings and shell history. Keystore names accept only ASCII letters, digits, `-`, and `_`; files are written with owner-only permissions on Unix.

## Architecture

- `src/cli/` parses commands, loads only required services, and renders results.
- `src/chains/` owns static mainnet metadata, network-specific Alloy providers, chain-ID validation, and receipt policy.
- `src/dex/uniswap_v3/` separates pool/position reads, lifecycle transactions, pricing, typed outcomes, and pure strategy decisions.
- `src/api/okx/` signs deterministic API requests and builds validated transactions using the same provider as position operations.
- `src/api/the_graph/` provides authenticated GraphQL access and the Uniswap V3 hourly Subgraph adapter.
- `src/screening/` holds provider-independent types, pure aggregation metrics, and read-only discovery orchestration.
- `src/learn/` records position open/close outcomes to an append-only JSONL trade ledger.
- `src/contracts/` contains compile-time `sol!` bindings.
- `archive/` is historical and is not compiled or covered by quality gates.

Base uses the Optimism network type; Ethereum mainnet and Arbitrum use Ethereum; Polygon and BNB use `AnyNetwork`. Independent reads are concurrent, idempotent reads use bounded backoff, and writes are sequenced by confirmed receipts rather than fixed sleeps.

## Development

```bash
make check

# Equivalent individual commands
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-targets
cargo build --locked --release
```

Tests are offline and do not require funded wallets, RPC endpoints, or API credentials. They cover CLI parsing, configuration validation, keystore safety and legacy compatibility, Alloy receipt shapes, chain checks with mock transport, OKX signing/parsing, The Graph client and Uniswap V3 hourly adapter parsing, pool aggregation metrics, discovery freshness helpers, math, asset classification, retries, and strategy state transitions.

## Docker and Fly.io

```bash
make image                    # local image only
make push                     # authenticate and push the immutable Git SHA tag
make set-keystore-secret

make deploy-static-active \
  chain=base token_id=12345 pool_address=0x... \
  machine_name=base-position max_duration_minutes=2880
```

The Docker build uses the locked dependency graph and a pinned Rust/cargo-chef image. Fly mounts `KEYSTORE_JSON` at `/app/keystore/apogee.json`; configure remaining secrets with `fly secrets set`.

## Operational Safety

- Mainnet chain IDs and contract addresses are compiled into the binary; RPC chain ID is verified at startup.
- Default swap and auto-derived mint tolerance is 0.5%.
- Base/BNB wait for one confirmation with a 60-second timeout; Ethereum mainnet, Arbitrum, and Polygon wait for two confirmations with a 120-second timeout.
- A missing CoinGecko price is reported as unavailable rather than valued at zero.
- The software is experimental and provides no guarantee of profitability, availability, or protection from MEV, token taxes, smart-contract risk, or API/RPC failures.
