#!/usr/bin/env bash
# 데스크톱 앱 번들(.app)에 라이선스 고지가 실렸는지 본다(distribution.md 「라이선스 고지」). 출시 스크립트가 번들을 만든 뒤 부른다.
#
#   scripts/check-bundle-notices.sh <Talkloft.app>
#
# 번들의 Contents/Resources/notices/ 아래 파일이 저장소의 원본과 바이트까지 같아야 한다. 원본과 번들 안 이름의 짝은 아래 표이고,
# 같은 짝이 apps/desktop/src-tauri/tauri.bundle.conf.json 의 bundle.resources 에 있어야 한다(scripts/tests/check-bundle-notices.sh).
# ONNX Runtime 두 파일은 판이 정해진 원문이라 THIRD_PARTY_NOTICES.md 「ONNX Runtime」의 sha256 과도 맞춘다.
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# 번들 안 이름 → 저장소 원본(저장소 루트 기준).
notices=(
  "THIRD_PARTY_NOTICES.md=THIRD_PARTY_NOTICES.md"
  "cargo-licenses.txt=notices/cargo-licenses.txt"
  "npm-licenses.txt=notices/npm-licenses.txt"
  "onnxruntime-LICENSE.txt=apps/android/app/src/main/assets/notices/onnxruntime-LICENSE.txt"
  "onnxruntime-ThirdPartyNotices.txt=apps/android/app/src/main/assets/notices/onnxruntime-ThirdPartyNotices.txt"
)
# ONNX Runtime 1.24.2 원문의 sha256(THIRD_PARTY_NOTICES.md 「ONNX Runtime」, Android CodecTest 와 같은 값).
onnx_sha256=(
  "onnxruntime-LICENSE.txt=2f07c72751aed99790b8a4869cf2311df85a860b22ded05fa22803587a48922c"
  "onnxruntime-ThirdPartyNotices.txt=0e07b95f3a8d6230037707c5c4a2b554d12c4cb67369669ac255635528ffcee2"
)

if [[ "${1:-}" == "--list" ]]; then
  # 시험이 설정 파일과 맞춰 볼 수 있게 짝을 그대로 내보낸다.
  printf '%s\n' "${notices[@]}"
  exit 0
fi

app="${1:?usage: $0 <Talkloft.app> | --list}"
dir="$app/Contents/Resources/notices"
failed=0
for pair in "${notices[@]}"; do
  name="${pair%%=*}"
  source="$repo_root/${pair#*=}"
  if [[ ! -f "$dir/$name" ]]; then
    echo "error: 번들에 notices/$name 이 없다." >&2
    failed=1
  elif ! cmp -s "$dir/$name" "$source"; then
    echo "error: 번들의 notices/$name 이 원본 ${pair#*=} 과 다르다." >&2
    failed=1
  fi
done
for pair in "${onnx_sha256[@]}"; do
  name="${pair%%=*}"
  [[ -f "$dir/$name" ]] || continue
  actual="$(shasum -a 256 "$dir/$name" | cut -d' ' -f1)"
  if [[ "$actual" != "${pair#*=}" ]]; then
    echo "error: notices/$name 의 sha256 이 $actual 이다(기대 ${pair#*=}). 판을 올렸으면 THIRD_PARTY_NOTICES.md 와 함께 바꾼다." >&2
    failed=1
  fi
done
if [[ $failed -ne 0 ]]; then
  exit 1
fi
echo "ok: $dir 에 고지 ${#notices[@]}개가 원본과 같다."
