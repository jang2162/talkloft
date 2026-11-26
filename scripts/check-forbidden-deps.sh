#!/usr/bin/env bash
# talkloft-core·talkloft-platform·talkloft-sync-proto·talkloft-sync 가 금지된 크레이트에 의존하지 않는지 본다
# (구현 안내 규칙 1·2, D-21, D-71).
#
#   scripts/check-forbidden-deps.sh
#
# `cargo tree --target all` 로 모든 OS 의 의존을 한 번에 보므로 어느 OS 에서 돌려도 결과가 같다.
# 빌드하지 않아 빠르다. 금지 크레이트가 하나라도 있으면 그 이름과 들어온 경로(`cargo tree -i`)를 보이고 실패한다.
#
# 보는 것은 일반·빌드 의존이다. 시험 전용 의존(dev-dependencies)은 보지 않는다.
# 금지 목록은 이름으로 고른 대표 크레이트다. 목록에 없는 OS·네트워크 크레이트는 잡지 않으므로,
# 새 OS·UI·네트워크·STT 의존을 들일 때 이 목록에도 더한다.
set -euo pipefail

# core 는 OS·UI·네트워크·STT 엔진을 모른다. 위층 talkloft 크레이트도 금지다(의존은 위에서 아래로만).
readonly CORE_FORBIDDEN=(
  tauri tao wry
  reqwest hyper ureq
  cpal rubato vad-rs
  transcribe-cpp transcribe-cpp-sys
  handy-keys enigo objc2 objc2-app-kit core-foundation windows keyring
  talkloft-audio talkloft-engine talkloft-llm talkloft-platform talkloft-runtime talkloft-eval talkloft-mcp
  talkloft-sync talkloft-sync-proto
)
# platform 은 core 와 Tauri 를 모른다(메인 스레드 실행은 trait 으로 주입받는다).
readonly PLATFORM_FORBIDDEN=(
  tauri tao wry
  talkloft-core talkloft-audio talkloft-engine talkloft-llm talkloft-runtime talkloft-eval talkloft-mcp
)

# sync-proto 는 와이어 타입만 둔다: serde 밖의 talkloft 크레이트를 모른다(D-71 「크레이트 배치」).
readonly SYNC_PROTO_FORBIDDEN=(
  talkloft-config talkloft-store talkloft-core talkloft-sync talkloft-runtime
  reqwest hyper chacha20poly1305 argon2
)
# sync(클라이언트)는 core 와 그 위를 모른다. 시각·난수·비밀 저장은 trait 으로 받는다.
readonly SYNC_FORBIDDEN=(
  tauri tao wry keyring
  talkloft-core talkloft-audio talkloft-engine talkloft-llm talkloft-platform talkloft-runtime talkloft-eval talkloft-mcp
)

failed=0

check() {
  local package="$1"
  shift
  local deps
  deps="$(cargo tree -p "$package" -e normal,build --target all --prefix none --format '{p}' | awk '{print $1}' | sort -u)"
  local name
  for name in "$@"; do
    if grep -qx -- "$name" <<<"$deps"; then
      echo "error: $package 이 금지된 크레이트 $name 에 의존한다:" >&2
      cargo tree -p "$package" -e normal,build --target all -i "$name" >&2 || true
      failed=1
    fi
  done
}

check talkloft-core "${CORE_FORBIDDEN[@]}"
check talkloft-platform "${PLATFORM_FORBIDDEN[@]}"
check talkloft-sync-proto "${SYNC_PROTO_FORBIDDEN[@]}"
check talkloft-sync "${SYNC_FORBIDDEN[@]}"

if [[ $failed -ne 0 ]]; then
  exit 1
fi
echo "ok: talkloft-core·talkloft-platform·talkloft-sync-proto·talkloft-sync 에 금지 의존 없음"
