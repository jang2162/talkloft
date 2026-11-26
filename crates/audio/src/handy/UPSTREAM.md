# UPSTREAM — Handy `audio_toolkit`

이 디렉터리는 Handy 의 녹음·리샘플링·VAD 코드를 가져온 것이다(D-04, workspace.md 「가져온 코드 관리」).

| 항목 | 값 |
| --- | --- |
| 원본 저장소 | <https://github.com/cjpais/Handy> |
| 원본 경로 | `src-tauri/src/audio_toolkit/` |
| 원본 커밋 | `48a3d8e9ee456c1c6a3b7223779271c457890b4d` (커밋 일자 2026-10-10) |
| 가져온 날짜 | 2026-10-14 |
| 라이선스 | MIT, Copyright (c) 2025 CJ Pais. 전문은 저장소 루트 `THIRD_PARTY_NOTICES.md` 「Handy」 절 |

가져온 그대로의 사본은 이 디렉터리를 처음 넣은 커밋(`Import Handy audio_toolkit verbatim at 48a3d8e`)에 있다. talkloft 가 바꾼 것은 그 커밋과의 diff 로 본다.

```sh
git log --format=%H -1 --grep 'Import Handy audio_toolkit verbatim' -- crates/audio/src/handy
git diff <위 해시> -- crates/audio/src/handy
```

## 원본 커밋을 고른 기준

원본 커밋은 engine 이 가져오는 `engine_supervisor/` 와 같은 커밋이다. 이 커밋의 `Cargo.toml`·`Cargo.lock` 이 설계(workspace.md 「공통 규칙」)의 고정 판과 맞는다.

| 의존성 | Handy `Cargo.toml` | Handy `Cargo.lock` | talkloft 루트 `Cargo.toml` |
| --- | --- | --- | --- |
| `cpal` | `0.16.0` | 0.16.0 | `0.16` |
| `rubato` | `0.16.2` | 0.16.2 | `0.16` |
| `rtrb` | `0.4.0` | 0.4.0 | `0.4.0` |
| `rustfft` | `6.4.0` | 6.4.1 | `6.4.1` |
| `earshot` | `1.2.2` | 1.2.2 | `1.2.2` |
| `vad-rs` | git `cjpais/vad-rs`, 브랜치 지정 없음 | `2a412ed858695b9251f3f5a1a20d95b59fa7c498` | git, `rev = "2a412ed858695b9251f3f5a1a20d95b59fa7c498"` |

`vad-rs` 는 Handy 가 브랜치를 고정하지 않으므로, Handy `Cargo.lock` 이 이 커밋에서 잠근 해시를 `rev` 로 고정한다. `vad-rs` 는 `ort =2.0.0-rc.12` 에 의존하고, `ort-sys` 빌드 스크립트가 빌드할 때 ONNX Runtime 바이너리를 내려받는다.

이 커밋 다음의 Handy 는 녹음·리샘플링을 `handy-recorder` 크레이트로, Silero 를 transcribe.cpp 의 VAD 로 옮겼다. 그 판을 따르려면 결정부터 바꿔야 한다(D-04·D-21 의 고정 판이 바뀐다).

## 가져오지 않은 파일

| 원본 파일 | 이유 |
| --- | --- |
| `text.rs`, `lang_id.rs` | 받아쓴 텍스트 처리(군말 제거·사용자 단어·언어 감지)다. talkloft 는 사전 치환과 정리를 core 가 맡는다(providers.md) |
| `bin/cli.rs` | Handy 개발용 녹음 CLI. 녹음을 WAV 로 디스크에 쓴다(구현 안내 규칙 4) |
| `audio/utils.rs` | WAV 읽기·쓰기(`hound`). 오디오를 디스크에 쓰지 않는다(규칙 4). 평가 WAV 읽기는 eval 몫이다 |

## talkloft 가 바꾼 것

| 파일 | 바꾼 것 | 이유 |
| --- | --- | --- |
| 모든 파일 | 맨 위에 출처·저작권 두 줄 주석을 넣었다 | 원본 파일에는 저작권 주석이 없다. 가져온 코드임을 파일만 열어도 알게 한다(규칙 15) |
| 모든 파일 | `crate::audio_toolkit` → `crate::handy` | 모듈 위치 |
| `audio/recorder.rs` | `log::` 매크로 → `tracing::` | 로그는 `tracing` 하나(workspace.md 「공통 규칙」). 남기는 값은 장치 이름·샘플레이트·채널 수·샘플 개수·시간뿐이다(logging.md) |
| `vad/mod.rs` 외 VAD 파일 | `anyhow` → `VadError`(thiserror) 와 `bail!` 매크로 | 라이브러리 크레이트는 `thiserror` 로 오류를 정의한다(workspace.md 「공통 규칙」) |
| `audio/recorder/tests.rs` | 시험용 VAD 의 반환 타입을 `VadError` 쪽으로 | 위와 같음 |
| `mod.rs`, `audio/mod.rs` | 가져오지 않은 파일의 `mod`·`pub use` 를 지웠다 | 위 「가져오지 않은 파일」 |
| `audio/device.rs` | `list_output_devices` 를 지웠다 | 출력 장치는 Handy 의 효과음용이다. talkloft 설계에 효과음이 없다 |
| `vad/smoothed.rs` | 시작 판정 때 이미 내보낸 프레임을 프리롤에서 다시 내지 않는다(`filter(\|f\| !f.emitted)`) | 상류가 원본 커밋 다음에 고친 버그(Handy `7b2a28a`)를 미리 옮겼다. 쉼 직후 말소리의 프리롤이 앞 조각 말끝과 겹쳐 같은 소리가 두 조각에 들어간다. 시험 `preroll_does_not_repeat_hangover_frames` |
| `vad/smoothed.rs` | 시험 하나 추가(위) | 위 수정의 회귀 방지 |
| `vad/smoothed.rs` | 안쪽 VAD 가 실패하면 버퍼의 프레임을 모두 내보낸 것으로 표시한 뒤 오류를 낸다. 시험 `failed_frame_is_not_repeated_in_preroll` | 부르는 쪽(`crate::segment`, 이 디렉터리의 `handle_frame`)은 판정 못 한 프레임을 말소리로 넘긴다. 표시하지 않으면 바로 뒤 시작 판정의 프리롤이 그 프레임을 다시 내고, 그보다 오래된 프레임을 그 뒤에 낸다 |
| `vad/smoothed.rs` | `BufferedFrame` 주석의 「`emitted`·`voiced` 는 진단용이고 내보내기에 영향이 없다」를 고쳤다 | 위 프리롤 수정 뒤로는 `emitted` 가 프리롤에서 다시 낼 프레임을 거른다. 원래 주석이 틀린 말이 됐다 |
| `audio/recorder.rs` | 정지 때 일시 정지 확인을 기다리는 동안 스트림 오류(`stream_error`)가 켜져 있으면 기다리지 않는다. 시험 `stop_after_stream_error_returns_without_waiting_for_pause`(`audio/recorder/tests.rs`) | 장치를 뽑으면 일시 정지를 확인해 줄 콜백이 다시 오지 않아, `stop` 을 부른 스레드(core 의 받아쓰기 끝내기)가 `PAUSE_ACK_TIMEOUT`(2초)만큼 막혔다. 기다리지 않아도 스트림은 다음 시작 때 다시 연다(원래의 복구 방식) |
| `mod.rs`, `audio/mod.rs`, `utils.rs` | cpal 에 닿는 것(`audio/device.rs`·`audio/recorder.rs` 모듈, 그 다시 내보내기, `get_cpal_host`)에 `#[cfg(feature = "capture")]` 를 붙였다 | 크레이트의 `capture` 기능(기본 켜짐)을 끄면 cpal 없이 조각 나누기·리샘플링·VAD 만 빌드한다(D-72: Android 는 녹음을 Kotlin 이 한다). 코드 본문은 그대로다 |
| 여러 파일 | `cargo fmt` 줄바꿈 | 워크스페이스 포맷 |

`audio/recorder.rs` 의 녹음 동작(링 버퍼, 일시 정지 경계, 리샘플러 꼬리 비우기, 장치 재연결)은 위 표의 스트림 오류 때 기다리지 않는 것 말고는 바꾸지 않았다. talkloft 는 녹음기를 VAD 없이(`VadPolicy::Disabled`) 열고, 쉼으로 조각을 자르는 일은 `crate::segment` 가 한다.

## 상류 변경 확인 (분기마다, D-04 운영 원칙)

원본 경로가 녹음 부분을 `handy-recorder` 로 옮긴 뒤이므로, 원본 커밋 이후의 변경은 세 곳을 본다.

```sh
git -C <Handy 클론> log --oneline 48a3d8e9ee456c1c6a3b7223779271c457890b4d..origin/main -- \
  src-tauri/src/audio_toolkit src-tauri/Cargo.toml
# 녹음·리샘플링: https://github.com/handy-computer/handy-recorder
```
