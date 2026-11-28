#!/usr/bin/env bash
# packs/<id>/pack.yaml 이 기준 커밋 대비 바뀌었으면 revision 이 정확히 1 올랐는지 본다(D-76 「기여 안내와 기여 검증」).
#
#   scripts/check-pack-revisions.sh <base-commit>
#
# - 바뀐 팩(주석 한 줄이라도 바이트가 다르면)은 revision 이 기준의 값 + 1 이어야 한다.
# - 바뀌지 않은 팩은 revision 도 같다(바이트가 같으므로).
# - 새 팩은 revision 1 로 시작한다. 지운 팩은 보지 않는다.
# changelog 에 지금 revision 의 줄이 있는지는 로더(parse_pack)가 본다(crates/core/tests/language_packs.rs).
# 기준 커밋이 로컬에 없으면(얕은 체크아웃) 그 커밋 하나만 받아 온다.
set -euo pipefail

base=${1:?usage: scripts/check-pack-revisions.sh <base-commit>}
cd "$(git rev-parse --show-toplevel)"

if ! git cat-file -e "$base^{commit}" 2>/dev/null; then
  git fetch --no-tags --depth=1 origin "$base"
fi

# 맨 위 `revision:` 줄의 값. changelog 안의 `{ revision: 1, … }` 는 줄 머리가 아니라 걸리지 않는다.
revision_of() {
  sed -n 's/^revision:[[:space:]]*\([0-9][0-9]*\)[[:space:]]*\(#.*\)\{0,1\}$/\1/p'
}

failed=0
checked=0
for file in packs/*/pack.yaml; do
  [ -f "$file" ] || continue
  checked=$((checked + 1))
  new=$(revision_of <"$file")
  if [ -z "$new" ]; then
    echo "error: $file: no top-level 'revision: <number>' line" >&2
    failed=1
    continue
  fi
  if ! git cat-file -e "$base:$file" 2>/dev/null; then
    if [ "$new" != 1 ]; then
      echo "error: $file: a new pack starts at revision 1 (found $new)" >&2
      failed=1
    else
      echo "$file: new pack, revision 1"
    fi
    continue
  fi
  if git show "$base:$file" | cmp -s - "$file"; then
    echo "$file: unchanged (revision $new)"
    continue
  fi
  old=$(git show "$base:$file" | revision_of)
  if [ -z "$old" ]; then
    echo "error: $file: no top-level revision line at $base" >&2
    failed=1
  elif [ "$new" -ne $((old + 1)) ]; then
    echo "error: $file: content changed since $base but revision is $new (expected $((old + 1)))." >&2
    echo "       Raise 'revision' by 1 and add a changelog line for it." >&2
    failed=1
  else
    echo "$file: changed, revision $old -> $new"
  fi
done

if [ "$checked" -eq 0 ]; then
  echo "error: no packs/*/pack.yaml found" >&2
  exit 1
fi
exit "$failed"
