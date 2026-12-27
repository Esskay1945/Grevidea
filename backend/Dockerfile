FROM rust:1.94-bookworm AS builder
WORKDIR /build
COPY axum_gateway/Cargo.toml axum_gateway/Cargo.lock ./
COPY axum_gateway/src ./src
# Keep the release profile, avoiding full-program LTO on small builders.
ENV CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
RUN cargo build --release --locked --bin grevidea-gateway

FROM python:3.12-slim-bookworm AS runtime
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 PORT=8080 \
    SQLITE_DB_PATH=/tmp/grevidea/gci.db OLLAMA_ENABLED=false SEAL_LOOP_ENABLED=false \
    RUST_LOG=warn
WORKDIR /srv/grevidea/backend
COPY runtime-requirements.txt ./
RUN pip install --no-cache-dir -r runtime-requirements.txt \
    && useradd --uid 10001 --create-home grevidea
COPY app ./app
COPY scripts/serve.py ./scripts/serve.py
COPY --from=builder /build/target/release/grevidea-gateway /usr/local/bin/grevidea-gateway
USER grevidea
EXPOSE 8080
ENTRYPOINT ["python", "-m", "scripts.serve"]
