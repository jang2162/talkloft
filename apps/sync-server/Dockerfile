# talkloft-sync-server 컨테이너 이미지(D-71 「서버」). 빌드 맥락은 저장소 뿌리다:
#
#   docker build -f apps/sync-server/Dockerfile -t talkloft-sync-server .
#
# 실행 예시는 apps/sync-server/compose.yaml, 운영 규칙은 docs/guides/design/sync.md 「서버 운영」.

# 툴체인 판은 rust-toolchain.toml 과 같게 둔다.
FROM rust:1.99.0-slim-trixie AS build
WORKDIR /src
COPY . .
# BuildKit 캐시 마운트는 쓰지 않는다: 옛 빌더(BuildKit 이 꺼진 docker)에서도 그대로 빌드되게.
RUN cargo build --release --locked -p talkloft-sync-server \
    && cp target/release/talkloft-sync-server /talkloft-sync-server

FROM debian:trixie-slim
RUN useradd --system --uid 10001 --home-dir /data --no-create-home talkloft \
    && mkdir -p /data && chown talkloft /data
COPY --from=build /talkloft-sync-server /usr/local/bin/talkloft-sync-server
USER talkloft
ENV TALKLOFT_SYNC_DATA_DIR=/data \
    TALKLOFT_SYNC_LISTEN=0.0.0.0:8787
VOLUME ["/data"]
EXPOSE 8787
HEALTHCHECK --interval=30s --timeout=5s --start-period=5s \
    CMD ["talkloft-sync-server", "health"]
ENTRYPOINT ["talkloft-sync-server"]
CMD ["serve"]
