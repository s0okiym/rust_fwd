# syntax=docker/dockerfile:1

# Stage 1: Build
FROM rust:1-slim-bookworm AS builder
WORKDIR /app

# Install dependencies
RUN apt-get update && apt-get install -y pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*

# Cache dependencies
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs
RUN cargo build --release && rm -rf src

# Build the actual application
COPY . .
RUN cargo build --release

# Stage 2: Runtime
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y ca-certificates && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/target/release/forward /usr/local/bin/forward

# The forwarder listens on 8443 by default
EXPOSE 8443/tcp

# Remote target must be provided at runtime
ENTRYPOINT ["/usr/local/bin/forward"]
CMD ["-r", "127.0.0.1:443"]
