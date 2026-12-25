# Sesam-Verwaltung: docker build -t sesam-manager manager/
FROM rust:1-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --home /data sesam && mkdir /data && chown sesam /data
COPY --from=build /src/target/release/sesam-manager /usr/local/bin/sesam-manager
USER sesam
ENV SESAM_DATA=/data SESAM_LISTEN=0.0.0.0:8080
VOLUME /data
EXPOSE 8080
ENTRYPOINT ["sesam-manager"]
