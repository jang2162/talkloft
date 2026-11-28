#!/usr/bin/env bash
# packs/<id>/pack.yaml 이 바뀌면 revision 이 정확히 1 올랐는지 본다(D-76 「기여 안내와 기여 검증」).
#
#   scripts/check-pack-revisions.sh <base-commit>            # PR: 작업 트리를 기준 커밋과 한 번 비교한다
#   scripts/check-pack-revisions.sh --range <before> <after> # push: before..after 의 first-parent 커밋마다 부모와 비교한다
#
# 한 번 비교할 때의 규칙:
# - 바뀐 팩(주석 한 줄이라도 바이트가 다르면)은 revision 이 이전 값 + 1 이어야 한다.
# - 새 팩은 revision 1 로 시작한다. 지운 팩과 바뀌지 않은 팩은 보지 않는다.
# changelog 에 지금 revision 의 줄이 있는지는 로더(parse_pack)가 본다(crates/core/tests/language_packs.rs).
#
# push 모드: 이 저장소는 로컬에서 병합한 뒤 한 번에 push 하므로 push 하나에 병합이 여럿 묶인다. 그래서 before 와 after 를
# 한 번에 비교하지 않고(1→2→3 을 묶어 올리면 거짓 실패, 한 병합이 올리고 다음 병합이 안 올리면 거짓 통과)
# `git rev-list --first-parent before..after` 의 커밋 하나하나를 그 첫 부모와 비교한다 — 병합 커밋이면 그 병합 전체다.
# - before 가 0 SHA(새 브랜치)면 비교할 것이 없어 건너뛴다.
# - force push(before 가 after 의 조상이 아님)도 `before..after` 그대로다 — merge-base 뒤의 커밋이 그 범위다.
# - before 를 받아 올 수 없으면 실패한다(검사를 건너뛴 push 가 통과로 보이지 않게).
# - 빨리 감기(fast-forward)로 들어온 여러 커밋은 커밋마다 본다. 팩을 바꾸는 브랜치는 --no-ff 로 병합하거나 커밋 하나에
#   revision 까지 담는다(packs/README.md).
# 기준 커밋이 로컬에 없으면(얕은 체크아웃) PR 모드는 그 커밋 하나를, push 모드는 전체 이력을 받아 온다.
set -euo pipefail

usage() {
  echo "usage: scripts/check-pack-revisions.sh <base-commit> | --range <before> <after>" >&2
  exit 2
}

cd "$(git rev-parse --show-toplevel)"

# 맨 위 `revision:` 줄의 값. changelog 안의 `{ revision: 1, … }` 는 줄 머리가 아니라 걸리지 않는다.
revision_of() {
  sed -n 's/^revision:[[:space:]]*\([0-9][0-9]*\)[[:space:]]*\(#.*\)\{0,1\}$/\1/p'
}

# 커밋의 파일 내용(없으면 실패). 두 번째 인자가 빈 문자열이면 작업 트리.
show() {
  local ref=$1 file=$2
  if [ -z "$ref" ]; then
    cat "$file"
  else
    git show "$ref:$file"
  fi
}

exists() {
  local ref=$1 file=$2
  if [ -z "$ref" ]; then
    [ -f "$file" ]
  else
    git cat-file -e "$ref:$file" 2>/dev/null
  fi
}

# new 쪽(빈 문자열 = 작업 트리)에 있는 팩 파일 목록.
pack_files() {
  local ref=$1
  if [ -z "$ref" ]; then
    for f in packs/*/pack.yaml; do [ -f "$f" ] && echo "$f"; done
  else
    git ls-tree -r --name-only "$ref" -- packs | grep -E '^packs/[^/]+/pack\.yaml$' || true
  fi
}

failed=0

# old(커밋) → new(커밋, 빈 문자열이면 작업 트리) 한 번 비교. label 은 출력 머리.
check_pair() {
  local old=$1 new=$2 label=$3 file rev_new rev_old
  while IFS= read -r file; do
    [ -n "$file" ] || continue
    rev_new=$(show "$new" "$file" | revision_of)
    if [ -z "$rev_new" ]; then
      echo "error: $label $file: no top-level 'revision: <number>' line" >&2
      failed=1
      continue
    fi
    if [ -z "$old" ] || ! exists "$old" "$file"; then
      if [ "$rev_new" != 1 ]; then
        echo "error: $label $file: a new pack starts at revision 1 (found $rev_new)" >&2
        failed=1
      else
        echo "$label $file: new pack, revision 1"
      fi
      continue
    fi
    if show "$old" "$file" | cmp -s - <(show "$new" "$file"); then
      continue
    fi
    rev_old=$(show "$old" "$file" | revision_of)
    if [ -z "$rev_old" ]; then
      echo "error: $label $file: no top-level revision line in the previous version" >&2
      failed=1
    elif [ "$rev_new" -ne $((rev_old + 1)) ]; then
      echo "error: $label $file: content changed but revision is $rev_new (expected $((rev_old + 1)))." >&2
      echo "       Raise 'revision' by 1 and add a changelog line for it." >&2
      failed=1
    else
      echo "$label $file: changed, revision $rev_old -> $rev_new"
    fi
  done < <(pack_files "$new")
}

have_commit() {
  git cat-file -e "$1^{commit}" 2>/dev/null
}

if [ "${1:-}" = "--range" ]; then
  [ $# -eq 3 ] || usage
  before=$2
  after=$3
  if [ -z "$before" ] || [ "$before" = 0000000000000000000000000000000000000000 ]; then
    echo "no previous commit (new branch); nothing to compare"
    exit 0
  fi
  if [ "$(git rev-parse --is-shallow-repository)" = true ]; then
    git fetch --no-tags --quiet --unshallow origin
  fi
  if ! have_commit "$before"; then
    # force push 로 사라진 커밋은 이름으로 받아 온다(GitHub 은 도달할 수 없는 커밋도 SHA 로 준다).
    git fetch --no-tags --quiet origin "$before" || true
  fi
  # 비교할 커밋이 없으면 건너뛰지 않고 실패한다. 건너뛰면 검사가 돌지 않은 push 가 통과로 보인다.
  have_commit "$before" || { echo "error: previous commit $before is not available" >&2; exit 1; }
  have_commit "$after" || { echo "error: $after is not in this repository" >&2; exit 1; }
  # force push 여도 `before..after` 는 merge-base 뒤의 커밋(after 에서 닿고 before 에서 닿지 않는 것)이라 따로 셈하지 않는다.
  # 공통 이력이 없으면 after 의 이력 전부를 본다.
  if ! git merge-base --is-ancestor "$before" "$after"; then
    echo "force push: $before is not an ancestor of $after; checking the commits after their merge-base"
  fi
  start=$before
  count=0
  while IFS= read -r commit; do
    count=$((count + 1))
    parent=$(git rev-parse --verify --quiet "$commit^1" || true)
    check_pair "$parent" "$commit" "$(git rev-parse --short "$commit"):"
  done < <(git rev-list --first-parent --reverse "$start..$after")
  echo "checked $count commit(s) in $start..$after"
  exit "$failed"
fi

[ $# -eq 1 ] || usage
base=$1
if ! have_commit "$base"; then
  git fetch --no-tags --quiet --depth=1 origin "$base"
fi
if [ -z "$(pack_files "")" ]; then
  echo "error: no packs/*/pack.yaml found" >&2
  exit 1
fi
check_pair "$base" "" "working tree:"
[ "$failed" -ne 0 ] || echo "pack revisions are consistent with $base"
exit "$failed"
