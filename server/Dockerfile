FROM rust:1-bookworm AS build
WORKDIR /src
COPY Cargo.toml ./
COPY proto ./proto
COPY server ./server
# Workspace enthält nur proto+server im Docker-Build
RUN sed -i 's/, "launcher\/src-tauri"//' Cargo.toml && cargo build --release -p warule-server

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends wireguard-tools iproute2 iptables ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/warule-server /usr/local/bin/warule-server
COPY server/web /app/web
ENV WARULE_WEB_DIR=/app/web WARULE_DATA_DIR=/data WARULE_BIND=0.0.0.0:8080
VOLUME /data
EXPOSE 8080/tcp 51820/udp
# WireGuard benötigt: --cap-add NET_ADMIN --sysctl net.ipv4.ip_forward=1 (siehe README)
CMD ["warule-server"]
