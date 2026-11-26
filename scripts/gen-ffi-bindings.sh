#!/usr/bin/env bash
# talkloft-ffi 의 Kotlin 바인딩을 다시 만든다(D-72 「Android 빌드」, docs/guides/design/ffi.md 「바인딩 생성」).
# 결과는 crates/ffi/bindings/kotlin/ 에 커밋한다. CI 는 이 스크립트 뒤 `git diff --exit-code` 로 낡음을 잡는다.
# Rust 의 문서 주석도 생성 파일에 들어가므로 주석만 고쳐도 다시 만든다.
set -euo pipefail
cd "$(dirname "$0")/.."

out=crates/ffi/bindings/kotlin
cargo build -p talkloft-ffi --lib

# 호스트 라이브러리에서 겉면 메타데이터를 읽는다(라이브러리 방식). 생성기는 같은 판의 uniffi 로 만든 워크스페이스 안
# 실행 파일이다 — 판이 어긋나면 체크섬이 맞지 않는다.
case "$(uname -s)" in
  Darwin) lib=target/debug/libtalkloft_ffi.dylib ;;
  *) lib=target/debug/libtalkloft_ffi.so ;;
esac

rm -rf "$out"
mkdir -p "$out"
# --no-format: ktlint 가 깔린 머신과 아닌 머신의 결과가 갈리지 않게 한다.
cargo run -q -p talkloft-ffi --features bindgen --bin uniffi-bindgen -- \
  generate --library "$lib" --language kotlin --out-dir "$out" --no-format
