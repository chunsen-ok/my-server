# syntax=docker/dockerfile:1

FROM rust:1.97-trixie AS builder

ENV CARGO_REGISTRIES_CRATES_IO_PROTOCOL=sparse

RUN apt-get update \
    && apt-get install -y --no-install-recommends build-essential pkg-config libssl-dev \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo "fn main() {}" > src/main.rs \
    && cargo build --release --locked \
    && rm -rf src
COPY sqls ./sqls
COPY src ./src
COPY web ./web
COPY config-default.toml ./
# COPY 会保留宿主机 mtime（早于占位构建的产物），必须 touch 强制 cargo 重新编译真正的源码
RUN find src sqls -type f -exec touch {} + \
    && cargo build --release --locked

FROM debian:13-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends libssl3t64 ca-certificates tzdata \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /var/lib/my-server --shell /usr/sbin/nologin my-server \
    && mkdir -p /var/lib/my-server/backups /opt/my-server/web \
    && chown -R my-server:my-server /var/lib/my-server

WORKDIR /opt/my-server
COPY --from=builder /src/target/release/my-server /usr/local/bin/my-server
COPY --from=builder /src/web ./web
COPY --from=builder /src/config-default.toml ./config.toml

ENV MY_SERVER_BIND=0.0.0.0:8080 \
    MY_SERVER_STATIC_DIR=/opt/my-server/web \
    MY_SERVER_DB_PATH=/var/lib/my-server/my-server.db \
    MY_SERVER_KEY_FILE=/var/lib/my-server/db.key \
    MY_SERVER_BACKUP_DIR=/var/lib/my-server/backups \
    MY_SERVER_COOKIE_SECURE=true

USER my-server
VOLUME ["/var/lib/my-server"]
EXPOSE 8080
ENTRYPOINT ["my-server"]
CMD ["serve"]
