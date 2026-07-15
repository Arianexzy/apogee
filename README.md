# Apogee

**A multi-chain Uniswap V3 liquidity management toolkit** — open, monitor, rebalance, and exit LP positions with automated stop-loss / take-profit strategies, and liquidate inventory through the OKX DEX aggregator.

Apogee is a Rust CLI designed around a simple goal: **accumulate trading fees from concentrated liquidity while systematically managing downside risk**. You mint a Uniswap V3 position, hand the NFT token ID to a strategy loop, and Apogee watches the pool tick, tightens stops over time, and closes (or re-mints) when rules fire — swapping residual “volatile” tokens back into stables when exiting.

---

## Features

| Area | Capabilities |
|------|----------------|
| **Position lifecycle** | Open positions by human-readable price range, decrease liquidity, collect fees, burn NFTs, close & liquidate |
| **Automated strategies** | Static active (in-range), static inactive (limit-order / dip-buy), dynamic perpetual rebalance |
| **Risk tooling** | Pre-trade risk calculator (base-asset remaining at stop), fee simulation via static `collect()` |
| **Swaps** | Token swaps and “swap all for USDC/USDT” via **OKX DEX Aggregator** |
| **Chains** | Base, Arbitrum, Polygon, BNB Chain (chain-specific NFPM, tokens, receipt handling) |
| **Wallet** | Encrypted Ethereum keystore create / list / info / delete |
| **Ops** | Docker image, Fly.io machine deploy helpers, RPC retry with exponential backoff |

---

## How it works

```
┌─────────────┐     ┌──────────────────┐     ┌─────────────────────────┐
│  CLI (clap) │────▶│  UniV3Controller │────▶│  PositionManager         │
│  keystore / │     │  (facade)        │     │  NFPM + pool contracts  │
│  task / lp  │     └────────┬─────────┘     └───────────┬─────────────┘
└─────────────┘              │                           │
                             │ strategies                │ swaps
                             ▼                           ▼
                    ┌─────────────────┐         ┌─────────────────┐
                    │ Static Active   │         │ OKX Aggregator  │
                    │ Static Inactive │         │ quote / approve │
                    │ Dynamic         │         │ swap / track tx │
                    └─────────────────┘         └─────────────────┘
                             │
                             ▼
                    Chain trait (Base / Arb / Poly / BNB)
                    Alloy providers + keystore signer
```

1. **Config** loads `.env` and decrypts the keystore (`BANANA` password + `KEYSTORE_NAME`).
2. **Chain** selection (`--chain base|arbitrum|polygon|bnb`) builds the correct Alloy network type, RPC endpoints, stablecoin set, and Nonfungible Position Manager (NFPM) address.
3. **LP commands** go through `UniV3Controller` → `PositionManager` for on-chain work, or pure strategy loops that poll `slot0` and decide when to close/rebalance.
4. **Exits and rebalances** that need market swaps call the OKX aggregator (quote → approve → swap → confirmation tracking).

Default strategy poll interval: **180 seconds** (`LOOP_INTERVAL_TIME`). Default swap slippage: **5%** (`SLIPPAGE`).

---

## Supported chains

| Chain | Alloy network type | Stable / base assets (for “shitcoin” detection) | NFPM |
|-------|--------------------|--------------------------------------------------|------|
| **Base** | Optimism (OP-stack) | USDC, WETH, native ETH placeholder | `0x03a5…4f1` |
| **Arbitrum** | Ethereum | USDC, WETH, native ETH placeholder | `0xC364…FE88` |
| **Polygon** | AnyNetwork | USDC, WETH, ETH placeholder, WPOL | `0xC364…FE88` |
| **BNB** | AnyNetwork | USDC, USDT, WETH, ETH placeholder | `0x7b8A…0613` |

On BNB, liquidation swaps target **USDT** rather than USDC.

An **Anvil** local/fork config exists under `src/chains/anvil.rs` for development; it is not wired into the LP CLI path yet.

---

## Prerequisites

- **Rust** toolchain (edition 2024 — use a recent stable rustc)
- **RPC URLs** (HTTP + WSS) for each chain you use
- **OKX DEX API** credentials ([OKX Web3 / DEX aggregator](https://web3.okx.com/build/dev-docs/dex-api/dex-introduction))
- A funded wallet whose private key is stored as an encrypted keystore under `keystore/`
- Optional for cloud: **Docker**, **Fly.io** CLI

> **Note:** OKX API access is geo-restricted in some regions (e.g. Philippines). Use a VPN if requests fail from your location.

---

## Installation

### Build from source

```bash
git clone <your-repo-url> apogee
cd apogee
cp .env.example .env
# edit .env with RPC URLs, OKX keys, and wallet settings

cargo build --release
./target/release/apogee --help
```

### Install as a local CLI

```bash
cargo install --path . --force
# or
make reinstall
```

The binary name is `apogee`.

---

## Configuration

### Environment variables

Copy `.env.example` to `.env` and fill in values. The app loads `.env` from the project root via `dotenvy`.

| Variable | Purpose |
|----------|---------|
| `BASE_CHAIN_ID`, `BASE_HTTP_RPC_URL`, `BASE_WSS_RPC_URL` | Base network |
| `ARBITRUM_CHAIN_ID`, `ARBITRUM_HTTP_RPC_URL`, `ARBITRUM_WSS_RPC_URL` | Arbitrum |
| `POLYGON_CHAIN_ID`, `POLYGON_HTTP_RPC_URL`, `POLYGON_WSS_RPC_URL` | Polygon |
| `BNB_CHAIN_ID`, `BNB_HTTP_RPC_URL`, `BNB_WSS_RPC_URL` | BNB Chain |
| `ANVIL_CHAIN_ID`, `ANVIL_RPC_URL` | Local Anvil (optional) |
| `OKX_BASE_URL` | OKX API base (e.g. DEX aggregator host) |
| `OKX_API_KEY`, `OKX_SECRET_KEY`, `OKX_API_PASSPHRASE`, `OKX_PROJECT_ID` | OKX auth |
| `BANANA` | **Keystore decryption password** |
| `KEYSTORE_NAME` | Keystore file stem under `keystore/` (default: `apogee` → `keystore/apogee.json`) |
| `APOGEE_WALLET_ADDRESS` | Documented in example env; runtime wallet is derived from the keystore signer |

**Security:** Never commit `.env` or `keystore/` — both are gitignored. Treat `BANANA` and keystore files as secrets.

### Keystore

```bash
# Create from interactive private key + password prompts
apogee keystore create mywallet

# Or pass flags (less secure on shared shells)
apogee keystore create mywallet --private-key <hex_without_0x> --password <pwd>

apogee keystore list
apogee keystore info mywallet
apogee keystore delete mywallet
apogee keystore delete mywallet --force
```

Keystores are written to `./keystore/<name>.json` using Alloy’s encrypted keystore format. App startup decrypts `keystore/$KEYSTORE_NAME.json` with `BANANA`.

---

## CLI overview

```text
apogee [OPTIONS] <COMMAND>

Commands:
  keystore   Manage encrypted wallets
  task       Utility tasks
  lp         Liquidity position operations & strategies

Global options:
  -v, --verbose
  -c, --config-path <PATH>   (reserved)
      --chain <CHAIN>        Required for all `lp` subcommands: base | arbitrum | polygon | bnb
  -h, --help
  -V, --version
```

LP commands **require** `--chain`. Example:

```bash
apogee --chain base lp check-pool --pool-address 0x...
```

---

## LP commands

### Inspection & lifecycle

```bash
# Pool slot0 / fee / liquidity / tick spacing
apogee --chain base lp check-pool --pool-address 0x...

# Mint a new concentrated liquidity NFT
apogee --chain base lp open-position \
  --token0 0x... \
  --token1 0x... \
  --pool-address 0x... \
  --price-lower 0.04 \
  --price-upper 0.06 \
  --amount0-desired 1000 \
  --amount1-desired 50 \
  [--amount0-min 0] [--amount1-min 0]

# Full exit: decrease liquidity → collect → swap volatile side → burn NFT
apogee --chain base lp close-position --token-id 12345

# Collect fees only, then swap the non-stable token to USDC (USDT on BNB)
apogee --chain base lp collect-fees --token-id 12345

# Burn an empty NFT
apogee --chain base lp burn-nft --token-id 12345

# Arbitrary swap via OKX
apogee --chain base lp swap --from-token 0x... --to-token 0x... --amount 1000000

# Swap entire balance of a token to USDC (USDT on BNB)
apogee --chain base lp swap-all-for-usdc --from-token 0x...
```

Prices for `open-position` are **human-readable** (token1 per token0 after decimal adjustment) and are converted to valid Uniswap V3 ticks snapped to the pool’s tick spacing.

### Pre-trade risk

Estimate how much base asset remains if price hits the stop (Uniswap V3 liquidity math):

```bash
apogee --chain base lp calculate-risk \
  --initial-size 100 \
  --entry-price 0.05 \
  --stop-price 0.03 \
  --upper-price 0.07 \
  --base-is-token0 false
```

Prints final base at stop, total loss, and risk percent.

### Fee snapshot

```bash
apogee --chain base lp calculate-fees --token-id 12345
```

Simulates `collect()` (no broadcast), converts amounts with token decimals, and prices tokens via CoinGecko’s free token price API for the chain’s platform id.

---

## Strategies

All strategy loops poll the pool every **~3 minutes**, compare the current tick to stop / profit / rebalance levels, and act. “Stable” tokens are chain-defined; the non-stable side of the pair is treated as the **volatile asset** (informally “shitcoin” in the code) for stop/profit direction.

### 1. Static Active Rebalancer

**For positions that are currently in-range.**

```bash
apogee --chain base lp static-active-rebalancer \
  --token-id 3883340 \
  --pool-address 0x... \
  --max-duration-mins 2880 \
  [--stop-loss-price 0.03] \
  [--profit-taker-price 0.06]
```

| Behavior | Detail |
|----------|--------|
| Stop-loss / profit-taker | Defaults from position tick bounds (lower/upper depending on which token is volatile); optional human-readable overrides |
| Half-time tighten | At 50% of `max-duration-mins`, pulls stop-loss **or** profit-taker to the mid-tick based on which side price sits |
| Max duration | Forced close when the full duration elapses |
| Exit | `close_position` (withdraw, collect, swap volatile → stable, burn) |

Use a long `max-duration-mins` if you want the half-time stop-tightening logic to matter; that duration is also the hard exit clock.

### 2. Static Inactive Rebalancer

**For out-of-range limit-style positions** (e.g. 100% stable below price, waiting for a dip).

```bash
apogee --chain base lp static-inactive-rebalancer \
  --token-id 3883340 \
  --pool-address 0x... \
  [--stop-loss-price ...] \
  [--profit-taker-price ...]
```

| State | Behavior |
|-------|----------|
| **Idle** | Wait until price crosses into the range (`profit_taker` as entry threshold) |
| **Active** | Stop-loss live; profit-taking **disabled** until price penetrates **25% of the range depth** |
| **Active + profit enabled** | Close on rebound to profit-taker, or stop-loss if price collapses |

Designed for mean-reversion / fee capture on a bounce without exiting on shallow wicks.

### 3. Dynamic Rebalancer

**Perpetual range following** — does not fully liquidate to stables on the “rebalance” side.

```bash
apogee --chain base lp dynamic-rebalancer \
  --token-id 3883340 \
  --pool-address 0x...
```

When the rebalance trigger is hit:

1. Withdraw 100% liquidity and collect  
2. Swap ~half the stable budget into the other token for a new 50/50-style inventory  
3. Mint a **new** position centered on the current tick with the same range width  
4. Continue monitoring with fresh stop / rebalance ticks  

Stop-loss still fully closes the position. Old empty NFTs are not always burned (optional path in code).

---

## Deployment (Docker & Fly.io)

### Docker

Multi-stage build via `cargo-chef` (dependency caching) → release binary on `debian:bookworm-slim`.

```bash
docker build -t apogee .
docker run --rm --env-file .env -v "$(pwd)/keystore:/app/keystore" apogee --help
```

Entrypoint is `/usr/local/bin/apogee`; pass CLI args after the image name.

### Fly.io

App name: `apogee` (see `fly.toml`). Primary region: `sin`. Keystore can be mounted from a Fly secret:

```bash
# Base64-encode keystore into a Fly secret (used as file secret)
make set-keystore-env-var
# equivalent:
fly secrets set KEYSTORE_JSON="$(cat keystore/apogee.json | base64 -w 0)" -a apogee
```

Makefile deploy helpers rebuild, push to `registry.fly.io/apogee:latest`, and run a one-shot machine:

```bash
# Static active (requires token_id, pool_address, machine_name, max_duration_mins)
make deploy-static-active \
  token_id=3883340 \
  pool_address=0x... \
  machine_name=usdc-weth \
  max_duration_mins=2880 \
  [stop_loss_price=...] [profit_taker_price=...]

make deploy-static-inactive chain=base token_id=... pool_address=... machine_name=...
make deploy-dynamic chain=base token_id=... pool_address=... machine_name=...

make logs machine=<machine-id>
make console machine=<machine-id>
```

`fly.toml` maps secret `KEYSTORE_JSON` to `/app/keystore/apogee.json` and restarts on failure (up to 3 retries). Deploy targets often use `--restart no` for intentional one-shot strategy machines.

---

## Project structure

```text
apogee/
├── Cargo.toml              # Binary crate `apogee`
├── makefile                # reinstall, Docker/Fly deploy helpers
├── Dockerfile              # multi-stage release image
├── fly.toml                # Fly app config + keystore file secret
├── .env.example            # env template
├── keystore/               # encrypted wallets (gitignored)
├── archive/                # legacy Uniswap V2 / arb experiments
└── src/
    ├── main.rs             # entry: load env → CLI
    ├── api/okx/            # OKX DEX client, quote, swap, approval, tx tracking
    ├── chains/             # Chain trait + Base, Arbitrum, Polygon, BNB, Anvil
    ├── cli/                # clap parser + command handlers
    ├── config/             # AppConfig (signer), OKX env, dotenv
    ├── contracts/          # Alloy sol! bindings: ERC20, NFPM, UniswapV3Pool
    ├── dex/uniswap_v3/
    │   ├── controller.rs   # high-level LP API
    │   ├── position_manager.rs
    │   └── strategies/     # static_active, static_inactive, dynamic
    └── utils/              # tick math, risk, helpers, constants, rpc_retry!
```

### Key modules

| Module | Role |
|--------|------|
| `chains::Chain` | Abstraction for IDs, RPCs, providers, stables, NFPM, receipt decoding |
| `dex::uniswap_v3::PositionManager` | Mint, decrease, collect, burn, swaps, fee USD estimate |
| `dex::uniswap_v3::strategies` | Decision loops (policy); controller supplies mechanism |
| `api::okx::Aggregator` | End-to-end DEX swap with retries |
| `utils::tick_math` | Human price ↔ tick, snap to spacing |
| `utils::calculate_risk` | Pre-trade stop-loss capital remaining |
| `rpc_retry!` | 5 attempts, exponential backoff for flaky RPC |

---

## Typical workflow

1. **Configure** `.env` and create a keystore; set `BANANA` / `KEYSTORE_NAME`.
2. **Fund** the wallet on the target chain (gas + token inventory).
3. **Inspect** a pool: `lp check-pool`.
4. **Size risk**: `lp calculate-risk` with your range and stop.
5. **Open** a position: `lp open-position` (or mint externally and note the token ID).
6. **Run a strategy** with the token ID + pool address on a long-lived process (local or Fly machine).
7. On exit, inventory of the volatile token is swapped toward USDC (USDT on BNB); empty NFT is burned on full close.

Example local active rebalancer:

```bash
apogee --chain base lp static-active-rebalancer \
  --token-id 3883340 \
  --pool-address 0x9144A6e8ad6f56db96daC444eB173831660Ba3e5 \
  --max-duration-mins 4320
```

---

## Design notes

- **Strategy pattern:** Controllers and position managers are mechanism; strategies are policy (stateless structs with `execute`).
- **Stable vs volatile:** Direction of stop-loss and take-profit depends on whether token0 is in the chain’s stable set; this orients ticks correctly for pairs like SHIT/USDC vs USDC/SHIT.
- **Nonce safety:** Separate providers (NFPM vs OKX path) can diverge; approval/mint paths refresh nonce from the network.
- **Chain receipt quirks:** Base and BNB use timeouts without multi-confirmation waits; Arbitrum/Polygon wait for 2 confirmations. Event logs are decoded from chain-specific receipt types (OP inner logs vs standard).
- **Archive:** `archive/` holds earlier Uniswap V2 / arbitrage-oriented code and is not compiled into the binary.

---

## Development

```bash
# Debug build & run
cargo run -- --chain base lp check-pool --pool-address 0x...

# Release
cargo build --release

# Reinstall local binary
make reinstall
```

Logging: pass `-v` / `--verbose` to enable debug-level `env_logger`. Strategy loops and tx paths print structured progress to stdout.

### Constants (`src/utils/constants.rs`)

| Constant | Value | Meaning |
|----------|-------|---------|
| `LOOP_INTERVAL_TIME` | `180` | Strategy poll interval (seconds) |
| `SLIPPAGE` | `"0.05"` | OKX swap slippage (5%) |
| `GAS_LIMIT` | `300_000` | Used for some collect sends |

---

## Security considerations

- Private keys live only in encrypted keystores; the process holds a decrypted signer in memory while running.
- Prefer interactive password entry over CLI flags for keystore create.
- Do not expose `BANANA`, OKX secrets, or keystore JSON in logs, CI, or public images without Fly secrets / equivalent.
- Swaps and LP operations are **irreversible on-chain**. Test with small size and verify pool/token addresses.
- Closing a position always attempts to swap the non-stable token; ensure OKX supports the pair and that geo/VPN requirements are satisfied.
- This software is experimental trading infrastructure. **Use at your own risk.** No warranty regarding profitability, MEV exposure, oracle/API downtime, or smart-contract behavior.

---

## Tech stack

- **Language:** Rust (edition 2024)
- **Async runtime:** Tokio
- **CLI:** Clap 4
- **Ethereum:** [Alloy](https://github.com/alloy-rs/alloy) (+ op-alloy for Base)
- **HTTP:** reqwest (OKX, CoinGecko)
- **Errors:** eyre
- **Deploy:** Docker, Fly.io

---

## License

Not specified in-repo. Add a `LICENSE` file if you publish or share this project.

---

## Status

Personal / research tooling for Uniswap V3 fee farming with systematic exits. Interfaces and strategy parameters may change as strategies are refined against live pool data.
