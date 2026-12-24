# One container: TimescaleDB (localhost only), the System 1 engine, and the
# brain with the API and the web app. Everything persistent lives under /data
# (mount a volume there). See scripts/container-start.sh.

# Base images are pinned by digest (multi-arch indexes, so amd64 and arm64
# builds both work) and the Rust toolchain by version: a rebuild of the
# same commit gets the same inputs. Move them on purpose (threat model TM-36).

# --- web app ---
FROM node:22-bookworm-slim@sha256:c88745c2d38bc82ba20d2bdfdb18423b1d2b8968dbcfc6dbae140044ed14b31e AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

# --- Rust (built on the runtime's Ubuntu release, for its glibc) ---
FROM ubuntu:22.04@sha256:f8094bc50f643efc04935a4bc01e4050c7e117cfaefc6653c8215aa876f7762f AS rust
ARG RUST_VERSION=1.99.1
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
      ca-certificates curl build-essential pkg-config cmake clang git \
    && rm -rf /var/lib/apt/lists/*
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain "$RUST_VERSION"
ENV PATH=/root/.cargo/bin:$PATH
WORKDIR /src
COPY . .
ARG MB_GIT_COMMIT=unknown
ENV MB_GIT_COMMIT=$MB_GIT_COMMIT
RUN --mount=type=cache,target=/root/.cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p mb-brain -p mb-engine -p mb-cli -p mb-signer \
    && mkdir -p /out && cp target/release/mb-brain target/release/mb-engine target/release/mb target/release/mb-signer /out/

# --- runtime ---
FROM timescale/timescaledb-ha:pg18@sha256:b565ea08168412e8bfce96be1a3350d4a9c90ff74e4cc109bccc69c7e6062028
USER root
COPY --from=rust /out/ /usr/local/bin/
COPY --from=web /src/web/dist /opt/matrioshka/web
COPY scripts/container-start.sh /usr/local/bin/container-start.sh
ENV PATH=/usr/lib/postgresql/18/bin:$PATH \
    MB_DATA_DIR=/data/mb \
    MB_WEB_DIR=/opt/matrioshka/web \
    MB_API_ADDR=0.0.0.0:8080 \
    PGDATA=/data/pg
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/container-start.sh"]
