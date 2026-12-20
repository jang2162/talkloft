#!/usr/bin/env bash
# scripts/check-bundle-plist.sh 의 시험. 가짜 번들의 Info.plist 로 본다.
#
#   scripts/tests/check-bundle-plist.sh
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/../.." && pwd)"
script="$repo_root/scripts/check-bundle-plist.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

passed=0
failures=0
# expect <끝 값> <이름> <판> <식별자> <실행 파일>
expect() {
  local want=$1 label=$2 got=0
  mkdir -p "$work/Talkloft.app/Contents"
  plutil -create xml1 "$work/Talkloft.app/Contents/Info.plist"
  [[ -z "$3" ]] || plutil -insert CFBundleShortVersionString -string "$3" "$work/Talkloft.app/Contents/Info.plist"
  plutil -insert CFBundleIdentifier -string "$4" "$work/Talkloft.app/Contents/Info.plist"
  plutil -insert CFBundleExecutable -string "$5" "$work/Talkloft.app/Contents/Info.plist"
  "$script" "$work/Talkloft.app" 9.8.7 >"$work/out" 2>&1 || got=1
  if [[ $got -eq $want ]]; then
    passed=$((passed + 1))
  else
    failures=$((failures + 1))
    echo "FAIL: $label (exit $got, want $want)" >&2
    cat "$work/out" >&2
  fi
  rm -rf "$work/Talkloft.app"
}
expect 0 "모두 같으면 통과한다" 9.8.7 dev.talkloft.desktop talkloft-app
expect 1 "판이 다르면 실패한다" 9.8.6 dev.talkloft.desktop talkloft-app
expect 1 "판이 없으면 실패한다" "" dev.talkloft.desktop talkloft-app
expect 1 "식별자가 다르면 실패한다" 9.8.7 dev.talkloft.other talkloft-app
expect 1 "실행 파일 이름이 다르면 실패한다" 9.8.7 dev.talkloft.desktop Talkloft
if "$script" "$work/missing.app" 9.8.7 >/dev/null 2>&1; then
  failures=$((failures + 1))
  echo "FAIL: 번들이 없으면 실패한다" >&2
else
  passed=$((passed + 1))
fi

echo "check-bundle-plist tests: $passed passed, $failures failed"
[[ $failures -eq 0 ]]
