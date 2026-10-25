# 결정 로그

결정 항목 42개 중 38개가 확정됐다(D-03은 임시 확정). D-17~D-20은 후속 기능이다. D-27~D-35는 구현 1단계에서 나온 사용자 결정, D-36은 구현 1단계의 설정 DB 작업에서, D-37은 첫 수동 확인에서 정한 작은 결정, D-38은 수동 확인을 기다리던 사용자 결정(녹음 알약 창의 종류), D-39는 받아쓰기 기록에서 찾은 STT 문제(Whisper가 받아쓴 `Glossary`)로 정한 결정, D-40은 Windows 지원 시점을 옮긴 사용자 결정, D-41·D-42는 앞 판단 기록의 이월 항목을 정리하며 정한 작은 결정(판 올리기 전 백업을 다시 만들지 않는 조건, STT 요청에서 버린 필드의 로그 수준)으로 앞 결정을 보완하거나 일부 대체한다. 남은 것 중 D-05~D-07, D-13은 평가 세트(D-14)로 구현 1단계에서 정한다. 결정은 이 표에 한 줄로 남기고, 근거는 ID별 문서에 적는다.

상태: 미결 → 검토 중 → 확정. 확정된 결정을 바꿀 때는 새 ID로 결정을 추가하고 기존 문서에 "대체됨"을 적는다.

| ID | 결정 항목 | 상태 | 결론 | 선택지·판단 기준 |
| --- | --- | --- | --- | --- |
| [D-01](d-01-mvp-platform.md) | MVP 대상 플랫폼 | 확정, D-40으로 일부 대체 | macOS(Apple Silicon)와 Windows(NVIDIA GPU)를 지원. 지원 시점은 D-40(Windows는 9단계 뒤) | 텍스트 입력, 권한, GPU 가속을 두 OS에서 모두 검증해야 함 |
| [D-02](d-02-doc-structure.md) | 설계 문서 관리 | 확정, D-26으로 일부 대체 | 설계 문서는 이 저장소 `docs/`에서 관리, Claude Docs 기획서는 원본으로 동결. 경로는 D-26 | |
| [D-03](d-03-hardware.md) | 기준 하드웨어 사양 | 임시 확정 | macOS Apple Silicon 메모리 16GB 이상, Windows NVIDIA VRAM 8GB 이상 + RAM 16GB 이상. D-05·D-06 뒤 재검토 | |
| [D-04](d-04-handy-reuse.md) | Handy 부품 사용 방식 | 확정 | `transcribe-cpp`는 crates.io 버전 고정, 녹음·VAD·엔진 격리 모듈은 Handy에서 core로 복사 | |
| D-05 | STT 모델 | 미결 | | whisper-large-v3-turbo와 Qwen3-ASR-1.7B를 평가 세트로 비교 (둘 다 transcribe-cpp 지원) |
| D-06 | 로컬 LLM 모델 | 미결 | | 한국어에 강한 3~8B 인스트럭트 모델(Qwen, Gemma, EXAONE 계열) |
| D-07 | API LLM 기본 제공자 | 미결 | | Anthropic, OpenAI, Gemini의 빠른 소형 등급을 평가 세트로 품질·지연 비교 |
| [D-08](d-08-provider-interface.md) | STT·LLM 제공자 인터페이스 | 확정, D-30으로 일부 대체 | STT·LLM 각각 요청 한 건 단위 async trait, 문맥·폴백은 core 오케스트레이터가 담당(VAD 조각 나누기는 audio, D-30). 타임아웃 2초, 발화 예산 3.5초 ([설계](../guides/design/providers.md)) | |
| [D-09](d-09-config-schema.md) | 설정 파일 스키마 | 확정, D-27로 일부 대체 | `config.yaml`(기기별), `profiles.yaml`, `dictionary.yaml`(동기화 대상) 세 파일 형식. 원본은 앱의 설정 DB이고 YAML은 가져오기·내보내기 형식(D-27) ([설계](../guides/design/config.md)) | |
| [D-10](d-10-storage-schema.md) | 로컬 저장소 스키마 | 확정 | SQLite `utterance`·`correction`·`device`, ULID와 톰스톤으로 동기화 대비. `fix_last` 단축키로 수정 수집 ([설계](../guides/design/storage.md)) | |
| [D-11](d-11-text-insertion.md) | OS별 텍스트 입력과 포커스 앱 감지 | 확정 | 녹음 시작 때 포커스 앱 기록, 같은 앱일 때만 클립보드 붙여넣기, 읽기 영수증 뒤 클립보드 복원 ([설계](../guides/design/text-insertion.md)) | |
| [D-12](d-12-cleanup-prompt.md) | LLM 정리 프롬프트와 답변 방지 규칙 | 확정 | `<TRANSCRIPT>` 태그 + 한국어 규칙 + 스타일 3종, 출력 검사(길이 비율, 영어 용어 보존) 실패 시 다음 제공자 ([설계](../guides/design/cleanup-prompt.md)) | 문구와 기준값은 D-14로 조정 |
| D-13 | 스트리밍 파라미터 | 미결 | | 쉼 기준 300~500ms, 강제 분할 10~15초, 일괄 처리 전환 조건 |
| [D-14](d-14-evaluation.md) | 평가 세트 구성 | 확정 | 내 발화 50개(dev 40, holdout 10), 정답 두 가지(verbatim, expected), core를 쓰는 `talkloft eval`로 채점 ([설계](../guides/design/evaluation.md)) | |
| [D-15](d-15-microphone.md) | 사용할 마이크 | 확정 | 기준은 맥북 프로 내장 마이크(주 사용). USB 마이크(썬더볼트 독)는 지원하되 평가는 동시 녹음으로 참고 지표만 ([설계](../guides/design/evaluation.md#마이크-비교)) | |
| [D-16](d-16-hotkeys-profiles.md) | 녹음 단축키와 프로필 | 확정, D-31로 일부 대체 | VoiceInk 방식: 단축키 동작 4가지(기본 hybrid), 프로필마다 전용 단축키·대상 앱·STT·LLM 설정. Windows 기본 녹음 키는 D-31 ([설계](../guides/design/hotkeys-profiles.md)) | |
| [D-17](d-17-playground.md) | 플레이그라운드 (후속 기능) | 확정, D-27로 일부 대체 | 발화별 트레이스 기록, `talkloft` CLI·MCP 서버·에이전트 스킬로 확인·다시 돌리기·프롬프트 사용자 층 수정(제안→확인→적용, 버전·롤백) ([설계](../guides/design/playground.md)) | |
| [D-18](d-18-stats-dashboard.md) | 사용 통계 대시보드 (후속) | 확정 | 사용량·절약 시간·품질·속도·비용을 로컬 기록에서 계산, 앱 통계 탭·`talkloft stats`·MCP로 제공 ([설계](../guides/design/stats-dashboard.md)) | |
| [D-19](d-19-floating-ui.md) | 플로팅 UI와 미리보기 편집 (후속) | 확정 | 녹음 알약에 프로필 표시, 프로필별 `auto`/`preview`/`preview_on_change`, 문장 조각 단위 고치기·원문 되돌리기·다시 말하기 ([설계](../guides/design/floating-ui.md)) | |
| [D-20](d-20-selection-context.md) | 선택 텍스트 맥락과 명령 편집 (후속) | 확정 | 녹음 시작 때 선택 텍스트를 읽어 맥락으로 사용, `edit_selection` 단축키는 선택 텍스트를 말로 고치는 명령 방식 ([설계](../guides/design/selection-context.md)) | |
| [D-21](d-21-workspace.md) | 저장소와 크레이트 구조 | 확정, D-40으로 일부 대체 | 라이브러리 10개 + 실행 파일 2개(`talkloft-app`, `talkloft` CLI). core는 OS·UI를 모르고 trait으로 구현을 주입받음. Handy 코드는 출처 기록과 함께 audio·engine·platform에 복사 ([설계](../guides/design/workspace.md)). 라이선스 MIT | |
| [D-22](d-22-models.md) | 모델 관리 | 확정 | 카탈로그를 실행 파일에 내장, Hugging Face 고정 리비전에서 받아 sha256 검증, 앱·CLI가 같은 모델 폴더 사용, 시작 때 준비 운전 ([설계](../guides/design/models.md)) | |
| [D-23](d-23-onboarding.md) | 첫 실행 안내 | 확정 | 데이터 흐름 안내 → 권한(마이크·접근성) → 마이크 → 모델 받기 → 단축키 연습 → LLM → 프로필 → 다른 앱에서 해 보기, 건너뛴 항목은 트레이 "준비 상태"로 ([설계](../guides/design/onboarding.md)) | |
| [D-24](d-24-logging.md) | 로그와 진단 정보 | 확정 | 로그에는 ID·시간·오류 같은 메타데이터만, 내용은 기록 DB에만. 시간 제한 내용 디버그 모드, 누출 시험, 수동 진단 정보 내보내기 ([설계](../guides/design/logging.md)) | |
| [D-25](d-25-distribution.md) | 배포: 서명, 설치 파일, 업데이트 | 확정 | 지금은 고정 자체 서명 인증서로 개발 빌드 서명(권한 유지). 공개 배포 때 Developer ID 서명·공증, Windows 서명, `.dmg`·NSIS, Tauri 업데이터(자동 확인은 사용자에게 물음) ([설계](../guides/design/distribution.md)) | 공개 배포 시점 미정 |
| [D-26](d-26-docs-layout.md) | 문서 배치 | 확정 | `docs/` 직속 문서 없이 수명별 갈래(`guides/`, `adr/`)에 두고 파일 이름은 소문자 kebab-case. 팀 공용 지침 `base` 스택을 따름. D-02의 경로 표를 대체 | |
| [D-27](d-27-settings-store.md) | 설정 저장 | 확정 | 설정의 주인은 앱. 원본은 데이터 폴더의 `settings.db`(기록 DB와 다른 파일), YAML은 가져오기·내보내기 형식. 1단계 설정 화면은 기본 항목·사전·로그·진단, 나머지는 가져오기·내보내기 ([설계](../guides/design/config.md)) | D-09·D-17 일부 대체 |
| [D-28](d-28-profiles-dictionary-stt-timeout.md) | 기본 프로필이 없을 때, 사전 접미사, STT 시간 제한 | 확정 | `default`가 없거나 꺼졌으면 프로필 없이 기본값, 사전 치환은 `들`·`하다` 활용형도 허용, STT 제공자별 `timeout_ms`(값은 D-05 뒤) ([설계](../guides/design/config.md)) | D-08·D-09·D-16 보완 |
| [D-29](d-29-llm-params-guard.md) | LLM 요청 매개변수와 출력 검사 기준 | 확정 | `temperature` 0은 받는 제공자에만, `effort`·`reasoning_effort` 선택 필드, 트레이스는 실제로 보낸 값만. 용어 손실 30% 「넘으면」, 기준값은 내장값만, `disabled` 사유 ([설계](../guides/design/cleanup-prompt.md)) | D-12·D-10 보완 |
| [D-30](d-30-recording-pipeline.md) | VAD 조각 나누기의 자리, 로컬 STT 취소, 무음·끊긴 녹음 | 확정 | 조각 나누기는 `talkloft-audio`, 로컬 STT 취소는 워커 종료 뒤 다시 올려 준비 운전, 무음은 `empty`, 끊긴 녹음은 성공한 조각으로 계속 ([설계](../guides/design/providers.md)) | D-08 일부 대체, D-10 보완 |
| [D-31](d-31-hotkeys-paste-behavior.md) | Windows 기본 녹음 키, 다시 처리, 붙여넣기 대기와 취소 | 확정 | Windows 임시 기본 `ctrl+alt+space` + hybrid, `retry_last` 처리 중 누름 무시, `retry_of`는 필요할 때, 붙여넣기 10초 상한·게시 직후 취소 무시는 지금대로 ([설계](../guides/design/hotkeys-profiles.md)) | D-16 일부 대체, D-11 보완 |
| [D-32](d-32-dev-build-silero.md) | macOS 개발 빌드 식별자와 Silero VAD 모델 파일 | 확정 | `scripts/macos-dev-build.sh`, `dev.talkloft.desktop`·`dev.talkloft.cli` 고정. Silero 모델은 빌드가 고정 주소에서 받아 sha256 확인 뒤 리소스로, 개발자는 같은 스크립트 + `TALKLOFT_SILERO_MODEL` ([설계](../guides/design/models.md)) | D-25·D-22 보완 |
| [D-33](d-33-diagnostics-overwrite.md) | 진단 정보 zip 덮어쓰기 | 확정 | 앱 대화 상자에서 바꾸기를 승인한 경우만 임시 파일 + 바꿔치기로 덮어씀, CLI `--output`은 거부 ([설계](../guides/design/logging.md)) | D-24 보완 |
| [D-34](d-34-eval-tail-latency.md) | 평가 꼬리 지연의 기준 시각 | 확정 | WAV 끝을 키를 뗀 순간으로, 녹음은 말을 끝내면 바로 멈춤. 끝 무음이 크게 갈리면 `release_ms` ([설계](../guides/design/evaluation.md)) | D-14 보완 |
| [D-35](d-35-eval-reasoning-cut-recording.md) | 평가 설정의 추론 매개변수, 끊긴 녹음의 알림 | 확정 | LLM 평가 설정에는 `effort`·`reasoning_effort`를 가장 낮은 값으로 명시(앱 기본 설정은 그대로), 끊긴 녹음을 남은 조각으로 입력할 때 알리지 않음 ([설계](../guides/design/evaluation.md)) | D-12·D-14·D-30 보완 |
| [D-36](d-36-settings-recovery-export-typing-keys.md) | 복구한 설정 DB의 안내 모드, 읽지 못함 알림, 설정 내보내기 덮어쓰기, 입력 키 단축키 | 확정 | 초기화·가져오기로 만든 설정 DB는 다시 시작한 실행에서 「새로 만듦」이 아님, 읽지 못함은 설정 창과 트레이 할 일로 알림, 설정 내보내기는 화면에서 승인한 같은 이름 파일만 바꿔치기(하나라도 미승인이면 안 씀), `cancel` 밖의 늘 등록되는 단축키는 입력 키·Shift 입력 키를 받지 않음 ([설계](../guides/design/config.md)) | D-27·D-23·D-16 보완. 「확인할 것」 중 가져오기 검증의 입력 키 거부와 platform 거부 문구는 구현에 반영됨 |
| [D-37](d-37-accessibility-granted-while-running.md) | 실행 중에 켠 접근성 권한 | 확정 | `AXIsProcessTrusted()`가 거짓이면 「설정 열기」를 누른 뒤에만 능동 키 탭 생성으로 한 번 더 확인(키 보내기는 쓰지 않음), 권한 단계는 단축키 감시가 돌 때만 넘기고 아니면 「앱 다시 시작」, 다시 켠 실행은 기록 없는 첫 단계부터 ([설계](../guides/design/onboarding.md)) | D-23 보완. 탭 판정이 실행 중 권한을 잡는지·요청 창이 뜨는지는 수동 확인 |
| [D-38](d-38-macos-accessory-pill-full-screen.md) | macOS 녹음 알약과 다른 앱의 전체 화면 | 확정 | macOS 활성화 정책은 늘 Accessory(`Info.plist` `LSUIElement` + `run` 앞 `set_activation_policy`), 알약은 `CanJoinAllSpaces`·`FullScreenAuxiliary` + 창 레벨 1000, 활성화하지 않는 일반 창 그대로. 사람이 연 창은 열 때 앞으로. `NSPanel`은 5단계 미리보기 패널 때 ([설계](../guides/design/floating-ui.md)) | D-19·D-11 보완. 대가는 Dock 아이콘·메뉴 막대·Cmd+Tab 항목 없음, 알약이 메뉴 막대·Dock·시스템 대화 상자를 가림. 포커스·Dock·트레이 창·복사 붙여넣기는 수동 확인 |
| [D-39](d-39-whisper-no-stt-vocabulary.md) | Whisper와 STT 용어 목록 | 확정 | 모델 계열이 Whisper면 사전 용어 목록을 STT에 넘기지 않음(문맥 프롬프트는 넘김, 정리 프롬프트의 용어는 그대로, 다른 STT는 그대로). 사용자 설정은 바꾸지 않고 모델 능력으로 다룸. 트레이스의 용어 길이·해시는 실제로 실은 것, 평가 캐시 형식 4 ([설계](../guides/design/providers.md)) | D-04 보완, D-20 보완. 근거는 transcribe.cpp가 용어를 ` Glossary: …`로 Whisper 앞 문맥에 넣는 것과 합성 음성 대조 실험. 대가는 Whisper 출력의 영어 철자를 사전 치환에 기댐. 사람 목소리로 다시 확인 |
| [D-40](d-40-defer-windows-support.md) | Windows 지원 시점 | 확정 | MVP 로드맵 1~9단계는 macOS만 대상, Windows 지원은 9단계 뒤 모바일 앱과 함께. 있는 Windows 코드·설계는 지우지 않고 확인·완료 조건에서만 뺌. CI Windows 잡은 링크 없는 fmt·clippy만(코디네이터 판단, `cargo test`의 `vulkan-1.lib` 링크 실패와 시험은 Windows 지원 단계에서) ([설계](../guides/plan/mvp.md)) | D-01 일부 대체, D-21 일부 대체(CI). 대가는 Windows 코드가 시험 없이 컴파일만 확인되고 Windows 전용 확인 항목이 그 단계까지 열려 있음 |
| [D-41](d-41-reuse-unchanged-upgrade-backup.md) | 판 올리기 전 백업을 다시 만들지 않는 조건 | 확정 | 같은 판의 마지막 백업이 지금 원본과 내용이 같으면 새로 만들지 않고 그 백업을 씀. 내용은 `user_version`·스키마·모든 행을 값으로 비교(원본은 WAL까지), 백업을 읽지 못하면 다르다고 봄. 두 DB 공통 ([설계](../guides/design/distribution.md)) | D-25 보완. 크기·수정 시각은 WAL·VACUUM 사본 때문에, `data_version`은 연결마다라, 파일 해시는 사본 바이트가 달라 쓰지 않음. 대가는 백업이 있을 때 판 올리기마다 두 DB를 끝까지 읽음 |
| [D-42](d-42-stt-dropped-field-log-level.md) | STT 요청에서 버린 필드의 로그 수준 | 확정 | `SttChain`이 제공자가 받지 않는 필드(용어 목록·문맥 프롬프트)를 버리는 줄은 `debug`. 모델이 영구히 받지 않는 필드는 모델을 올릴 때 `info` 한 번. 능력을 모르는 제공자(올리기 전)의 버림도 `debug`(트레이스가 실제로 실은 것을 남김). 체인이 걸렀어야 할 필드가 엔진까지 오면 `warn` ([설계](../guides/design/providers.md)) | D-39 보완(「조각마다 경고 한 줄」 대체). 근거는 기본 설정(Whisper + 용어)에서 정상 동작이 조각마다 `warn`으로 쌓임. 코디네이터 추천·사용자 승인 |
