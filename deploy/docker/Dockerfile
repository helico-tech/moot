# syntax=docker/dockerfile:1
#
# The moot image. Build it from the repository root:
#   docker build -f deploy/docker/Dockerfile -t moot .

ARG RUST_VERSION=1.100.1
ARG DEBIAN_RELEASE=trixie

# ---- the web app
FROM node:24-${DEBIAN_RELEASE}-slim AS web
WORKDIR /src/crates/moot-web/ui
COPY crates/moot-web/ui/package.json crates/moot-web/ui/package-lock.json crates/moot-web/ui/.npmrc ./
RUN npm ci
COPY crates/moot-web/ui/ ./
RUN npm run build

# ---- the binary, with the web app inside
FROM rust:${RUST_VERSION}-slim-${DEBIAN_RELEASE} AS build
WORKDIR /src
COPY . .
COPY --from=web /src/crates/moot-web/ui/dist crates/moot-web/ui/dist
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked -p moot \
 && install -D -m 0755 target/release/moot /out/moot

# ---- what runs
FROM debian:${DEBIAN_RELEASE}-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && groupadd --system --gid 10001 moot \
 && useradd --system --uid 10001 --gid moot --home-dir /data --shell /usr/sbin/nologin moot \
 && install -d -o moot -g moot -m 0700 /data
COPY --from=build /out/moot /usr/local/bin/moot
# Keep the listener on the health check port and the data on the volume. Unlike --data,
# MOOT_DATA leaves /etc/moot/config.toml discoverable by serve, config and the link commands.
ENV MOOT_ADDR=0.0.0.0:8484 MOOT_DATA=/data HOME=/data
WORKDIR /data
VOLUME /data
USER 10001:10001
EXPOSE 8484
# No curl in the image: bash can open a socket itself.
HEALTHCHECK --interval=15s --timeout=5s --start-period=1h --start-interval=1s --retries=3 \
  CMD ["bash", "-c", "exec 3<>/dev/tcp/127.0.0.1/8484 && printf 'GET /healthz HTTP/1.0\\r\\nHost: localhost\\r\\n\\r\\n' >&3 && head -n1 <&3 | grep -q ' 200 '"]
ENTRYPOINT ["/usr/local/bin/moot"]
CMD ["serve"]
