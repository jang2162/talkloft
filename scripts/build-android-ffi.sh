#!/usr/bin/env bash
# talkloft-ffi 의 Android 릴리스 라이브러리를 두 ABI 로 빌드하고 strip 한 크기를 적는다(D-72 「Android 빌드」,
# docs/guides/design/android.md 「빌드」). CI `android` 잡이 부르고, 로컬에서도 같다.
#
#   ANDROID_NDK_HOME=<NDK 폴더> scripts/build-android-ffi.sh [출력 폴더]
#
# 출력 폴더(기본 target/android-jniLibs)에 <abi>/libtalkloft_ffi.so 가 strip 된 채로 남는다. strip 하지 않은 원본은
# target/<대상>/release/ 에 있다. cargo-ndk 4 는 스스로 strip 하지 않으므로, AGP 가 APK 를 만들 때 쓰는 것과 같은
# `llvm-strip --strip-unneeded` 를 NDK 에서 부른다(동적 심볼 — uniffi·JNI 진입점 — 은 남는다).
# GITHUB_STEP_SUMMARY 가 있으면 크기 표를 그 요약에도 쓴다.
#
# ONNX Runtime(D-72 작업 C, docs/guides/design/ffi.md 「ONNX Runtime」): ffi 가 Silero VAD(vad-rs → ort)를 들이므로 두 ABI
# 모두 공식 배포본의 libonnxruntime.so 에 동적으로 링크한다. ort 의 미리 빌드본은 x86_64-linux-android 가 없다.
# scripts/fetch-onnxruntime-android.sh 로 받고(ORT_ANDROID_DIR 을 주면 그 폴더의 <abi>/libonnxruntime.so 를 쓴다),
# ORT_LIB_LOCATION 이 대상 하나에 하나라 ABI 마다 따로 빌드한다. 출력 폴더의 <abi>/ 에 libonnxruntime.so 를 함께 둔다.
# 판은 scripts/onnxruntime-android.env 가 정한다. ORT_ANDROID_DIR 을 주면 받지도 sha256 을 보지도 않는다 — 직접 빌드한
# ONNX Runtime 처럼 고정 sha256 과 다른 것을 쓰려는 덮어쓰기 자리이기 때문이다. 상대 경로는 저장소 루트 기준이다
# (아래에서 루트로 cd 한다). 주지 않으면 매번 fetch 가 AAR 의 sha256 을 확인하고 .so 를 다시 꺼낸다.
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=SCRIPTDIR/onnxruntime-android.env
source scripts/onnxruntime-android.env

out=${1:-target/android-jniLibs}
# D-72: arm64-v8a 가 기본, x86_64 는 에뮬레이터용. NDK API 수준(링크 하한)은 26.
abis=(arm64-v8a x86_64)
api=26

if [[ -z "${ANDROID_NDK_HOME:-}" || ! -d "$ANDROID_NDK_HOME" ]]; then
  echo "ANDROID_NDK_HOME 이 NDK 폴더를 가리켜야 한다(판은 docs/guides/design/android.md 「빌드」)." >&2
  exit 1
fi
# 호스트 폴더 이름은 OS 마다 다르다(linux-x86_64, darwin-x86_64).
strips=("$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin/llvm-strip)
strip_bin=${strips[0]}
if [[ ! -x "$strip_bin" ]]; then
  echo "NDK 에서 llvm-strip 을 찾지 못했다: $ANDROID_NDK_HOME" >&2
  exit 1
fi

if [[ -z "${ORT_ANDROID_DIR:-}" ]]; then
  ORT_ANDROID_DIR="target/onnxruntime-android/$ORT_VERSION"
  scripts/fetch-onnxruntime-android.sh --dest "$ORT_ANDROID_DIR" >/dev/null
fi
ort_dir="$(cd "$ORT_ANDROID_DIR" && pwd)"

for abi in "${abis[@]}"; do
  ORT_LIB_LOCATION="$ort_dir/$abi" ORT_PREFER_DYNAMIC_LINK=1 \
    cargo ndk -t "$abi" --platform "$api" -o "$out" build -p talkloft-ffi --release
  cp "$ort_dir/$abi/libonnxruntime.so" "$out/$abi/libonnxruntime.so"
done

size_of() { wc -c <"$1" | tr -d ' '; }
mib() { awk -v b="$1" 'BEGIN { printf "%.1f MiB", b / 1048576 }'; }

table="| ABI | strip 전 | strip 뒤 |"$'\n'"| --- | ---: | ---: |"
triple_of() { case "$1" in arm64-v8a) echo aarch64-linux-android ;; x86_64) echo x86_64-linux-android ;; esac; }
for abi in "${abis[@]}"; do
  # cargo-ndk 는 cargo 가 다시 링크하지 않으면 출력 폴더의 사본을 바꾸지 않을 수 있다. 원본에서 다시 복사해 strip 한다.
  original="target/$(triple_of "$abi")/release/libtalkloft_ffi.so"
  lib="$out/$abi/libtalkloft_ffi.so"
  cp "$original" "$lib"
  before=$(size_of "$original")
  "$strip_bin" --strip-unneeded "$lib"
  after=$(size_of "$lib")
  table+=$'\n'"| $abi | $before B ($(mib "$before")) | $after B ($(mib "$after")) |"
done
# ONNX Runtime 은 배포본 그대로 싣는다(이미 strip 돼 있다). 같은 strip 을 해도 크기는 거의 같다.
table+=$'\n'$'\n'"| ABI | libonnxruntime.so |"$'\n'"| --- | ---: |"
for abi in "${abis[@]}"; do
  ort=$(size_of "$out/$abi/libonnxruntime.so")
  table+=$'\n'"| $abi | $ort B ($(mib "$ort")) |"
done

echo "libtalkloft_ffi.so (release, NDK API $api) · libonnxruntime.so $ORT_VERSION"
echo "$table"
if [[ -n "${GITHUB_STEP_SUMMARY:-}" ]]; then
  {
    echo "### libtalkloft_ffi.so·libonnxruntime.so 크기 (release, NDK API $api)"
    echo
    echo "$table"
  } >>"$GITHUB_STEP_SUMMARY"
fi
