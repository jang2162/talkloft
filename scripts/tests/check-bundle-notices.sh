#!/usr/bin/env bash
# scripts/check-bundle-notices.sh 의 시험. 가짜 번들 폴더로 통과·빠짐·다름을 고정하고, 검사 표의 짝이
# tauri.bundle.conf.json 의 bundle.resources 에 모두 있는지 본다(출시 번들은 이 설정으로만 만든다, distribution.md).
#
#   scripts/tests/check-bundle-notices.sh
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/../.." && pwd)"
script="$repo_root/scripts/check-bundle-notices.sh"
conf="$repo_root/apps/desktop/src-tauri/tauri.bundle.conf.json"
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

# 검사 표의 원본으로 가짜 번들을 채운다.
fill() {
  local app=$1
  mkdir -p "$app/Contents/Resources/notices"
  while IFS= read -r pair; do
    cp "$repo_root/${pair#*=}" "$app/Contents/Resources/notices/${pair%%=*}"
  done < <("$script" --list)
}

fill "$work/ok.app"
expect 0 "all notices present" "$script" "$work/ok.app"

fill "$work/missing.app"
rm "$work/missing.app/Contents/Resources/notices/onnxruntime-ThirdPartyNotices.txt"
expect 1 "a missing notice fails" "$script" "$work/missing.app"

fill "$work/changed.app"
printf 'x' >>"$work/changed.app/Contents/Resources/notices/cargo-licenses.txt"
expect 1 "a notice that differs from its source fails" "$script" "$work/changed.app"

# 검사 표의 짝(번들 안 notices/<이름> ← 원본)이 번들 설정에 그대로 있어야 한다. 설정의 원본 경로는 src-tauri 기준이다.
while IFS= read -r pair; do
  name="${pair%%=*}"
  source="${pair#*=}"
  if node -e '
    const [conf, source, target] = process.argv.slice(1);
    const res = require(conf).bundle.resources;
    const path = require("node:path");
    const base = path.dirname(conf);
    const hit = Object.entries(res).some(([from, to]) => to === target && path.resolve(base, from) === path.resolve(base, "../../..", source));
    process.exit(hit ? 0 : 1);
  ' "$conf" "$source" "notices/$name"; then
    passed=$((passed + 1))
  else
    failures=$((failures + 1))
    echo "FAIL: $conf bundle.resources has no \"$source\" -> \"notices/$name\"" >&2
  fi
done < <("$script" --list)

echo "check-bundle-notices tests: $passed passed, $failures failed"
[[ $failures -eq 0 ]]
