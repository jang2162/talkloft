#!/usr/bin/env bash
# 영어 팩 평가 오디오를 macOS `say` 합성 음성으로 만든다(D-76 사용자 결정 4: 합성 음성, experimental).
#
#   packs/en/eval/make-audio.sh <오디오 폴더>
#
# - 매니페스트(packs/en/eval/manifest.yaml)의 항목마다 `verbatim` 을 읽어 `<id>.builtin.wav`(16 kHz 모노 16비트 PCM
#   WAV, evaluation.md 「녹음 방법」의 파일 형식)를 쓴다. 정답과 오디오가 같은 글에서 나오므로 어긋나지 않는다.
# - 스피커로 틀지 않는다(`say -o` 는 파일에만 쓴다). 무음 트랙이다(D-53).
# - 오디오는 저장소에 넣지 않는다. 저장소 밖 폴더를 준다(`TALKLOFT_EVAL_AUDIO` 로 평가에 넘긴다).
# - 음성은 항목 순서대로 VOICES 를 돌려 쓰고, 속도는 RATE(분당 단어 수)다. 앞뒤에 무음을 조금 둔다 — 사람 녹음도
#   키를 누른 뒤 말을 시작하고, VAD 가 첫 소리를 자르지 않게 한다. 쓴 음성·속도와 macOS 판은 `voices.tsv` 에 남는다.
set -euo pipefail

if [[ $# -ne 1 ]]; then
  echo "usage: $0 <audio-dir>" >&2
  exit 2
fi
if ! command -v say >/dev/null; then
  echo "$0: macOS 의 say 가 필요하다" >&2
  exit 1
fi

here="$(cd "$(dirname "$0")" && pwd)"
manifest="$here/manifest.yaml"
out="$1"
mkdir -p "$out"

VOICES=(Samantha Daniel)
RATE=180
LEAD_MS=300
TAIL_MS=200

# 이 매니페스트는 항목마다 `- id:` 줄과 한 줄짜리 큰따옴표 `verbatim:` 줄을 둔다(파일 머리의 약속). YAML 파서를
# 따로 깔지 않으려고 그 두 줄만 읽는다. 큰따옴표 값은 JSON 문자열과 같은 이스케이프만 쓴다.
pairs="$(python3 -I - "$manifest" <<'PY'
import json, re, sys
items, current = [], None
for line in open(sys.argv[1], encoding="utf-8"):
    m = re.match(r"^\s*- id:\s*(\S+)\s*$", line)
    if m:
        current = m.group(1)
        continue
    m = re.match(r'^\s*verbatim:\s*(".*")\s*$', line)
    if m and current:
        items.append((current, json.loads(m.group(1))))
        current = None
for id_, text in items:
    if "\t" in text or "\n" in text:
        sys.exit(f"{id_}: verbatim 에 탭·줄바꿈이 있다")
    print(f"{id_}\t{text}")
PY
)"

index=0
{
  printf 'id\tvoice\trate\tmacos\n'
  while IFS=$'\t' read -r id text; do
    voice="${VOICES[$((index % ${#VOICES[@]}))]}"
    say -v "$voice" -r "$RATE" \
      --file-format=WAVE --data-format=LEI16@16000 --channels=1 \
      -o "$out/$id.builtin.wav" \
      "[[slnc $LEAD_MS]] $text [[slnc $TAIL_MS]]"
    printf '%s\t%s\t%s\t%s\n' "$id" "$voice" "$RATE" "$(sw_vers -productVersion)"
    index=$((index + 1))
  done <<<"$pairs"
} >"$out/voices.tsv"

echo "$0: $index 개를 $out 에 썼다(음성 ${VOICES[*]}, 속도 $RATE wpm). 목록: $out/voices.tsv" >&2
