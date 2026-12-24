# syntax=docker/dockerfile:1

# Bootstrap Rustup from a verified image even when Docker Hub trails stable.
FROM rust:1.100.1-slim-bookworm@sha256:47145dcd375f5f2a29b245a79009b5a341c6001cf42e9bff5f5e5ab9f4abf16a AS chef

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && dpkg --compare-versions "$(dpkg-query -W -f='${Version}' ca-certificates)" ge '20250419~deb12u2' \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY rust-toolchain.toml ./
RUN version="$(awk -F '"' '/^channel = / {print $2}' rust-toolchain.toml)" \
    && test -n "$version" \
    && rustup toolchain install "$version" --profile minimal --no-self-update \
    && rustup default "$version" \
    && test "$(rustc --version | cut -d ' ' -f 2)" = "$version" \
    && cargo install cargo-chef --version 0.1.78 --locked

ARG FEATURES="postgres redis cjk-fonts"

FROM chef AS planner

COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY tools ./tools

RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder

ARG FEATURES="postgres redis cjk-fonts"

COPY --from=planner /app/recipe.json recipe.json
RUN cargo chef cook --release --locked --features "${FEATURES}" \
    --bin ironflow --recipe-path recipe.json

COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY tools ./tools
COPY assets ./assets

RUN cargo build --release --locked --features "${FEATURES}" --bin ironflow

FROM debian:bookworm-slim AS runtime

# Leave the private store directory absent so the runtime UID creates and owns it.
# Root-group write access alone cannot chmod a root-owned store to 0700.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && dpkg --compare-versions "$(dpkg-query -W -f='${Version}' ca-certificates)" ge '20250419~deb12u2' \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /data/flows \
    && chgrp -R 0 /data \
    && chmod -R g=u /data

COPY --from=builder /app/target/release/ironflow /usr/local/bin/ironflow
COPY LICENSE /usr/local/share/licenses/ironflow/LICENSE
COPY assets/fonts/OFL.txt /usr/local/share/licenses/ironflow/fonts-OFL.txt
COPY THIRD_PARTY_LICENSES.md /usr/local/share/licenses/ironflow/THIRD_PARTY_LICENSES.md

ENV HOST=0.0.0.0 \
    PORT=3000 \
    IRONFLOW_STORE_DIR=/data/runs \
    FLOWS_DIR=/data/flows \
    HOME=/tmp

WORKDIR /data
# OpenShift may replace this UID from the namespace's allocated range. Writable
# paths are root-group writable so both that arbitrary UID and local UID 1001
# can run without an anyuid SCC.
USER 1001:0

EXPOSE 3000

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl --fail "http://127.0.0.1:${PORT}/health/live" || exit 1

ENTRYPOINT ["/usr/local/bin/ironflow"]
CMD ["serve"]
