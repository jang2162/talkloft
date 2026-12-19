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
kind="$repo_root/scripts/codesign-kind.sh"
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

# --- 서명 종류 판정(scripts/codesign-kind.sh) ---------------------------------------
# 출시 스크립트는 Developer ID 로 서명한 번들만 자동 업데이트로 내보낸다. 아래 출력은 실제 `codesign -dvv` 의 꼴이다
# (Developer ID 는 /Applications 의 공증 앱, 임시 서명은 `codesign -s -` 한 번들에서 옮겼다).
kind_is() {
  local want=$1 got
  got="$("$kind" <<<"$2")"
  [[ "$got" == "$want" ]] || { echo "  got $got" >&2; return 1; }
}
developer_id_dvv='Executable=/Applications/Example.app/Contents/MacOS/Example
Identifier=com.example.app
Format=app bundle with Mach-O thin (arm64)
CodeDirectory v=20500 size=637 flags=0x10000(runtime) hashes=9+7 location=embedded
Signature size=8974
Authority=Developer ID Application: Example LLC (ABCDE12345)
Authority=Developer ID Certification Authority
Authority=Apple Root CA
Timestamp=Dec 2, 2026 at 7:53:47 PM
Notarization Ticket=stapled
TeamIdentifier=ABCDE12345'
# 같은 앱의 `-dv` 출력: Authority 줄이 없다(예전 출시 스크립트가 이것으로 판정해 서명한 판도 건너뛰었다).
developer_id_dv="$(grep -v -e '^Authority=' -e '^Timestamp=' -e '^Signature size=' <<<"$developer_id_dvv")"
adhoc_dvv='Executable=/tmp/X.app/Contents/MacOS/x
Identifier=t.x
CodeDirectory v=20400 size=284 flags=0x2(adhoc) hashes=3+3 location=embedded
Signature=adhoc
TeamIdentifier=not set'
apple_development_dvv='Executable=/tmp/X.app/Contents/MacOS/x
Signature size=4797
Authority=Apple Development: someone@example.com (ABCDE12345)
Authority=Apple Worldwide Developer Relations Certification Authority
Authority=Apple Root CA'
# 잎이 아닌 줄에만 「Developer ID Application」이 든 꼴(잎 인증서가 다른 것)은 Developer ID 가 아니다.
other_leaf_dvv='Authority=Apple Development: someone@example.com (ABCDE12345)
Authority=Developer ID Application: Example LLC (ABCDE12345)'
check "Developer ID 서명(-dvv)은 developer_id" kind_is developer_id "$developer_id_dvv"
check "Developer ID 서명이라도 -dv 출력이면 developer_id 가 아니다(Authority 없음)" kind_is other "$developer_id_dv"
check "임시 서명은 adhoc" kind_is adhoc "$adhoc_dvv"
check "Apple Development 인증서는 other" kind_is other "$apple_development_dvv"
check "첫 Authority(잎)만 본다" kind_is other "$other_leaf_dvv"
check "서명 없음·읽지 못함은 other" kind_is other "code object is not signed at all"
# 출시 스크립트가 판정에 넘기는 것이 -dvv 출력인지(Developer ID 로 서명한 번들은 CI 에 없어 그 갈래를 직접 돌리지 못한다).
uses_dvv() { grep -qF "codesign -dvv \"\$app\"" "$release" && ! grep -qF "codesign -dv \"\$app\"" "$release"; }
check "출시 스크립트는 codesign -dvv 출력으로 판정한다" uses_dvv
# 실제 codesign: 가짜 번들을 임시 서명하면 adhoc 이다.
signed="$work/signed/Talkloft.app"
mkdir -p "$(dirname "$signed")"
cp -R "$app" "$signed"
cp /bin/echo "$signed/Contents/MacOS/talkloft-app"
printf '<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>talkloft-app</string><key>CFBundleIdentifier</key><string>dev.talkloft.test</string></dict></plist>' >"$signed/Contents/Info.plist"
codesign --force --sign - "$signed" 2>/dev/null
check "실제 임시 서명 번들의 codesign -dvv 는 adhoc" kind_is adhoc "$(codesign -dvv "$signed" 2>&1)"

# --- 시험 키로 만들기 ----------------------------------------------------------------
if [[ ! -x "$tauri" ]]; then
  echo "error: $tauri 가 없다. 먼저 pnpm install 을 돌린다." >&2
  exit 1
fi
"$tauri" signer generate --ci -p test-password -w "$work/key/test.key" >/dev/null
key="$(cat "$work/key/test.key")"
pubkey="$(cat "$work/key/test.key.pub")"
expect 1 "앱의 공개키와 짝이 아닌 키로 서명하면 실패한다" env TAURI_SIGNING_PRIVATE_KEY="$key" TAURI_SIGNING_PRIVATE_KEY_PASSWORD=test-password \
  "$script" "$app" 9.8.7 "$work/other-key" "$base/"
check "짝이 아니라고 알린다" grep -q "짝이 아니다" "$work/out"
check "짝이 아니면 latest.json 을 만들지 않는다" test ! -e "$work/other-key/latest.json"
expect 0 "시험 키로 산출물을 만든다" env TAURI_SIGNING_PRIVATE_KEY="$key" TAURI_SIGNING_PRIVATE_KEY_PASSWORD=test-password \
  TALKLOFT_UPDATER_PUBKEY="$pubkey" "$script" "$app" 9.8.7 "$work/dist" "$base/"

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

# 서명 확인기: 파일이 바뀌었거나 판이 다르면 실패한다.
verify() { node "$repo_root/scripts/verify-updater-signature.mjs" "$@"; }
expect 0 "맞는 서명은 통과한다" verify "$tarball" "$tarball.sig" 9.8.7 "$pubkey"
expect 1 "서명한 판이 다르면 실패한다" verify "$tarball" "$tarball.sig" 9.8.8 "$pubkey"
cp "$tarball" "$work/changed"
printf 'x' >>"$work/changed"
expect 1 "파일이 바뀌었으면 실패한다" verify "$work/changed" "$tarball.sig" 9.8.7 "$pubkey"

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
