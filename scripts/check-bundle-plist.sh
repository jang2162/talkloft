#!/usr/bin/env bash
# 번들 Info.plist 의 판·번들 식별자·실행 파일 이름이 원본과 같은지 본다(distribution.md 「공개 배포: macOS」). 설정이 합쳐지지
# 않거나 바뀌어도 빌드는 성공한다. 판이 어긋나면 업데이트 판정이 틀어지고, 식별자가 바뀌면 macOS 가 다른 앱으로 봐
# 사용자가 준 권한이 풀린다.
#
#   scripts/check-bundle-plist.sh <Talkloft.app> <판>
#
# 식별자와 실행 파일 이름의 원본은 apps/desktop/src-tauri/tauri.conf.json 이다.
set -euo pipefail

if [[ $# -ne 2 ]]; then
  echo "usage: $0 <Talkloft.app> <version>" >&2
  exit 2
fi
plist="$1/Contents/Info.plist"
version="$2"
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
conf="$repo_root/apps/desktop/src-tauri/tauri.conf.json"

failed=0
expect() {
  local key="$1" want="$2" got
  got="$(plutil -extract "$key" raw -o - "$plist" 2>/dev/null)" || got=""
  if [[ "$got" != "$want" ]]; then
    echo "error: $plist 의 $key 가 '$got' 이다. '$want' 이어야 한다." >&2
    failed=1
  fi
}
expect CFBundleShortVersionString "$version"
expect CFBundleIdentifier "$(plutil -extract identifier raw -o - "$conf")"
expect CFBundleExecutable "$(plutil -extract mainBinaryName raw -o - "$conf")"
exit "$failed"
