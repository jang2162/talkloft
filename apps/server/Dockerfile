# talkloft-server 컨테이너 이미지(D-91): 동기화와 모델 릴레이를 한 프로세스로 연다. 빌드 맥락은 저장소 뿌리다:
#
#   docker build -f apps/server/Dockerfile -t talkloft-server .
#
# 실행 예시는 apps/server/compose.yaml, 운영 규칙은 docs/guides/design/server.md. GPU 가 필요 없다.

# 콘솔 화면(apps/server/ui). node·pnpm 판은 mise.toml 과 같게 둔다. --ignore-scripts 는 루트 prepare(guideline apply)를
# 부르지 않게 한다.
FROM node:24.21.0 AS ui
WORKDIR /src
RUN npm install --global pnpm@10.33.0
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
COPY apps/desktop/ui/package.json apps/desktop/ui/
COPY apps/server/ui/ apps/server/ui/
RUN pnpm install --frozen-lockfile --ignore-scripts --filter talkloft-server-ui \
    && pnpm --filter talkloft-server-ui build

# 툴체인 판은 rust-toolchain.toml 과 같게 둔다.
FROM rust:1.99.0-slim-trixie AS build
WORKDIR /src
COPY . .
COPY --from=ui /src/apps/server/ui/dist apps/server/ui/dist
# 화면 없는 서버 이미지를 만들지 않는다(build.rs).
ENV TALKLOFT_REQUIRE_UI=1
# BuildKit 캐시 마운트는 쓰지 않는다: 옛 빌더(BuildKit 이 꺼진 docker)에서도 그대로 빌드되게.
RUN cargo build --release --locked -p talkloft-server \
    && cp target/release/talkloft-server /talkloft-server

FROM debian:trixie-slim
# 릴레이의 업스트림이 https(클라우드)면 루트 인증서가 필요하다. rustls 가 OS 인증서를 읽는다.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /data --no-create-home talkloft \
    && mkdir -p /data && chown talkloft /data
COPY --from=build /talkloft-server /usr/local/bin/talkloft-server
USER talkloft
# /data 에는 계정 DB(server.db)와 릴레이 설정(relay/)이 든다. 받아쓴 글·오디오는 디스크에 쓰지 않는다(메모리에만).
ENV TALKLOFT_DATA_DIR=/data \
    TALKLOFT_LISTEN=0.0.0.0:8787
VOLUME ["/data"]
EXPOSE 8787 8788
HEALTHCHECK --interval=30s --timeout=5s --start-period=5s \
    CMD ["talkloft-server", "health"]
ENTRYPOINT ["talkloft-server"]
CMD ["serve"]
