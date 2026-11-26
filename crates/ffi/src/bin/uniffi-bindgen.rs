//! 워크스페이스 안 바인딩 생성기(D-72). 런타임과 같은 판의 `uniffi` 로 만들어야 체크섬이 맞는다 — 판이 어긋나면
//! Kotlin 이 라이브러리를 읽을 때 실패한다. `scripts/gen-ffi-bindings.sh` 가 부른다.

fn main() {
    uniffi::uniffi_bindgen_main()
}
