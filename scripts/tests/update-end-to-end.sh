#!/usr/bin/env bash
# 앱 업데이트를 실제로 바꿔 띄워 본다(distribution.md 「업데이트를 로컬에서 끝까지 돌리기」).
#   정식 0.0.1 → 시험 0.0.2-preview.1 → 시험 0.0.2-preview.2 → 정식 0.0.2
#
#   scripts/tests/update-end-to-end.sh
#
# 디버그 번들 넷을 만들므로 오래 걸린다. CI 에서 돌지 않는다. 쓰는 앱과 섞이지 않게 식별자(dev.talkloft.updatetest), 임시 HOME,
# 일회용 키, 임시 서명, 이 기계의 서버만 쓴다. 창은 띄우지 않는다: 첫 실행 안내를 마친 것으로 두고, 설정은 CLI 로 바꾸고,
# 자동 확인과 앱을 끝낼 때의 설치로 옮겨 간다. 끝나면 임시 폴더를 지운다(KEEP=1 이면 남긴다).
set -euo pipefail

[[ "$(uname -s)" == "Darwin" ]] || { echo "error: macOS 전용이다." >&2; exit 1; }
root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
id=dev.talkloft.updatetest
# 링크가 없는 경로로 둔다(/tmp 는 바로가기라 앱이 리소스를 찾지 못한다).
work="$(cd "$(mktemp -d)" && pwd -P)"
home="$work/home"
data="$home/Library/Application Support/talkloft/data"
app="$work/Applications/Talkloft.app"
serve="$work/serve"
mkdir -p "$data" "$work/Applications" "$serve"

pid=""
server=""
cleanup() {
  [[ -z "$pid" ]] || kill "$pid" 2>/dev/null || true
  [[ -z "$server" ]] || kill "$server" 2>/dev/null || true
  if [[ -n "${KEEP:-}" ]]; then echo "남긴 폴더: $work"; else rm -rf "$work"; fi
}
trap cleanup EXIT
say() { printf '[update-e2e] %s\n' "$*"; }
die() { printf '[update-e2e] FAIL: %s\n' "$*" >&2; tail -n 25 "$data"/logs/* >&2 2>/dev/null || true; exit 1; }

port="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')"
base="http://127.0.0.1:$port"
export TALKLOFT_UPDATE_RELEASES_API="$base/releases.json"

say "일회용 키와 번들 넷"
password=update-test
pnpm --dir apps/desktop/ui exec tauri signer generate --ci -p "$password" -w "$work/key" >/dev/null
cargo build -q -p talkloft
cli() { "$root/target/debug/talkloft" settings "$@" --data-dir "$data"; }
for version in 0.0.1 0.0.2-preview.1 0.0.2-preview.2 0.0.2; do
  cat >"$work/conf.json" <<EOF
{
  "identifier": "$id",
  "version": "$version",
  "bundle": { "macOS": { "signingIdentity": "-" } },
  "plugins": { "updater": {
    "pubkey": "$(cat "$work/key.pub")",
    "endpoints": ["$base/latest.json"],
    "dangerousInsecureTransportProtocol": true,
    "requireSignedVersion": true
  } }
}
EOF
  env -u APPLE_SIGNING_IDENTITY -u APPLE_CERTIFICATE \
    pnpm --dir apps/desktop/ui bundle --debug --bundles app --config "$work/conf.json" >"$work/build.log" 2>&1 ||
    { tail -n 40 "$work/build.log" >&2; exit 1; }
  mkdir -p "$work/built/$version" "$serve/$version"
  ditto target/debug/bundle/macos/Talkloft.app "$work/built/$version/Talkloft.app"
  # 출시와 같은 스크립트로 묶고 서명한다(시험 버전의 꼴이 그 길을 지나는지도 본다).
  TAURI_SIGNING_PRIVATE_KEY="$(cat "$work/key")" TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$password" \
    TALKLOFT_UPDATER_PUBKEY="$(cat "$work/key.pub")" \
    scripts/macos-updater-artifacts.sh "$work/built/$version/Talkloft.app" "$version" "$serve/$version" "$base/$version" >/dev/null
  say "만듦 $version"
done

python3 -m http.server "$port" --bind 127.0.0.1 --directory "$serve" 2>"$work/server.log" &
server=$!
# publish <정식 채널의 버전> <릴리스 목록의 태그…>
publish() {
  cp "$serve/$1/latest.json" "$serve/latest.json"
  shift
  BASE="$base" python3 -c '
import json, os, sys
print(json.dumps([{"tag_name": "v" + v, "draft": False, "prerelease": "-" in v, "assets": [
    {"name": "latest.json", "browser_download_url": os.environ["BASE"] + "/" + v + "/latest.json"}]} for v in sys.argv[1:]]))' "$@" >"$serve/releases.json"
}
installed() { plutil -extract CFBundleShortVersionString raw -o - "$app/Contents/Info.plist"; }
# 이번 실행의 로그에 <글> 이 나올 때까지.
await() {
  for _ in $(seq "${2:-120}"); do
    if cat "$data"/logs/* 2>/dev/null | grep -E "$1" >/dev/null; then return 0; fi
    sleep 0.5
  done
  die "로그에 없다: $1"
}
# 자동 확인은 하루 한 번이다. 켤 때마다 확인하게 상태 파일을 지운다. 로그도 지워 이번 실행의 것만 본다.
start() {
  rm -rf "$data/updater.json" "$data/logs"
  open -g -n --env HOME="$home" --env TALKLOFT_ALLOW_DEV_UPDATE=1 "$app"
  for _ in $(seq 60); do
    pid="$(pgrep -f "^$app/Contents/MacOS/talkloft-app$" | head -1 || true)"
    [[ -z "$pid" ]] || return 0
    sleep 0.5
  done
  die "앱이 뜨지 않았다"
}
# 메뉴의 「종료」와 같은 길로 끝낸다(받아 둔 업데이트는 이때 설치된다).
stop() {
  osascript -l JavaScript -e "ObjC.import('AppKit'); \$.NSRunningApplication.runningApplicationWithProcessIdentifier($pid).terminate" >/dev/null
  for _ in $(seq 60); do
    kill -0 "$pid" 2>/dev/null || { pid=""; return 0; }
    sleep 0.5
  done
  die "앱이 끝나지 않았다"
}
# channel <stable|preview>: 도는 앱이 2초 안에 알아챈다.
channel() {
  { cat "$work/config.base.yaml"; printf '\nupdates:\n  auto_check: true\n  channel: %s\n' "$1"; } >"$work/config.yaml"
  cli import "$work/config.yaml" --yes >"$work/import.log" 2>&1 || { cat "$work/import.log" >&2; die "설정을 쓰지 못했다"; }
}
expect() { [[ "$(installed)" == "$1" ]] || die "$2: 설치된 버전이 $(installed) 이다. $1 이어야 한다"; say "$2: $1"; }

ditto "$work/built/0.0.1/Talkloft.app" "$app"
echo '{"version":1,"completed":true,"completed_at_ms":1,"steps":[]}' >"$data/onboarding.json"

publish 0.0.1 0.0.1 0.0.2-preview.1
start
await "settings|hotkeys|ready|started" 60
stop
cli export --output "$work/export" --only config >/dev/null
cp "$work/export/config.yaml" "$work/config.base.yaml"
channel stable
cli export --output "$work/before" --only profiles,dictionary >/dev/null

start
await "update check: up to date"
expect 0.0.1 "정식은 시험 버전을 받지 않는다"

channel preview
await "channel=Preview.*update found|update found.*channel=Preview"
await "update downloaded and verified"
stop
expect 0.0.2-preview.1 "정식 → 시험"

publish 0.0.1 0.0.2-preview.1 0.0.1 0.0.2-preview.2
start
await "update downloaded and verified"
channel stable
await "update check: up to date"
stop
expect 0.0.2-preview.1 "받아 둔 시험 버전을 버리고, 판을 내리지 않는다"

channel preview
cp "$serve/0.0.2-preview.2/Talkloft_0.0.2-preview.2_aarch64.app.tar.gz" "$work/good.tar.gz"
python3 -c '
import sys
p = sys.argv[1]; b = bytearray(open(p, "rb").read()); b[len(b) // 2] ^= 1; open(p, "wb").write(b)' \
  "$serve/0.0.2-preview.2/Talkloft_0.0.2-preview.2_aarch64.app.tar.gz"
start
await "update download rejected.*bad_signature|bad_signature.*update download rejected"
stop
expect 0.0.2-preview.1 "바뀐 묶음은 설치하지 않는다"

cp "$work/good.tar.gz" "$serve/0.0.2-preview.2/Talkloft_0.0.2-preview.2_aarch64.app.tar.gz"
start
await "update downloaded and verified"
stop
expect 0.0.2-preview.2 "시험 → 시험"

publish 0.0.2 0.0.2-preview.2 0.0.2 0.0.2-preview.1
channel stable
start
await "update downloaded and verified"
stop
expect 0.0.2 "시험 → 정식"

start
await "update check: up to date"
stop
cli export --output "$work/after" --only profiles,dictionary >/dev/null
diff -r "$work/before" "$work/after" || die "자료가 달라졌다"
say "통과: 프로필과 사전은 그대로다"
