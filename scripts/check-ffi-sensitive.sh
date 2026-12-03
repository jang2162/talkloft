#!/usr/bin/env bash
# 생성된 Kotlin 바인딩에서 내용이 평범한 String 으로 새는 자리를 막는다(D-72 「`Sensitive<String>` 을 FFI 너머로
# 지킨다」, docs/guides/design/ffi.md 「check-ffi-sensitive.sh 가 보는 것」).
#
# 무엇을 막는가:
#   1. 레코드·열거 갈래(Kotlin `data class`)와 오류 갈래(`class X(...) : ...Exception()`)의 글자를 담는 필드
#      (타입 어디든 `kotlin.String`·`kotlin.ByteArray` 를 품는 것: nullable, 중첩 List, Map, 그리고 그것의
#      UniFFI 사용자 타입 `typealias`) 가운데 이름의 낱말이 내용을 뜻하는 목록 낱말로 시작하는 것.
#      둘 다 Kotlin 이 필드를 그대로 찍는 자리다(`data class` 의 `toString()`, 오류의 `message`).
#      이름은 camelCase 낱말로 나눠 본다: `finalText` → final, text. 낱말이 목록 낱말로 시작하면 걸리므로 복수형
#      (`selections`)·파생형(`transcription`, `prompted`)도 걸린다. `textLen: UInt` 처럼 String 이 아니면 보지 않는다.
#   2. 함수·생성자 인자(바인딩의 `fun`·`constructor`, 콜백 인터페이스 메서드 포함) 가운데 1 과 같은 규칙에 걸리는 것.
#      앱이 내용·비밀을 평범한 String 으로 들고 와 넘기는 자리다(동기화 연결 코드, 릴레이 연결 URI 등).
#   3. `SensitiveText` 가 `toString`·`equals`·`hashCode` 를 덮어쓰는 것(Rust 쪽에서 Display·Debug·Eq·Hash 를
#      내보내면 생긴다).
#
# 무엇을 보지 않는가(리뷰를 대신하지 않는다 — 금지 의존 검사와 같은 한계):
#   - 목록에 없는 이름의 내용 필드·인자(`body`, `note` 등), 함수 반환의 String, 중첩 레코드가 무엇을 뜻하는지,
#     이름이 아니라 타입으로 내용을 담는 것(필드 이름은 무해한데 그 레코드 타입 자체가 내용인 경우).
#   - Kotlin 앱 코드가 `expose()` 한 값을 로그에 넣는 것(D-75 앱의 리뷰 몫).
#
# 쓰는 법: scripts/check-ffi-sensitive.sh [생성 Kotlin 파일...]  (인자가 없으면 커밋된 바인딩 전체)
set -euo pipefail
cd "$(dirname "$0")/.."

# 내용을 뜻하는 낱말(D-72)과 비밀을 뜻하는 낱말(D-74 작업 F: token·secret·uri·password·credential, D-75 작업 E: 동기화 키가
# 든 연결 코드·초대 링크와 복구 암호문구 — passphrase·link·invite). 더하거나 빼려면
# ffi.md 와 함께 고친다. `key` 는 넣지 않는다 — `keyPath`·`keyProblemProviders` 가 내용이 아닌 String 이다.
WORDS="text transcript prompt selection raw final original token secret uri password credential passphrase link invite"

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
  # 같은 파일을 두 번 읽는다: 첫 번째에 사용자 타입(`typealias X = kotlin.String`)을 모으고, 두 번째에 필드를 본다.
  # typealias 는 그 타입을 쓰는 레코드보다 뒤에 나오기도 한다.
  if ! awk -v words="$WORDS" -v file="$file" '
    BEGIN {
      n = split(words, list, " ")
      inside = 0; failed = 0
    }
    # 낱말이 목록 낱말로 시작하면 걸린다: 복수형(`selections`)과 파생형(`transcription`, `prompted`)도 잡는다.
    function banned_word(word,    i) {
      for (i = 1; i <= n; i++) if (substr(word, 1, length(list[i])) == list[i]) return 1
      return 0
    }
    # camelCase 이름을 소문자 낱말로 나눠 목록에 걸리는 첫 낱말을 돌려준다.
    function hit(name,    i, c, word) {
      word = ""
      for (i = 1; i <= length(name); i++) {
        c = substr(name, i, 1)
        if (c ~ /[A-Z]/) {
          if (word != "" && banned_word(word)) return word
          word = tolower(c)
        } else if (c == "_") {
          if (word != "" && banned_word(word)) return word
          word = ""
        } else {
          word = word c
        }
      }
      if (word != "" && banned_word(word)) return word
      return ""
    }
    # `: ` 뒤의 타입을 꺾쇠 깊이 0 의 `,`·`)`·`=` 앞까지 자른다(`Map<kotlin.String, kotlin.String>` 를 통째로).
    function type_of(rest,    i, c, depth, out) {
      depth = 0; out = ""
      for (i = 1; i <= length(rest); i++) {
        c = substr(rest, i, 1)
        if (c == "<") depth++
        else if (c == ">") depth--
        else if (depth <= 0 && (c == "," || c == ")" || c == "=" || c == "{")) break
        out = out c
      }
      return out
    }
    # 글자를 담을 수 있는 타입인가: String·ByteArray 를 어디든(중첩 List·Map·nullable) 품거나 그것의 사용자 타입이다.
    function carries_text(type,    name) {
      if (type ~ /kotlin\.(String|ByteArray)([^A-Za-z0-9_]|$)/) return 1
      for (name in alias) if (type ~ ("(^|[^A-Za-z0-9_.])" name "([^A-Za-z0-9_]|$)")) return 1
      return 0
    }
    FNR == NR {
      if (match($0, /^[ \t]*(public |internal )?typealias [A-Za-z0-9_]+ *= */)) {
        decl = $0
        sub(/^[ \t]*(public |internal )?typealias /, "", decl)
        name = decl; sub(/[ =].*/, "", name)
        target = decl; sub(/^[^=]*= */, "", target)
        if (target ~ /kotlin\.(String|ByteArray)([^A-Za-z0-9_]|$)/) alias[name] = 1
      }
      next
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
      while (match(line, /(var|val) `?[A-Za-z0-9_]+`?: */)) {
        field = substr(line, RSTART, RLENGTH)
        line = substr(line, RSTART + RLENGTH)
        type = type_of(line)
        sub(/^(var|val) `?/, "", field)
        sub(/`?:.*/, "", field)
        if (!carries_text(type)) continue
        word = hit(field)
        if (word != "") {
          printf "%s:%d: %s.%s(%s) 는 글자를 담는 필드인데 이름에 내용 낱말 `%s` 가 있다 — SensitiveText 로 감싼다\n", file, FNR, owner, field, type, word
          failed = 1
        }
      }
      if ($0 ~ /\)[ \t]*(:|\{|$)/ && $0 !~ /\($/) inside = 0
    }
    # 함수·생성자의 인자: `fun `이름`(`인자`: 타입, …)`. 인자 목록이 여러 줄이면 닫는 괄호까지 모은다.
    # 앱(Kotlin)이 Rust 로 넘기는 값이므로 바인딩 함수의 인자가 평범한 String 이면 앱이 내용·비밀을 String 으로 들고
    # 다니게 된다(D-72). 콜백 인터페이스의 메서드(Rust → Kotlin)도 같은 꼴이라 함께 본다.
    {
      if (!inside && !params && match($0, /(^|[^A-Za-z0-9_])(fun (<[^>]*> )?`?[A-Za-z0-9_.]+`?|constructor) *\(/)) {
        fname = substr($0, RSTART, RLENGTH)
        sub(/^[^A-Za-z0-9_]*/, "", fname)
        sub(/^fun (<[^>]*> )?`?/, "", fname)
        sub(/`? *\($/, "", fname)
      plist = substr($0, RSTART + RLENGTH); pline = FNR; params = 1; pname = fname
      } else if (params) {
        plist = plist " " $0
      }
    }
    params {
      # 괄호 깊이 0 의 `)` 에서 인자 목록이 끝난다.
      pdepth = 0; done = 0
      for (i = 1; i <= length(plist); i++) {
        c = substr(plist, i, 1)
        if (c == "(") pdepth++
        else if (c == ")") { if (pdepth == 0) { done = i; break } pdepth-- }
      }
      if (done || FNR - pline > 40) {
        args = done ? substr(plist, 1, done) : plist
        while (match(args, /`?[A-Za-z0-9_]+`?: */)) {
          arg = substr(args, RSTART, RLENGTH)
          args = substr(args, RSTART + RLENGTH)
          type = type_of(args)
          sub(/^`/, "", arg)
          sub(/`?:.*/, "", arg)
          if (!carries_text(type)) continue
          word = hit(arg)
          if (word != "") {
            printf "%s:%d: %s(%s: %s) 는 글자를 담는 인자인데 이름에 내용 낱말 `%s` 가 있다 — SensitiveText 로 감싼다\n", file, pline, pname, arg, type, word
            failed = 1
          }
        }
        params = 0
      }
    }
    /^[ \t]*open class SensitiveText[^A-Za-z0-9_]/ { sensitive = 1; depth = 0; seen = 0 }
    sensitive {
      if ($0 ~ /override fun (toString|equals|hashCode)[^A-Za-z0-9_]/) {
        what = $0; sub(/.*override fun /, "", what); sub(/[^A-Za-z0-9_].*/, "", what)
        printf "%s:%d: SensitiveText 가 %s 를 덮어쓴다 — 내용이 찍히거나 비교·해시로 열린다\n", file, FNR, what
        failed = 1
      }
      t = $0; opens = gsub(/\{/, "{", t); t = $0; closes = gsub(/\}/, "}", t)
      depth += opens - closes
      if (opens + closes > 0 && depth <= 0 && seen) sensitive = 0
      if (opens > 0) seen = 1
    }
    END { exit failed }
  ' "$file" "$file"; then
    status=1
  fi
done

if [ "$status" -ne 0 ]; then
  echo "check-ffi-sensitive: 실패 (ffi.md 「SensitiveText」)" >&2
else
  echo "check-ffi-sensitive: 통과 ($# 파일)"
fi
exit "$status"
