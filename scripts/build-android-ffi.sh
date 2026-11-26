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
set -euo pipefail
cd "$(dirname "$0")/.."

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

targets=()
for abi in "${abis[@]}"; do targets+=(-t "$abi"); done
cargo ndk "${targets[@]}" --platform "$api" -o "$out" build -p talkloft-ffi --release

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

echo "libtalkloft_ffi.so (release, NDK API $api)"
echo "$table"
if [[ -n "${GITHUB_STEP_SUMMARY:-}" ]]; then
  {
    echo "### libtalkloft_ffi.so 크기 (release, NDK API $api)"
    echo
    echo "$table"
  } >>"$GITHUB_STEP_SUMMARY"
fi
