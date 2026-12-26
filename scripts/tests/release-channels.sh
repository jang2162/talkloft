#!/usr/bin/env bash
# 시험 버전이 정식 채널을 건드리지 않는지 본다: 태그 판정(scripts/release-version.sh)과 release.yml 의 Release 만들기 스텝.
#
#   scripts/tests/release-channels.sh
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/../.." && pwd)"
script="$repo_root/scripts/release-version.sh"
workflow="$repo_root/.github/workflows/release.yml"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

passed=0
failures=0
check() {
  local label=$1 got=$2 want=$3
  if [[ "$got" == "$want" ]]; then
    passed=$((passed + 1))
  else
    failures=$((failures + 1))
    printf 'FAIL: %s\n--- got\n%s\n--- want\n%s\n' "$label" "$got" "$want" >&2
  fi
}
verdict() { "$script" "$@" 2>/dev/null || echo refused; }

check "정식" "$(verdict 0.6.0 v0.6.0)" false
check "시험" "$(verdict 0.6.0-preview.1 v0.6.0-preview.1)" true
check "두 자리 시험 번호" "$(verdict 0.6.0-preview.10 v0.6.0-preview.10)" true
check "태그 없이(시험 실행)" "$(verdict 0.6.0-preview.1)" true
for bad in 1.0.0 0.6 0.06.0 0.6.0-rc.1 0.6.0-preview 0.6.0-preview.01 0.6.0-preview.1+x 0.6.0-preview.1.2; do
  check "받지 않는 꼴 $bad" "$(verdict "$bad" "v$bad")" refused
done
check "버전과 다른 태그" "$(verdict 0.6.0 v0.6.0-preview.1)" refused
check "시험 버전에 정식 태그" "$(verdict 0.6.0-preview.1 v0.6.0)" refused

# `Create draft release` 스텝의 글을 그대로 꺼내 가짜 gh 로 돌린다.
awk '/- name: Create draft release/ {step=1} step && /run: \|/ {body=1; next} body && /^ {0,9}[^ ]/ {exit} body {sub(/^ {10}/, ""); print}' \
  "$workflow" >"$work/step.sh"
[[ -s "$work/step.sh" ]] || { echo "FAIL: release.yml 에서 스텝을 찾지 못했다" >&2; exit 1; }
mkdir "$work/bin" "$work/dist"
touch "$work/dist/latest.json"
# `gh release view` 는 앞서 있던 초안($EXISTING)이나 만든 것을 보인다. 부른 것은 calls 에 남긴다.
cat >"$work/bin/gh" <<'GH'
#!/usr/bin/env bash
echo "$*" >>calls
case "$*" in
  "release view"*isDraft*) [[ -n "${EXISTING:-}" ]] && echo "$EXISTING" || exit 1 ;;
  "release view"*isPrerelease*) echo "$SHOWN" ;;
  "release view"*assets*) echo latest.json ;;
esac
GH
chmod +x "$work/bin/gh"
# run <이미 있는 초안> <PRERELEASE> <GitHub 가 보이는 prerelease>
run() {
  (cd "$work" && rm -f calls && EXISTING=$1 PRERELEASE=$2 SHOWN=$3 TAG=v0 PATH="$work/bin:$PATH" bash -eo pipefail step.sh) >/dev/null 2>&1 && echo ok || echo failed
}
called() { grep -cE -- "$1" "$work/calls" || true; }

check "시험 버전 초안" "$(run "" true true)" ok
check "시험 버전은 prerelease 로 만든다" "$(called '^release create .*--draft .*--prerelease( |$)')" 1
check "정식 초안" "$(run "" false false)" ok
check "정식은 prerelease 가 아니다" "$(called '--prerelease( |$)|--prerelease=true')" 0
check "이어 올리는 시험 버전 초안" "$(run true true true)" ok
check "이어 올릴 때도 표시를 맞춘다" "$(called '^release edit .*--prerelease=true')" 1
check "표시가 다르면 실패한다" "$(run "" true false)" failed
check "이미 게시한 것은 건드리지 않는다" "$(run false true true)" failed
check "게시한 것에 올리지 않는다" "$(called '^release (upload|edit|create)')" 0

echo "release-channels tests: $passed passed, $failures failed"
[[ $failures -eq 0 ]]
