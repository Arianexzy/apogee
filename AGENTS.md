# Repository Guidelines

## Project Structure & Module Organization

`src/main.rs` is the `apogee` binary entry point. CLI definitions and handlers live in `src/cli/`; chain-specific providers and addresses belong in `src/chains/`; Alloy contract bindings are in `src/contracts/`. Keep Uniswap V3 position logic and strategies under `src/dex/uniswap_v3/`, OKX integrations under `src/api/okx/`, application settings under `src/config/`, trade-outcome recording (the Learn stage of the Select → Operate → Learn loop) under `src/learn/`, and reusable calculations in `src/utils/`. `archive/` contains older, inactive implementations; do not extend it unless intentionally restoring archived code. Root-level `Dockerfile`, `fly.toml`, and `makefile` support deployment.

## Build, Test, and Development Commands

- `cargo build` compiles a debug binary.
- `cargo run -- --help` runs the CLI locally and lists available commands.
- `cargo test` runs the active Rust unit tests.
- `cargo fmt --all -- --check` verifies formatting without changing files.
- `cargo clippy --all-targets --all-features -- -D warnings` treats lint warnings as failures.
- `make reinstall` installs the current binary with `cargo install --path . --force`.

Copy `.env.example` to `.env` before running commands that access chains or OKX. `make build-image` also authenticates and pushes `registry.fly.io/apogee:latest`; use it only when preparing a deployment.

## Coding Style & Naming Conventions

Use Rust 2024 idioms and standard `rustfmt` output (four-space indentation). Name modules, files, functions, and variables in `snake_case`; structs, traits, and enums in `PascalCase`; constants in `SCREAMING_SNAKE_CASE`. Keep chain differences behind the existing chain traits, and keep CLI parsing separate from protocol operations. Prefer typed errors and `Result` propagation over panics in RPC, signing, and transaction paths.

## Testing Guidelines

Place focused unit tests beside implementation code in a `#[cfg(test)] mod tests`; `src/api/okx/utils/helpers.rs` is the current example. Name tests after observable behavior, such as `signs_query_parameters_in_order`. Add integration tests under `tests/` when behavior crosses modules. The default suite must not require funded wallets, live RPC endpoints, or real API credentials. No coverage threshold is configured, so prioritize calculations, address selection, serialization, and failure paths.

## Commit & Pull Request Guidelines

Recent commits use short, imperative, sentence-case subjects such as `Add checks to skip swaps on zero balance`; follow that pattern and keep each commit focused. Pull requests should explain behavioral and configuration changes, link relevant issues, list verification commands, and include representative CLI output when user-facing behavior changes.

## Security & Configuration

Never commit `.env`, private keys, `BANANA`, API credentials, or files under `keystore/`. Confirm the selected `--chain`, addresses, token decimals, slippage, and transaction amounts before exercising live-network paths.
