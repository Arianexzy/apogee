FROM lukemathwalker/cargo-chef:latest-rust-1.95.0-bookworm@sha256:a26ffd9b429500b0c3f818fe18e876212eb6264689a7b973dcc6a40a11fb8153 AS chef
WORKDIR /app

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
RUN cargo chef cook --locked --release --recipe-path recipe.json
COPY . .
RUN cargo build --locked --release --bin apogee

FROM debian:bookworm-slim@sha256:7b140f374b289a7c2befc338f42ebe6441b7ea838a042bbd5acbfca6ec875818 AS runtime
WORKDIR /app
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=builder /app/target/release/apogee /usr/local/bin/apogee
ENTRYPOINT ["/usr/local/bin/apogee"]
