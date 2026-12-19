#!/usr/bin/env bash
# talkloft-core·talkloft-platform·talkloft-sync-proto·talkloft-sync·talkloft-sync-server·talkloft-host·talkloft-ffi·talkloft-opus·
# talkloft-relay-proto·talkloft-relay·talkloft-server
# 와 기본 기능을 끈 talkloft-audio 가 금지된 크레이트에 의존하지 않는지 본다(구현 안내 규칙 1·2, D-21, D-71, D-72, D-74).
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
  talkloft-sync talkloft-sync-proto talkloft-host
  talkloft-relay-proto
)
# platform 은 core 와 Tauri 를 모른다(메인 스레드 실행은 trait 으로 주입받는다).
readonly PLATFORM_FORBIDDEN=(
  tauri tao wry
  talkloft-core talkloft-audio talkloft-engine talkloft-llm talkloft-runtime talkloft-eval talkloft-mcp
  talkloft-host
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
# 서버는 평문을 다루지 않는다: 봉투를 열 암호 크레이트를 들이지 않는다(D-71 「크레이트 배치」). talkloft 크레이트는
# 아래 `check_only_talkloft` 가 허용 목록(sync-proto 만)으로 본다 — 새 talkloft 크레이트(릴레이 등)가 생겨도 빠지지
# 않게. 시험의 클라이언트(sync·store)는 dev-dependencies 라 여기서 보지 않는다.
readonly SYNC_SERVER_FORBIDDEN=(
  chacha20poly1305 argon2 hkdf hmac reqwest tauri keyring
)

# opus 는 순수 Rust 인코더만 쓴다: C 빌드(cmake·cc)와 libopus 바인딩을 들이면 Android 교차 빌드가 NDK 컴파일러를
# 요구하게 된다(D-74 작업 B 판단 기록). libopus(`opus`)는 시험 전용 의존이라 여기서 보지 않는다. talkloft 크레이트는
# `check_only_talkloft` 가 본다(자기 자신만).
readonly OPUS_FORBIDDEN=(
  cmake cc opus opusic-sys audiopus_sys
)

# relay-proto 는 릴레이 와이어 타입만 둔다: serde·serde_json 밖을 모른다(D-74 「크레이트 배치」). talkloft 크레이트는
# `check_only_talkloft` 가 본다(자기 자신만).
readonly RELAY_PROTO_FORBIDDEN=(
  reqwest hyper axum tokio
)

# 릴레이(apps/relay)는 평문을 다루지만 상태를 두지 않는다: 동기화(키·봉투)·host·runtime·이 기기 STT 엔진·녹음·OS 연동을
# 모른다(D-74 「크레이트 배치」). store 는 core 가 기록 타입 때문에 끌어오므로 일반 의존 전체로는 막을 수 없어, 아래
# `check_direct` 가 릴레이가 직접 의존하지 않는지만 본다(설정·기록 DB 를 열지 않는다는 뜻). 동기화 서버가 릴레이·core 를
# 모르는 것은 위 `check_only_talkloft talkloft-sync-server` 의 허용 목록(sync-proto 만)이 본다.
readonly RELAY_FORBIDDEN=(
  talkloft-sync talkloft-sync-proto talkloft-host talkloft-runtime talkloft-engine talkloft-platform
  talkloft-audio talkloft-eval talkloft-mcp talkloft-ffi
  transcribe-cpp transcribe-cpp-sys cpal keyring tauri chacha20poly1305 argon2
)
readonly RELAY_DIRECT_FORBIDDEN=(
  talkloft-store
)

# 통합 서버(apps/server)는 두 라이브러리를 함께 아는 유일한 크레이트다. 그래도 서버라서 동기화 키를 다루는 암호
# 크레이트·보안 저장소·UI·녹음·STT 엔진과 기기 쪽 talkloft 크레이트는 들이지 않는다(D-91).
readonly SERVER_FORBIDDEN=(
  argon2 chacha20poly1305 hkdf hmac keyring tauri cpal transcribe-cpp
  talkloft-sync talkloft-host talkloft-runtime talkloft-engine talkloft-platform
)

# host 는 호스트 중립 조립이다: 녹음(cpal)·로컬 STT(transcribe-cpp)·OS 보안 저장소(keyring)·Tauri·파일 로그
# appender·호스트 이름 읽기(gethostname, 기기 이름은 값으로 받는다)와 그것을 담은 위층 크레이트를 모른다(D-72 「크레이트 배치」). Android(talkloft-ffi)가 이 위에 선다.
readonly HOST_FORBIDDEN=(
  tauri tao wry
  cpal transcribe-cpp transcribe-cpp-sys keyring tracing-appender gethostname
  handy-keys enigo objc2 objc2-app-kit
  talkloft-audio talkloft-engine talkloft-platform talkloft-runtime talkloft-eval talkloft-mcp
)
# ffi 는 Kotlin 에 내보내는 크레이트다: host 위에 서고 데스크톱 것(runtime·engine·platform·mcp·eval, keyring·cpal·
# Tauri·파일 로그 appender·호스트 이름 읽기)을 모른다(D-72 「크레이트 배치」). 녹음은 Kotlin 이 PCM 을 밀어 넣는다.
readonly FFI_FORBIDDEN=(
  tauri tao wry
  cpal transcribe-cpp transcribe-cpp-sys keyring tracing-appender gethostname
  handy-keys enigo objc2 objc2-app-kit
  talkloft-engine talkloft-platform talkloft-runtime talkloft-eval talkloft-mcp
)
# audio 의 기본 기능(`capture`)을 끄면 cpal 이 없다: 조각 나누기·리샘플링·VAD 만 남는다(D-72).
readonly AUDIO_NO_DEFAULT_FORBIDDEN=(
  cpal
)

failed=0

# check <패키지> <금지 크레이트>... — 기본 기능으로 본다.
# check_args "<cargo tree 인자>" <패키지> <금지 크레이트>... — 기능을 바꿔 본다(예: --no-default-features).
check() {
  check_args "" "$@"
}

check_args() {
  local args="$1"
  local package="$2"
  shift 2
  local label="$package${args:+ $args}"
  local deps
  # shellcheck disable=SC2086 # args 는 빈 문자열이거나 cargo 인자 몇 개다
  deps="$(cargo tree -p "$package" $args -e normal,build --target all --prefix none --format '{p}' | awk '{print $1}' | sort -u)"
  local name
  for name in "$@"; do
    if grep -qx -- "$name" <<<"$deps"; then
      echo "error: $label 이 금지된 크레이트 $name 에 의존한다:" >&2
      # shellcheck disable=SC2086
      cargo tree -p "$package" $args -e normal,build --target all -i "$name" >&2 || true
      failed=1
    fi
  done
}

# check_direct <패키지> <금지 크레이트>... — 직접(첫 단계) 일반·빌드 의존만 본다.
check_direct() {
  local package="$1"
  shift
  local deps
  deps="$(cargo tree -p "$package" -e normal,build --target all --depth 1 --prefix none --format '{p}' | awk 'NR > 1 {print $1}' | sort -u)"
  local name
  for name in "$@"; do
    if grep -qx -- "$name" <<<"$deps"; then
      echo "error: $package 이 금지된 크레이트 $name 에 직접 의존한다" >&2
      failed=1
    fi
  done
}

# 패키지가 의존하는 talkloft 크레이트가 허용 목록(자기 자신 포함)뿐인지 본다.
check_only_talkloft() {
  local package="$1"
  shift
  local name allowed
  while read -r name; do
    allowed=0
    for ok in "$package" "$@"; do
      [[ "$name" == "$ok" ]] && allowed=1
    done
    if [[ $allowed -eq 0 ]]; then
      echo "error: $package 이 허용되지 않은 talkloft 크레이트 $name 에 의존한다(허용: $*):" >&2
      cargo tree -p "$package" -e normal,build --target all -i "$name" >&2 || true
      failed=1
    fi
  done < <(cargo tree -p "$package" -e normal,build --target all --prefix none --format '{p}' | awk '{print $1}' | sort -u | grep '^talkloft' || true)
}

check talkloft-core "${CORE_FORBIDDEN[@]}"
check talkloft-platform "${PLATFORM_FORBIDDEN[@]}"
check talkloft-sync-proto "${SYNC_PROTO_FORBIDDEN[@]}"
check talkloft-sync "${SYNC_FORBIDDEN[@]}"
check talkloft-sync-server "${SYNC_SERVER_FORBIDDEN[@]}"
check_only_talkloft talkloft-sync-server talkloft-sync-proto
check talkloft-host "${HOST_FORBIDDEN[@]}"
check talkloft-ffi "${FFI_FORBIDDEN[@]}"
check talkloft-opus "${OPUS_FORBIDDEN[@]}"
check_only_talkloft talkloft-opus
check talkloft-relay-proto "${RELAY_PROTO_FORBIDDEN[@]}"
check_only_talkloft talkloft-relay-proto
check talkloft-relay "${RELAY_FORBIDDEN[@]}"
check_direct talkloft-relay "${RELAY_DIRECT_FORBIDDEN[@]}"
check talkloft-server "${SERVER_FORBIDDEN[@]}"
check_args "--no-default-features" talkloft-audio "${AUDIO_NO_DEFAULT_FORBIDDEN[@]}"

if [[ $failed -ne 0 ]]; then
  exit 1
fi
echo "ok: talkloft-core·talkloft-platform·talkloft-sync-proto·talkloft-sync·talkloft-sync-server·talkloft-host·talkloft-ffi·talkloft-opus·talkloft-relay-proto·talkloft-relay·talkloft-server·talkloft-audio(기본 기능 없음) 에 금지 의존 없음"
