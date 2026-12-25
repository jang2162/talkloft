#!/usr/bin/env bash
# 서버 이미지(apps/server/Dockerfile)를 빌드해 띄우고, 빈 볼륨에서 준비되는지와 명령이 도는지 본다.
#
#   scripts/check-server-image.sh
#
# 이 기계의 플랫폼으로 빌드한다. 만든 컨테이너와 볼륨은 끝나면 지우고 이미지(talkloft-server-check)는 남긴다.
set -euo pipefail
cd "$(dirname "$0")/.."

readonly IMAGE=talkloft-server-check
container=

cleanup() {
  if [[ -n $container ]]; then
    docker rm --force --volumes "$container" >/dev/null
  fi
}
trap cleanup EXIT

docker build --file apps/server/Dockerfile --tag "$IMAGE" .
echo "platform: $(docker image inspect "$IMAGE" --format '{{.Os}}/{{.Architecture}}')"

container=$(docker run --detach --publish 127.0.0.1::8787 "$IMAGE")
address=$(docker port "$container" 8787/tcp)
for _ in $(seq 30); do
  if curl --fail --silent --max-time 3 "http://$address/ready" >/dev/null; then
    break
  fi
  sleep 1
done
if ! curl --fail --silent --show-error --max-time 3 "http://$address/health" "http://$address/ready"; then
  docker logs "$container"
  exit 1
fi
echo
docker exec "$container" talkloft-server health
docker exec "$container" talkloft-server config check
docker exec "$container" talkloft-server migrate status
docker stop --time 40 "$container" >/dev/null
[[ $(docker inspect "$container" --format '{{.State.ExitCode}}') == 0 ]]
echo "ok: the server image starts, answers and stops"
