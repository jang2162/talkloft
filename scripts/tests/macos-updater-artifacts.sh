#!/usr/bin/env bash
# scripts/macos-updater-artifacts.sh 와 출시 스크립트 updater 단계의 시험(distribution.md 「출시 빌드 과정」).
# 비밀값이 없으면 건너뛰고, 일부만 있으면 실패하고, 시험 전용 키로는 업데이터가 읽는 꼴의 산출물을 만드는지 본다.
# 가짜 번들(빈 실행 파일)과 그 자리에서 만든 시험 키를 쓴다 — 실제 업데이터 키·앱 빌드는 쓰지 않는다.
#
#   scripts/tests/macos-updater-artifacts.sh
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/../.." && pwd)"
script="$repo_root/scripts/macos-updater-artifacts.sh"
release="$repo_root/scripts/macos-release-build.sh"
tauri="$repo_root/apps/desktop/ui/node_modules/.bin/tauri"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

passed=0
failures=0
expect() {
  local want=$1 label=$2
  shift 2
  if "$@" >"$work/out" 2>&1; then got=0; else got=1; fi
  if [[ $got -eq $want ]]; then
    passed=$((passed + 1))
  else
    failures=$((failures + 1))
    echo "FAIL: $label (exit $got, want $want)" >&2
    cat "$work/out" >&2
  fi
}
check() {
  local label=$1
  shift
  if "$@"; then
    passed=$((passed + 1))
  else
    failures=$((failures + 1))
    echo "FAIL: $label" >&2
  fi
}

app="$work/bundle/Talkloft.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
printf '#!/bin/sh\n' >"$app/Contents/MacOS/talkloft-app"
chmod +x "$app/Contents/MacOS/talkloft-app"
printf 'notice\n' >"$app/Contents/Resources/notice.txt"
base="https://example.invalid/releases/download/v9.8.7"

# --- 비밀값 없음·일부만 -----------------------------------------------------------
run_without_secrets() {
  env -u TAURI_SIGNING_PRIVATE_KEY -u TAURI_SIGNING_PRIVATE_KEY_PASSWORD "$@"
}
expect 0 "비밀키가 없으면 건너뛴다" run_without_secrets "$script" "$app" 9.8.7 "$work/none" "$base"
check "건너뛰면 아무 파일도 만들지 않는다" test ! -e "$work/none/latest.json" -a ! -e "$work/none/Talkloft_9.8.7_aarch64.app.tar.gz"
check "건너뛴 까닭을 알린다" grep -q "TAURI_SIGNING_PRIVATE_KEY 가 없어" "$work/out"
expect 1 "암호만 있으면 실패한다" env -u TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD=x "$script" "$app" 9.8.7 "$work/none" "$base"

# 출시 스크립트의 updater 단계: 비밀값이 없으면 번들 없이도 건너뛰고 0 으로 끝난다. 일부만이면 실패한다.
expect 0 "출시 스크립트 updater 단계: 비밀값 없이 건너뛴다" run_without_secrets env TALKLOFT_RELEASE_STEP=updater "$release"
check "출시 스크립트가 건너뛴 까닭을 알린다" grep -q "자동 업데이트 산출물" "$work/out"
expect 1 "출시 스크립트: 비밀키만 있으면 실패한다" env -u TAURI_SIGNING_PRIVATE_KEY_PASSWORD TAURI_SIGNING_PRIVATE_KEY=x TALKLOFT_RELEASE_STEP=updater "$release"
expect 1 "출시 스크립트: 암호만 있으면 실패한다" env -u TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD=x TALKLOFT_RELEASE_STEP=updater "$release"

# --- 시험 키로 만들기 ----------------------------------------------------------------
if [[ ! -x "$tauri" ]]; then
  echo "error: $tauri 가 없다. 먼저 pnpm install 을 돌린다." >&2
  exit 1
fi
"$tauri" signer generate --ci -p test-password -w "$work/key/test.key" >/dev/null
key="$(cat "$work/key/test.key")"
expect 0 "시험 키로 산출물을 만든다" env TAURI_SIGNING_PRIVATE_KEY="$key" TAURI_SIGNING_PRIVATE_KEY_PASSWORD=test-password \
  "$script" "$app" 9.8.7 "$work/dist" "$base/"

tarball="$work/dist/Talkloft_9.8.7_aarch64.app.tar.gz"
check ".app.tar.gz 가 있다" test -s "$tarball"
check ".sig 가 있다" test -s "$tarball.sig"
check "latest.json 이 있다" test -s "$work/dist/latest.json"
entries="$(tar -tzf "$tarball")"
all_under_app() { ! grep -qv "^Talkloft.app" <<<"$1"; }
no_appledouble() { ! grep -q '/\._' <<<"$1"; }
sig_has_version() { base64 --decode <"$1" | grep -q "^trusted comment: .*version:9.8.7\$"; }
is_rfc3339() { [[ "$1" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$ ]]; }
check "묶음의 모든 경로가 Talkloft.app 아래다" all_under_app "$entries"
check "실행 파일이 들어 있다" grep -q "^Talkloft.app/Contents/MacOS/talkloft-app$" <<<"$entries"
check "AppleDouble(._*) 파일이 없다" no_appledouble "$entries"
check "서명의 신뢰 주석에 판이 든다" sig_has_version "$tarball.sig"

manifest="$work/dist/latest.json"
field() { node -e 'const m = JSON.parse(require("fs").readFileSync(process.argv[1], "utf8")); console.log(eval("m." + process.argv[2]))' "$manifest" "$1"; }
check "latest.json 의 판" test "$(field version)" = "9.8.7"
check "latest.json 의 주소(끝 / 를 하나로)" test "$(field 'platforms["darwin-aarch64"].url')" = "$base/Talkloft_9.8.7_aarch64.app.tar.gz"
check "latest.json 의 서명이 .sig 내용과 같다" test "$(field 'platforms["darwin-aarch64"].signature')" = "$(tr -d '\n' <"$tarball.sig")"
check "latest.json 의 pub_date 는 RFC 3339" is_rfc3339 "$(field pub_date)"

# 번들이 아니면 실패한다.
expect 1 "Talkloft.app 이 아니면 실패한다" env TAURI_SIGNING_PRIVATE_KEY="$key" TAURI_SIGNING_PRIVATE_KEY_PASSWORD=test-password \
  "$script" "$work/bundle" 9.8.7 "$work/dist2" "$base"

echo "macos-updater-artifacts tests: $passed passed, $failures failed"
[[ $failures -eq 0 ]]
