# Apogee

Apogee is a Rust CLI for inspecting Uniswap V3 pools, managing concentrated-liquidity NFT positions, liquidating inventory through the OKX DEX API, and running automated position strategies on Ethereum mainnet, Base, Arbitrum, Polygon, and BNB Chain.

> Apogee submits irreversible on-chain transactions. Verify chain, pool, token, amount, and slippage settings with a small wallet before using meaningful capital.

## Capabilities

- Inspect pool price, fee tier, liquidity, and tick spacing.
- Open, collect, close, and burn Uniswap V3 positions.
- Estimate uncollected fees and pre-trade downside risk.
- Route exact or whole-balance swaps through OKX.
- Run static-active, static-inactive, and dynamic strategies.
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

Apogee reads `./.env` by default. Pass `--config path/to/file.env` to load another file. Configuration is lazy: `risk`, `--help`, keystore commands, and pool inspection do not load signing or OKX credentials unless needed.

Required RPC variables:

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
```

### Positions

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

### Swaps

```bash
apogee swap exact --chain base \
  --from-token 0x... --to-token 0x... --amount 1000000

apogee swap all-to-settlement --chain base --from-token 0x...
```

Swap amounts use raw token base units. The whole-balance command also supports the chain-native token using OKX's `0xEeeeeEeeeEeEeeEeEeEeeEEEeeeeEeeeeeeeEEeE` sentinel.

OKX transaction calldata, sender, target, chain, and native value are validated before submission. Once a transaction hash exists, Apogee waits for that transaction and never retries the submission.

### Strategies

```bash
apogee strategy static-active --chain base \
  --token-id 12345 --pool-address 0x... --max-duration-minutes 2880

apogee strategy static-inactive --chain base \
  --token-id 12345 --pool-address 0x...

apogee strategy dynamic --chain base \
  --token-id 12345 --pool-address 0x...
```

Strategies poll every three minutes. `Ctrl-C` stops monitoring without closing the position. Static-active tightens one exit at half duration; static-inactive enables its rebound exit after 25% range penetration; dynamic retains the position width and half-swap rebalancing policy.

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

Tests are offline and do not require funded wallets, RPC endpoints, or API credentials. They cover CLI parsing, configuration validation, keystore safety and legacy compatibility, Alloy receipt shapes, chain checks with mock transport, OKX signing/parsing, math, asset classification, retries, and strategy state transitions.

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
