# talkloft-relay 컨테이너 이미지(D-74 「배포」). 동기화 서버와 다른 이미지다. 빌드 맥락은 저장소 뿌리다:
#
#   docker build -f apps/relay/Dockerfile -t talkloft-relay .
#
# 실행 예시는 apps/sync-server/compose.yaml 의 `relay` 서비스, 운영 규칙은 docs/guides/design/relay.md 「릴레이 서버」.
# GPU 가 필요 없다. 오디오가 오가는 길을 줄이려면 추론 서버와 같은 기계·같은 망에 둔다.

# 툴체인 판은 rust-toolchain.toml 과 같게 둔다.
FROM rust:1.99.0-slim-trixie AS build
WORKDIR /src
COPY . .
# BuildKit 캐시 마운트는 쓰지 않는다: 옛 빌더(BuildKit 이 꺼진 docker)에서도 그대로 빌드되게.
RUN cargo build --release --locked -p talkloft-relay \
    && cp target/release/talkloft-relay /talkloft-relay

FROM debian:trixie-slim
# 업스트림이 https(클라우드)면 루트 인증서가 필요하다. rustls 가 OS 인증서를 읽는다.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /data --no-create-home talkloft \
    && mkdir -p /data /config && chown talkloft /data
COPY --from=build /talkloft-relay /usr/local/bin/talkloft-relay
COPY apps/relay/relay.example.yaml /config/relay.yaml
USER talkloft
# /data 는 토큰 해시 SQLite 하나다. 받아쓴 글·오디오는 디스크에 쓰지 않는다(메모리에만).
ENV TALKLOFT_RELAY_DATA_DIR=/data \
    TALKLOFT_RELAY_CONFIG=/config/relay.yaml \
    TALKLOFT_RELAY_LISTEN=0.0.0.0:8790
VOLUME ["/data"]
EXPOSE 8790
HEALTHCHECK --interval=30s --timeout=5s --start-period=5s \
    CMD ["talkloft-relay", "health"]
ENTRYPOINT ["talkloft-relay"]
CMD ["serve"]
