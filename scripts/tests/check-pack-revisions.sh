#!/usr/bin/env bash
# scripts/check-pack-revisions.sh 의 시험. 임시 저장소를 만들어 PR 모드와 push 모드(--range)의 경우를 고정한다.
#
#   scripts/tests/check-pack-revisions.sh
#
# 저장소 밖 임시 폴더에서만 git 을 돌리고, 끝나면 지운다.
set -euo pipefail

script="$(cd "$(dirname "$0")/.." && pwd)/check-pack-revisions.sh"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.invalid
export GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test@example.invalid
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null

passed=0
failures=0

# 팩 파일을 쓴다: write_pack <id> <revision> <rule text>
write_pack() {
  mkdir -p "packs/$1"
  printf 'format: 1\nid: %s\nrevision: %s\nchangelog:\n  - { revision: %s, note: "x" }\nprompt:\n  rules: ["%s"]\n' \
    "$1" "$2" "$2" "$3" >"packs/$1/pack.yaml"
}

commit() {
  git add -A packs
  git commit -q --allow-empty -m "$1"
  git rev-parse HEAD
}

# 브랜치에서 한 커밋을 만들고 main 에 --no-ff 로 병합한다(이 저장소의 로컬 병합과 같은 꼴). 병합 커밋을 돌려준다.
merge_change() {
  local name=$1 rev=$2 rule=$3
  git checkout -q -b "$name" main
  write_pack en "$rev" "$rule"
  commit "$name" >/dev/null
  git checkout -q main
  git merge -q --no-ff -m "Merge $name" "$name"
  git rev-parse HEAD
}

new_repo() {
  rm -rf "$work/repo"
  mkdir "$work/repo"
  cd "$work/repo"
  git init -q -b main
  write_pack en 1 "first"
  commit "first" >/dev/null
}

# expect <0|1> <name> <출력에 있어야 할 글> <args…>. 종료 코드와 함께 출력을 본다 — 건너뛰기도 종료 0 이라 코드만으로는
# 검사가 돌았는지 알 수 없다.
expect() {
  local want=$1 name=$2 needle=$3 got=0 out
  shift 3
  out=$("$script" "$@" 2>&1) || got=$?
  if [ "$got" = "$want" ] && [[ "$out" == *"$needle"* ]]; then
    passed=$((passed + 1))
    echo "ok   $name"
  else
    failures=$((failures + 1))
    echo "FAIL $name (exit $got, wanted $want; output should contain: $needle)"
    printf '%s\n' "$out" | sed 's/^/     /'
  fi
}

# --- PR 모드 ---
new_repo
base=$(git rev-parse HEAD)
expect 0 "pr: unchanged pack" "consistent with" "$base"
write_pack en 1 "edited"
expect 1 "pr: changed pack without a revision bump" "expected 2" "$base"
write_pack en 2 "edited"
expect 0 "pr: changed pack with revision + 1" "revision 1 -> 2" "$base"
write_pack en 3 "edited"
expect 1 "pr: revision raised by 2" "expected 2" "$base"
git checkout -q -- packs
write_pack xx 2 "new"
expect 1 "pr: new pack not starting at 1" "starts at revision 1" "$base"
write_pack xx 1 "new"
expect 0 "pr: new pack at revision 1" "new pack, revision 1" "$base"
rm -rf packs/xx

# --- push 모드: 병합 둘을 한 번에 push(1→2→3) — 한 번에 비교하면 거짓 실패하던 경우 ---
new_repo
before=$(git rev-parse HEAD)
merge_change a 2 "second" >/dev/null
after=$(merge_change b 3 "third")
expect 0 "push: two merges each raising by 1 (1->2->3)" "checked 2 commit(s)" --range "$before" "$after"

# --- push 모드: A 가 올리고 B 는 안 올리고 바꿈 — 한 번에 비교하면 거짓 통과하던 경우 ---
new_repo
before=$(git rev-parse HEAD)
merge_change a 2 "second" >/dev/null
after=$(merge_change b 2 "changed again")
expect 1 "push: second merge changes the pack without a bump" "expected 3" --range "$before" "$after"

# --- push 모드: before 가 0 SHA(새 브랜치) ---
new_repo
expect 0 "push: zero before SHA is skipped" "nothing to compare" --range 0000000000000000000000000000000000000000 "$(git rev-parse HEAD)"

# --- push 모드: force push(before 가 after 의 조상이 아님) ---
new_repo
root=$(git rev-parse HEAD)
before=$(merge_change a 2 "second")
git checkout -q -B main "$root"
git branch -q -D a
good=$(merge_change c 2 "rewritten")
expect 0 "push: force push checks from the merge-base (good history)" "checked 1 commit(s)" --range "$before" "$good"
git checkout -q -B main "$root"
git branch -q -D c
bad=$(merge_change d 1 "rewritten without bump")
expect 1 "push: force push checks from the merge-base (bad history)" "expected 2" --range "$before" "$bad"

# --- push 모드: 얕은 클론이면 이력을 받아 와 본다 ---
new_repo
before=$(git rev-parse HEAD)
merge_change a 2 "second" >/dev/null
after=$(merge_change b 3 "third")
git clone -q --depth=1 --no-local "file://$work/repo" "$work/shallow"
cd "$work/shallow"
expect 0 "push: shallow clone is unshallowed first" "checked 2 commit(s)" --range "$before" "$after"
cd "$work/repo"
rm -rf "$work/shallow"

echo "check-pack-revisions: $passed passed, $failures failed"
[ "$failures" -eq 0 ]
