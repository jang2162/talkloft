# D-04 Handy 부품 사용 방식

- 상태: 확정 (2026-10-09). [D-39](d-39-whisper-no-stt-vocabulary.md)에서 보완(Whisper에는 STT 용어 목록을 넘기지 않는다. 「다른 결정에 주는 영향」의 D-12·D-13 줄). [D-84](d-84-cohere-transcribe2.md) 3에서 보완(`transcribe-cpp`·`transcribe-cpp-sys` 고정 판은 `=0.6.0`. 아래 표의 0.3.1 은 이 결정 때의 판이다)
- 조사 기준: Handy main 브랜치(`Cargo.toml` 기준 v0.9.8), crates.io API, 2026-10-09

## 결정

STT 엔진 `transcribe-cpp`는 crates.io 버전을 고정해 의존한다. 녹음·VAD·엔진 격리 모듈은 Handy 저장소에서 MIT 저작권 고지와 함께 core로 복사한다.

기획서가 "Handy 크레이트"로 묶은 부품 중 독립 크레이트는 일부뿐이고, 핵심 로직 상당 부분은 Handy 앱 내부 모듈이기 때문이다.

## 독립 크레이트

| 부품 | Handy에서의 쓰임 | 배포·라이선스 | 결정 |
| --- | --- | --- | --- |
| [`transcribe-cpp`](https://crates.io/crates/transcribe-cpp) | Whisper 등 GGUF STT 엔진 | crates.io 0.3.1, MIT, 2026-10-04 갱신 | 버전 고정 의존. macOS `metal`, Windows `vulkan` |
| [`transcribe-rs`](https://crates.io/crates/transcribe-rs) | ONNX 전용 엔진(Parakeet 등) | crates.io 0.3.12, MIT | MVP에서 제외. 한국어 후보 모델이 모두 transcribe-cpp에 있음 |
| [`handy-keys`](https://crates.io/crates/handy-keys) | 전역 단축키 | crates.io 0.3.4, MIT | 사용 (`rdev` 대신) |
| `vad-rs` (Silero) | Handy 기본 VAD | Handy 포크를 git으로 의존. crates.io판 0.1.5는 2024-12 이후 갱신 없음 | 커밋 고정 git 의존 |
| [`earshot`](https://crates.io/crates/earshot) | 대체 VAD | crates.io 1.2.2, MIT/Apache-2.0 | Silero와 평가 세트로 비교할 후보 |
| `cpal`, `rubato` | 오디오 입력, 리샘플링 | crates.io. Handy는 0.16.0 / 0.16.2 고정 (최신 0.18.2 / 5.0.1) | 복사하는 코드와 맞춰 Handy 버전 그대로 |
| `enigo` | 붙여넣기 키 입력 | crates.io 0.6.1, MIT | 사용 |
| `rdev` | `Cargo.toml`에만 있고 소스에서 쓰지 않음 | - | 제외 |

## Handy 앱 내부 모듈 (크레이트 아님)

| 모듈 | 하는 일 | 규모·Tauri 의존 | 결정 |
| --- | --- | --- | --- |
| `audio_toolkit` | 녹음(링 버퍼), 리샘플링, VAD 추상화(Silero·Earshot, 스무딩·프리롤) | 약 3,300줄, 의존 없음 | core로 복사 |
| `engine_supervisor` | transcribe.cpp를 자식 프로세스에서 실행, GPU 충돌·멈춤 시 CPU 워커로 재시도 | 약 2,800줄, 의존 없음 | core로 복사 |
| `paste_tx` | macOS·Windows 붙여넣기와 클립보드 처리 | 약 1,200줄, Tauri 의존 | 데스크톱 셸로 옮겨 적응 |
| `shortcut` | handy-keys·Tauri 단축키 연결 | 약 2,300줄, Tauri 의존 | 참고만. 단축키는 `handy-keys`로 직접 구현 |

## 다른 결정에 주는 영향

- D-05: transcribe-cpp가 Qwen3-ASR 0.6B·1.7B를 지원한다. 두 STT 후보를 같은 엔진으로 비교할 수 있다.
- D-12·D-13: Whisper와 Qwen3-ASR 모두 용어 목록(`vocabulary`)과 문맥 프롬프트(`prompt`)를 받는다. STT 용어 힌트와 "앞 조각 텍스트를 다음 조각에 넘기기"를 엔진 기능으로 처리한다.
- D-01·D-03: Handy는 Windows x86_64에서 CUDA가 아니라 Vulkan으로 배포한다. transcribe-cpp에 `cuda` 기능은 있지만 문서는 Linux 빌드만 안내한다. Windows는 Vulkan을 기본으로 두고 CUDA는 지연 비교 후 선택한다.
- 기획서의 "Whisper 모델 충돌 이슈"는 Handy가 엔진 프로세스 격리(`engine_supervisor`)로 대응하고 있다. 이 모듈을 가져오면 함께 해결된다.

## 운영 원칙

- 복사한 모듈은 가져온 Handy 커밋을 기록해 둔다.
- 분기마다 해당 경로의 변경만 훑어 필요한 수정을 수동으로 반영한다.
- 가져온 파일에는 Handy의 MIT 저작권 고지를 유지한다.

## 출처

- [Handy `Cargo.toml`](https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml)
- [transcribe.cpp README](https://github.com/handy-computer/transcribe.cpp)
- [transcribe.cpp 프롬프팅 문서](https://github.com/handy-computer/transcribe.cpp/blob/main/docs/prompting.md)
- crates.io API 조회 (2026-10-09)
