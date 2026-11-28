#!/usr/bin/env bash
# ONNX Runtime 의 Android 배포본(Maven Central 의 onnxruntime-android AAR)을 판 고정으로 받아 sha256 을 확인하고,
# ABI 마다 libonnxruntime.so 를 꺼낸다(D-72 「Android 빌드」·작업 C 의 첫 확인, docs/guides/design/ffi.md 「ONNX Runtime」).
#
# 까닭: talkloft-ffi 는 talkloft-audio 의 Silero VAD(vad-rs → ort 2.0.0-rc.12)를 들인다. ort 가 미리 빌드해 내려받는
# 바이너리(pyke)는 aarch64-linux-android 만 있고 x86_64-linux-android(에뮬레이터)는 없어, 그 대상의 빌드는 ort-sys
# 빌드 스크립트에서 실패한다. 그래서 두 ABI 모두 ONNX Runtime 공식 배포본의 .so 에 동적으로 링크한다. 판은 ort 가
# 기대하는 ONNX Runtime 판(ort-sys 2.0.0-rc.12 의 dist.txt `ms@1.24.2`)과 같아야 한다 — ort 를 올리면 이 판도 바꾼다.
# 판과 sha256 은 scripts/onnxruntime-android.env 한 곳에 있다(build-android-ffi.sh·core-bridge Gradle 도 그것을 읽는다).
#
#   scripts/fetch-onnxruntime-android.sh                 기본 위치(target/onnxruntime-android/<판>/)에 받는다
#   scripts/fetch-onnxruntime-android.sh --dest <폴더>   다른 위치에 받는다
#
# 이미 같은 sha256 의 AAR 이 있으면 받지 않는다. 받은 뒤 sha256 이 다르면 받은 파일을 지우고 실패한다.
# 끝에 ABI 마다 cargo-ndk 빌드에 줄 환경 변수 줄을 출력한다. ORT_LIB_LOCATION 은 대상 하나에 하나라 ABI 마다 따로
# 빌드한다. 꺼낸 .so 는 앱의 jniLibs/<ABI>/ 에 libtalkloft_ffi.so 와 함께 넣는다(작업 E·D-75).
#
# --sha256 는 실패 경로를 시험하려고만 쓴다(일부러 틀린 값을 준다). 평소에는 쓰지 않는다.
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=SCRIPTDIR/onnxruntime-android.env
source "$repo_root/scripts/onnxruntime-android.env"
readonly ORT_VERSION ORT_SHA256
readonly ORT_URL="https://repo1.maven.org/maven2/com/microsoft/onnxruntime/onnxruntime-android/${ORT_VERSION}/onnxruntime-android-${ORT_VERSION}.aar"
readonly ABIS=(arm64-v8a x86_64)

dest="$repo_root/target/onnxruntime-android/$ORT_VERSION"
expected="$ORT_SHA256"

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

mkdir -p "$dest"
dest="$(cd "$dest" && pwd)"
aar="$dest/onnxruntime-android-$ORT_VERSION.aar"

if [[ -f "$aar" && "$(sha256_of "$aar")" == "$expected" ]]; then
  echo "이미 있다: $aar"
else
  part="$aar.part"
  echo "받는 중: $ORT_URL"
  curl -fsSL --retry 3 -o "$part" "$ORT_URL"
  actual="$(sha256_of "$part")"
  if [[ "$actual" != "$expected" ]]; then
    rm -f "$part"
    echo "error: sha256 이 맞지 않는다. 기대 $expected, 실제 $actual" >&2
    exit 1
  fi
  mv -f "$part" "$aar"
  echo "받았다: $aar"
fi

for abi in "${ABIS[@]}"; do
  mkdir -p "$dest/$abi"
  unzip -o -q -j "$aar" "jni/$abi/libonnxruntime.so" -d "$dest/$abi"
  echo "꺼냈다: $dest/$abi/libonnxruntime.so"
done

echo
echo "cargo-ndk 빌드에는 ABI 마다 이 줄을 쓴다:"
for abi in "${ABIS[@]}"; do
  echo "ORT_LIB_LOCATION=\"$dest/$abi\" ORT_PREFER_DYNAMIC_LINK=1 cargo ndk -t $abi build -p talkloft-ffi --release"
done
