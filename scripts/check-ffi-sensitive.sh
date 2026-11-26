#!/usr/bin/env bash
# 생성된 Kotlin 바인딩에서 내용이 평범한 String 으로 새는 자리를 막는다(D-72 「`Sensitive<String>` 을 FFI 너머로
# 지킨다」, docs/guides/design/ffi.md 「check-ffi-sensitive.sh 가 보는 것」).
#
# 무엇을 막는가:
#   1. 레코드·열거 갈래(Kotlin `data class`)와 오류 갈래(`class X(...) : ...Exception()`)의 String 필드
#      (`String`·`String?`·`List<String>`·`List<String>?`) 가운데 이름의 낱말이 내용을 뜻하는 목록에 걸리는 것.
#      둘 다 Kotlin 이 필드를 그대로 찍는 자리다(`data class` 의 `toString()`, 오류의 `message`).
#      이름은 camelCase 낱말로 나눠 본다: `finalText` → final, text. 복수형(`selections`)도 걸린다. `textLen: UInt` 처럼 String 이 아니면 보지 않는다.
#   2. `SensitiveText` 가 `toString` 을 덮어쓰는 것(Rust 쪽에서 Display·Debug 를 내보내면 생긴다).
#
# 무엇을 보지 않는가(리뷰를 대신하지 않는다 — 금지 의존 검사와 같은 한계):
#   - 목록에 없는 이름의 내용 필드(`body`, `note` 등), 함수 인자·반환의 String, Map 의 값, 중첩 레코드의 뜻.
#   - Kotlin 앱 코드가 `expose()` 한 값을 로그에 넣는 것(D-75 앱의 리뷰 몫).
#
# 쓰는 법: scripts/check-ffi-sensitive.sh [생성 Kotlin 파일...]  (인자가 없으면 커밋된 바인딩 전체)
set -euo pipefail
cd "$(dirname "$0")/.."

# 내용을 뜻하는 낱말(D-72). 더하거나 빼려면 ffi.md 와 함께 고친다.
WORDS="text transcript prompt selection raw final"

if [ "$#" -eq 0 ]; then
  files=()
  while IFS= read -r found; do files+=("$found"); done < <(find crates/ffi/bindings/kotlin -name '*.kt' | sort)
  set -- ${files[@]+"${files[@]}"}
fi
if [ "$#" -eq 0 ]; then
  echo "check-ffi-sensitive: 생성 Kotlin 이 없다 — scripts/gen-ffi-bindings.sh 로 만든다" >&2
  exit 1
fi

status=0
for file in "$@"; do
  if ! awk -v words="$WORDS" -v file="$file" '
    BEGIN {
      n = split(words, list, " ")
      # 복수형(`selections`)도 같은 낱말로 본다.
      for (i = 1; i <= n; i++) { banned[list[i]] = 1; banned[list[i] "s"] = 1 }
      inside = 0; failed = 0
    }
    # camelCase 이름을 소문자 낱말로 나눠 목록에 걸리는 첫 낱말을 돌려준다.
    function hit(name,    i, c, word, out) {
      word = ""
      for (i = 1; i <= length(name); i++) {
        c = substr(name, i, 1)
        if (c ~ /[A-Z]/) {
          if (word != "" && (word in banned)) return word
          word = tolower(c)
        } else if (c == "_") {
          if (word != "" && (word in banned)) return word
          word = ""
        } else {
          word = word c
        }
      }
      if (word != "" && (word in banned)) return word
      return ""
    }
    # KDoc 줄은 건너뛴다. UniFFI 는 주석 끝과 코드를 한 줄에 내기도 하므로(`*/override fun charLen() {`) 주석 끝
    # 앞만 떼고 나머지는 읽는다 — 버리면 그 줄의 필드와 괄호를 놓친다.
    { sub(/^[ \t]*\*\//, "") }
    /^[ \t]*(\/\*\*|\*)/ { next }
    /^[ \t]*data class [A-Za-z0-9_]+ *\(/ || /^[ \t]*class [A-Za-z0-9_]+ *\(/ {
      header = $0
      sub(/^[ \t]*(data )?class /, "", header)
      sub(/[ (].*/, "", header)
      owner = header; inside = 1
    }
    inside {
      line = $0
      while (match(line, /(var|val) `?[A-Za-z0-9_]+`?: *(List<)?kotlin\.String>?\??/)) {
        field = substr(line, RSTART, RLENGTH)
        line = substr(line, RSTART + RLENGTH)
        sub(/^(var|val) `?/, "", field)
        sub(/`?:.*/, "", field)
        word = hit(field)
        if (word != "") {
          printf "%s:%d: %s.%s 는 String 필드인데 이름에 내용 낱말 `%s` 가 있다 — SensitiveText 로 감싼다\n", file, NR, owner, field, word
          failed = 1
        }
      }
      if ($0 ~ /\)[ \t]*(:|\{|$)/ && $0 !~ /\($/) inside = 0
    }
    /^[ \t]*open class SensitiveText[^A-Za-z0-9_]/ { sensitive = 1; depth = 0 }
    sensitive {
      if ($0 ~ /override fun toString/) {
        printf "%s:%d: SensitiveText 가 toString 을 덮어쓴다 — 내용이 찍힌다\n", file, NR
        failed = 1
      }
      t = $0; opens = gsub(/\{/, "{", t); t = $0; closes = gsub(/\}/, "}", t)
      depth += opens - closes
      if (opens + closes > 0 && depth <= 0 && seen) sensitive = 0
      if (opens > 0) seen = 1
    }
    END { exit failed }
  ' "$file"; then
    status=1
  fi
done

if [ "$status" -ne 0 ]; then
  echo "check-ffi-sensitive: 실패 (ffi.md 「SensitiveText」)" >&2
else
  echo "check-ffi-sensitive: 통과 ($# 파일)"
fi
exit "$status"
