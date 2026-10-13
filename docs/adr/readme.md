# 결정 로그

결정 항목 26개 중 22개가 확정됐다(D-03은 임시 확정). D-17~D-20은 후속 기능이다. 남은 것 중 D-05~D-07, D-13은 평가 세트(D-14)로 구현 1단계에서 정한다. 결정은 이 표에 한 줄로 남기고, 근거는 ID별 문서에 적는다.

상태: 미결 → 검토 중 → 확정. 확정된 결정을 바꿀 때는 새 ID로 결정을 추가하고 기존 문서에 "대체됨"을 적는다.

| ID | 결정 항목 | 상태 | 결론 | 선택지·판단 기준 |
| --- | --- | --- | --- | --- |
| [D-01](d-01-mvp-platform.md) | MVP 대상 플랫폼 | 확정 | macOS(Apple Silicon)와 Windows(NVIDIA GPU)를 처음부터 함께 지원 | 텍스트 입력, 권한, GPU 가속을 두 OS에서 모두 검증해야 함 |
| [D-02](d-02-doc-structure.md) | 설계 문서 관리 | 확정 | 설계 문서는 이 저장소 `docs/`에서 관리, Claude Docs 기획서는 원본으로 동결. 경로는 D-26 | |
| [D-03](d-03-hardware.md) | 기준 하드웨어 사양 | 임시 확정 | macOS Apple Silicon 메모리 16GB 이상, Windows NVIDIA VRAM 8GB 이상 + RAM 16GB 이상. D-05·D-06 뒤 재검토 | |
| [D-04](d-04-handy-reuse.md) | Handy 부품 사용 방식 | 확정 | `transcribe-cpp`는 crates.io 버전 고정, 녹음·VAD·엔진 격리 모듈은 Handy에서 core로 복사 | |
| D-05 | STT 모델 | 미결 | | whisper-large-v3-turbo와 Qwen3-ASR-1.7B를 평가 세트로 비교 (둘 다 transcribe-cpp 지원) |
| D-06 | 로컬 LLM 모델 | 미결 | | 한국어에 강한 3~8B 인스트럭트 모델(Qwen, Gemma, EXAONE 계열) |
| D-07 | API LLM 기본 제공자 | 미결 | | Anthropic, OpenAI, Gemini의 빠른 소형 등급을 평가 세트로 품질·지연 비교 |
| [D-08](d-08-provider-interface.md) | STT·LLM 제공자 인터페이스 | 확정 | STT·LLM 각각 요청 한 건 단위 async trait, 조각·문맥·폴백은 core 오케스트레이터가 담당. 타임아웃 2초, 발화 예산 3.5초 ([설계](../guides/design/providers.md)) | |
| [D-09](d-09-config-schema.md) | 설정 파일 스키마 | 확정 | `config.yaml`(기기별), `profiles.yaml`, `dictionary.yaml`(동기화 대상) 세 파일, 사람이 고치는 YAML이 원본 ([설계](../guides/design/config.md)) | |
| [D-10](d-10-storage-schema.md) | 로컬 저장소 스키마 | 확정 | SQLite `utterance`·`correction`·`device`, ULID와 톰스톤으로 동기화 대비. `fix_last` 단축키로 수정 수집 ([설계](../guides/design/storage.md)) | |
| [D-11](d-11-text-insertion.md) | OS별 텍스트 입력과 포커스 앱 감지 | 확정 | 녹음 시작 때 포커스 앱 기록, 같은 앱일 때만 클립보드 붙여넣기, 읽기 영수증 뒤 클립보드 복원 ([설계](../guides/design/text-insertion.md)) | |
| [D-12](d-12-cleanup-prompt.md) | LLM 정리 프롬프트와 답변 방지 규칙 | 확정 | `<TRANSCRIPT>` 태그 + 한국어 규칙 + 스타일 3종, 출력 검사(길이 비율, 영어 용어 보존) 실패 시 다음 제공자 ([설계](../guides/design/cleanup-prompt.md)) | 문구와 기준값은 D-14로 조정 |
| D-13 | 스트리밍 파라미터 | 미결 | | 쉼 기준 300~500ms, 강제 분할 10~15초, 일괄 처리 전환 조건 |
| [D-14](d-14-evaluation.md) | 평가 세트 구성 | 확정 | 내 발화 50개(dev 40, holdout 10), 정답 두 가지(verbatim, expected), core를 쓰는 `talkloft eval`로 채점 ([설계](../guides/design/evaluation.md)) | |
| [D-15](d-15-microphone.md) | 사용할 마이크 | 확정 | 기준은 맥북 프로 내장 마이크(주 사용). USB 마이크(썬더볼트 독)는 지원하되 평가는 동시 녹음으로 참고 지표만 ([설계](../guides/design/evaluation.md#마이크-비교)) | |
| [D-16](d-16-hotkeys-profiles.md) | 녹음 단축키와 프로필 | 확정 | VoiceInk 방식: 단축키 동작 4가지(기본 hybrid), 프로필마다 전용 단축키·대상 앱·STT·LLM 설정 ([설계](../guides/design/hotkeys-profiles.md)) | |
| [D-17](d-17-playground.md) | 플레이그라운드 (후속 기능) | 확정 | 발화별 트레이스 기록, `talkloft` CLI·MCP 서버·에이전트 스킬로 확인·다시 돌리기·프롬프트 사용자 층 수정(제안→확인→적용, 버전·롤백) ([설계](../guides/design/playground.md)) | |
| [D-18](d-18-stats-dashboard.md) | 사용 통계 대시보드 (후속) | 확정 | 사용량·절약 시간·품질·속도·비용을 로컬 기록에서 계산, 앱 통계 탭·`talkloft stats`·MCP로 제공 ([설계](../guides/design/stats-dashboard.md)) | |
| [D-19](d-19-floating-ui.md) | 플로팅 UI와 미리보기 편집 (후속) | 확정 | 녹음 알약에 프로필 표시, 프로필별 `auto`/`preview`/`preview_on_change`, 문장 조각 단위 고치기·원문 되돌리기·다시 말하기 ([설계](../guides/design/floating-ui.md)) | |
| [D-20](d-20-selection-context.md) | 선택 텍스트 맥락과 명령 편집 (후속) | 확정 | 녹음 시작 때 선택 텍스트를 읽어 맥락으로 사용, `edit_selection` 단축키는 선택 텍스트를 말로 고치는 명령 방식 ([설계](../guides/design/selection-context.md)) | |
| [D-21](d-21-workspace.md) | 저장소와 크레이트 구조 | 확정 | 라이브러리 10개 + 실행 파일 2개(`talkloft-app`, `talkloft` CLI). core는 OS·UI를 모르고 trait으로 구현을 주입받음. Handy 코드는 출처 기록과 함께 audio·engine·platform에 복사 ([설계](../guides/design/workspace.md)). 라이선스 MIT | |
| [D-22](d-22-models.md) | 모델 관리 | 확정 | 카탈로그를 실행 파일에 내장, Hugging Face 고정 리비전에서 받아 sha256 검증, 앱·CLI가 같은 모델 폴더 사용, 시작 때 준비 운전 ([설계](../guides/design/models.md)) | |
| [D-23](d-23-onboarding.md) | 첫 실행 안내 | 확정 | 데이터 흐름 안내 → 권한(마이크·접근성) → 마이크 → 모델 받기 → 단축키 연습 → LLM → 프로필 → 다른 앱에서 해 보기, 건너뛴 항목은 트레이 "준비 상태"로 ([설계](../guides/design/onboarding.md)) | |
| [D-24](d-24-logging.md) | 로그와 진단 정보 | 확정 | 로그에는 ID·시간·오류 같은 메타데이터만, 내용은 기록 DB에만. 시간 제한 내용 디버그 모드, 누출 시험, 수동 진단 정보 내보내기 ([설계](../guides/design/logging.md)) | |
| [D-25](d-25-distribution.md) | 배포: 서명, 설치 파일, 업데이트 | 확정 | 지금은 고정 자체 서명 인증서로 개발 빌드 서명(권한 유지). 공개 배포 때 Developer ID 서명·공증, Windows 서명, `.dmg`·NSIS, Tauri 업데이터(자동 확인은 사용자에게 물음) ([설계](../guides/design/distribution.md)) | 공개 배포 시점 미정 |
| [D-26](d-26-docs-layout.md) | 문서 배치 | 확정 | `docs/` 직속 문서 없이 수명별 갈래(`guides/`, `adr/`)에 두고 파일 이름은 소문자 kebab-case. 팀 공용 지침 `base` 스택을 따름. D-02의 경로 표를 대체 | |
