# UPSTREAM: Handy `engine_supervisor`

- 원본 저장소: <https://github.com/cjpais/Handy> (MIT, 저작권 고지는 루트 `THIRD_PARTY_NOTICES.md`)
- 원본 커밋: `48a3d8e9ee456c1c6a3b7223779271c457890b4d` (2026-10-10)
- 가져온 날짜: 2026-10-14
- 근거: [D-04](../../../../docs/adr/d-04-handy-reuse.md), [workspace.md 「가져온 코드 관리」](../../../../docs/guides/design/workspace.md#가져온-코드-관리-d-04)

| 원본 경로 | 이 저장소 |
| --- | --- |
| `src-tauri/src/engine_supervisor/mod.rs` | `mod.rs` |
| `src-tauri/src/engine_supervisor/protocol.rs` | `protocol.rs` |
| `src-tauri/src/engine_supervisor/supervisor.rs` | `supervisor.rs` |
| `src-tauri/src/engine_supervisor/worker.rs` | `worker.rs` |
| `src-tauri/src/memory.rs` | `memory.rs` |

`redact.rs`는 talkloft가 새로 쓴 파일이다. 원본 그대로의 사본은 제목이 「Import Handy engine_supervisor verbatim at 48a3d8e」인 커밋에 있다. 바꾼 내용 전체는 그 커밋과 비교해 본다(해시는 리베이스로 바뀔 수 있어 제목으로 찾는다).

```bash
git diff "$(git log --format=%H -1 --grep 'Import Handy engine_supervisor verbatim')" -- crates/engine/src/supervisor/
```

## 왜 이 커밋인가

이 커밋은 `transcribe-cpp` 0.3.1과 `vad-rs`를 쓰고, `engine_supervisor`가 들어온 `c8262ab`(2026-10-07) 뒤이자 transcribe-cpp 0.4.0으로 올린 `1b011a1`(2026-10-12) 바로 앞이다. 그 뒤 Handy는 녹음을 `handy-recorder` 크레이트로, VAD를 transcribe-cpp 0.4.0으로 옮겼는데(`a42131d`, `3985508`), 녹음 모듈을 Handy 에서 복사해 두고(`talkloft-audio`) VAD 를 커밋 고정 `vad-rs` 로 쓰는 설계(D-04·D-21)와 맞지 않는다. `talkloft-audio`도 같은 커밋에서 가져온다.

`53db4cb`(2026-10-14) 판과의 `engine_supervisor` 차이는 `worker.rs` 한 곳뿐이다: transcribe-cpp 0.4.0에서 `Model::capabilities()`가 `Result`를 돌려주게 되어 `.map_err(...)?`가 붙었다.

## 바꾼 점

| 파일 | 바꾼 것 | 이유 |
| --- | --- | --- |
| 전부 | 맨 위에 저작권 주석 두 줄 | 원본 파일에 저작권 주석이 없다. 규칙 15 |
| `mod.rs` | 로그 수준 환경 변수 `HANDY_TRANSCRIBE_WORKER_LOG` → `TALKLOFT_TRANSCRIBE_WORKER_LOG`, 기본 수준 `warn`(`DEFAULT_WORKER_LOG_LEVEL`) | workspace.md 「고칠 것」, logging.md 「워커 로그 수준은 warn이 기본」 |
| `mod.rs` | `memory`·`redact` 모듈, `SupervisorOptions` 공개, `supervisor` 모듈에 `#[allow(clippy::module_inception)]` | 원본 배치를 유지해 분기 비교를 파일 대 파일로 하려고 |
| `worker.rs` | 결함 주입 환경 변수 `HANDY_WORKER_FAULT*` → `TALKLOFT_WORKER_FAULT*`, Linux 프로세스 이름 `Talkloft-worker`, `crate::memory` → `super::memory` | 이름 |
| `worker.rs`, `protocol.rs` | `LoadedInfo`에 `supports_vocabulary`·`supports_context_prompt` | providers.md: 모델이 받지 않는 용어 목록·문맥 프롬프트는 버리고 경고만 남긴다. 그러려면 `Feature::Vocabulary`·`Feature::ContextPrompt`를 알아야 한다 |
| `protocol.rs` | `Request`·`Response`의 `Debug`를 변형 이름만 출력하게(`kind()`) | 요청에는 프롬프트·용어, 응답에는 전사 텍스트가 있다. 원본은 `unexpected()` 오류 메시지에 `{response:?}`를 넣는다. 규칙 3, D-24 |
| `supervisor.rs` | 부모 쪽 로그를 `log` → `tracing`, 워커 로그를 `engine` 대상으로 다시 남김 | workspace.md 「공통 규칙」, logging.md 「엔진 워커」. 워커 안은 transcribe.cpp가 `log`로 내보내므로 그대로 `log` |
| `supervisor.rs` | 워커 로그 수준을 부모의 `log::max_level()` 대신 환경 변수(없으면 `warn`)로 넘김 | 부모가 `tracing`이라 `log::max_level()`이 뜻이 없다 |
| `supervisor.rs` | 워커 표준 오류 줄을 다시 남기거나 충돌 보고에 붙이기 전에 `redact.rs`로 가림. 실행 전 `RunOptions`의 `prompt`·`vocabulary`·`prefix`를 등록 | logging.md: `prompt`·`vocabulary` 값이 들어간 워커 로그 줄은 길이만 남긴다 |
| `supervisor.rs` | `EngineError`를 `thiserror`로 | workspace.md 「공통 규칙」 |
| `supervisor.rs` | 워커 환경에서 `TRANSCRIBE_DUMP_DIR`와 `TRANSCRIBE_*DUMP*` 이름을 모두 지움(`remove_dump_variables`). 명시한 `worker_env`보다 뒤에 적용 | transcribe.cpp는 `TRANSCRIBE_DUMP_DIR`가 있으면 릴리스 빌드에서도 mel 입력 등 오디오에서 나온 텐서를 파일로 쓴다. 규칙 4 |
| `supervisor.rs` | `SupervisorOptions { gpu_allowed, worker_env }`와 `EngineSupervisor::with_options`. `Worker::spawn`이 환경과 가리개를 받음 | 통합 시험이 프로세스 환경을 건드리지 않고 자기 워커에만 결함을 주입하려고. `new(gpu_allowed)`는 그대로 |
| `supervisor.rs`, `mod.rs` | `TranscribeTicket`·`EngineSupervisor::ticket`·`transcribe_with`. 표를 잡은 뒤의 취소는 그 전사를 멈춘다(보내기 전에 온 취소도). 표에 모델(`LoadSpec`)이 있으면 지금 올라간 모델과 경로가 다를 때 그 모델로 바꿔 올린 뒤 전사한다(`runs_another_model`). 취소 확인이 모델 바꾸기보다 먼저다. `transcribe` 는 지금 잡은 모델 없는 표로 부른다. 시험 `a_ticket_sees_a_cancel_that_came_before_the_call`·`another_model_is_told_apart_by_path` | `TranscribeCppStt` 가 블로킹 작업을 띄우기 전·후에 온 취소를 놓치지 않게, 그리고 다른 프로필 모델이 올라간 뒤 앞 핸들의 전사가 그 모델로 돌지 않게(models.md 「올리기와 준비 운전」) |
| `worker.rs` | transcribe-cpp 0.6.0 의 API: `Model::capabilities()` 가 `Result` 라 `.map_err(...)?`(실패하면 올리기 오류), `ModelOptions` 의 새 칸은 `no_mmap: true`·`metadata_only: false` | `no_mmap: true` 는 0.3.x 처럼 가중치를 메모리에 복사한다. 0.6 의 기본(파일 매핑)은 워커 메모리 계산이 달라지는 동작 변경이라 따로 정한다([D-84](../../../../docs/adr/d-84-cohere-transcribe2.md)) |
| `supervisor.rs` | 사용자에게 보이는 문구의 `Handy` → `talkloft`, 시험 환경 변수 `HANDY_*` → `TALKLOFT_*`, 시험의 WAV 읽기를 `hound`로 | 이름. 원본 시험은 Handy `audio_toolkit`의 WAV 읽기를 쓴다 |

녹음 오디오를 디스크에 쓰는 코드는 원본에 없다(규칙 4). 네이티브 쪽 텐서 덤프는 위 표의 환경 변수 제거로 막는다. 결함 주입의 표식 파일(`TALKLOFT_WORKER_FAULT_ONCE`)은 디버그 빌드에서만 컴파일된다.

## 분기마다 확인

```bash
git -C <Handy 클론> log --oneline 48a3d8e9ee456c1c6a3b7223779271c457890b4d..main -- \
  src-tauri/src/engine_supervisor src-tauri/src/memory.rs
```

transcribe-cpp 는 0.6.0 이다([D-84](../../../../docs/adr/d-84-cohere-transcribe2.md) 3, 확정). 원본의 0.4 대응(`1b011a1`)과 그 뒤 판 대응은 들이지 않는다. 깨진 API 는 위 「바꾼 점」 표의 `worker.rs` 줄대로 맞춘다. 판을 다시 바꾸는 것은 D-84 3(D-04·D-21 의 고정 판을 보완한 항목)을 바꾸는 결정이다.
