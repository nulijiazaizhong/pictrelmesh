FROM rust:1.89-bookworm AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY protocol protocol
COPY server server
COPY licenses/libsodium-js.txt licenses/libsodium-js.txt
COPY client/core/Cargo.toml client/core/Cargo.toml
RUN mkdir -p client/core/src && touch client/core/src/lib.rs
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/app/target cargo build --release --locked -p pictrelmesh-server && cp target/release/pictrelmesh-server /usr/local/bin/

COPY . .
RUN tar -czf /source.tar.gz Cargo.toml Cargo.lock LICENSE NOTICE README.md .dockerignore deploy server protocol client licenses

FROM debian:bookworm-slim
RUN mkdir -p /data && chown 10001:10001 /data
COPY --from=builder /usr/local/bin/pictrelmesh-server /usr/local/bin/
COPY LICENSE /usr/share/doc/pictrelmesh/LICENSE
COPY --from=builder /source.tar.gz /usr/share/doc/pictrelmesh/
WORKDIR /data
USER 10001:10001
EXPOSE 21116/udp 21116/tcp 21117/tcp
ENTRYPOINT ["/usr/local/bin/pictrelmesh-server"]
