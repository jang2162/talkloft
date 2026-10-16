#!/usr/bin/env bash
# Silero VAD v4 모델(silero_vad_v4.onnx)을 고정 주소에서 받아 sha256 을 확인한다.
#
# 앱 번들 빌드(tauri.bundle.conf.json 의 beforeBuildCommand)와 개발자가 같이 쓴다. 파일은 저장소에 넣지 않는다
# (.gitignore 가 받은 위치를 가린다). 출처·라이선스는 THIRD_PARTY_NOTICES.md 「Silero VAD」 절.
#
#   scripts/fetch-silero-vad.sh                 기본 위치(앱 리소스)에 받는다
#   scripts/fetch-silero-vad.sh --dest <경로>   다른 위치에 받는다
#
# 이미 같은 sha256 파일이 있으면 받지 않는다. 받은 뒤 sha256 이 다르면 받은 파일을 지우고 실패한다.
# 끝에 개발 실행용 환경 변수 줄을 출력한다(TALKLOFT_SILERO_MODEL).
#
# --sha256 는 실패 경로를 시험하려고만 쓴다(일부러 틀린 값을 준다). 평소에는 쓰지 않는다.
set -euo pipefail

readonly SILERO_URL="https://raw.githubusercontent.com/snakers4/silero-vad/v4.0/files/silero_vad.onnx"
readonly SILERO_SHA256="a35ebf52fd3ce5f1469b2a36158dba761bc47b973ea3382b3186ca15b1f5af28"

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
dest="$repo_root/apps/desktop/src-tauri/resources/silero_vad_v4.onnx"
expected="$SILERO_SHA256"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dest) dest="$2"; shift 2 ;;
    --sha256) expected="$2"; shift 2 ;;
    *) echo "error: 알 수 없는 인자: $1" >&2; exit 2 ;;
  esac
done

sha256_of() {
  if command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | cut -d' ' -f1
  else
    sha256sum "$1" | cut -d' ' -f1
  fi
}

mkdir -p "$(dirname "$dest")"
dest="$(cd "$(dirname "$dest")" && pwd)/$(basename "$dest")"

if [[ -f "$dest" && "$(sha256_of "$dest")" == "$expected" ]]; then
  echo "이미 있다: $dest"
else
  part="$dest.part"
  echo "받는 중: $SILERO_URL"
  curl -fsSL --retry 3 -o "$part" "$SILERO_URL"
  actual="$(sha256_of "$part")"
  if [[ "$actual" != "$expected" ]]; then
    rm -f "$part"
    echo "error: sha256 이 맞지 않는다. 기대 $expected, 실제 $actual" >&2
    exit 1
  fi
  mv -f "$part" "$dest"
  echo "받았다: $dest"
fi

echo
echo "개발 실행에는 이 줄을 쓴다:"
echo "export TALKLOFT_SILERO_MODEL=\"$dest\""
