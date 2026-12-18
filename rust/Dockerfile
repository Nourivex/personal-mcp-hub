# Stage 1: Build Rust release binary
# Note: Build from repo root (`personal-mcp-hub/`) with: docker build -f rust/Dockerfile .
FROM rust:1-bookworm AS builder

WORKDIR /app

# Cache dependencies
COPY rust/Cargo.toml rust/Cargo.lock* ./
RUN mkdir -p src && echo "fn main() {}" > src/main.rs && cargo build --release && rm -rf src

# Build actual source
COPY rust/src ./src
RUN touch src/main.rs && cargo build --release

# Stage 2: Minimal production runtime (~20-30 MB RAM)
FROM debian:bookworm-slim AS runner

WORKDIR /app
ENV NODE_ENV=production
ENV PUBLIC_DIR=/app/public

RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 1001 mcp \
    && useradd --system --uid 1001 --gid mcp mcpuser \
    && chown -R mcpuser:mcp /app

COPY --from=builder --chown=mcpuser:mcp /app/target/release/personal-mcp-hub /app/personal-mcp-hub
COPY --chown=mcpuser:mcp public /app/public

USER mcpuser

EXPOSE 3000

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD curl -fsS http://127.0.0.1:${PORT:-3000}/health || exit 1

CMD ["/app/personal-mcp-hub"]
