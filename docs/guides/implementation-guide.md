# 구현 안내

- 대상: talkloft를 구현하는 사람(또는 에이전트)
- 기준일: 2026-11-26. 설계는 결정 69개가 모두 확정됐다(D-03은 D-46으로, D-05는 D-44로 대체됨). 1단계는 마감했다([마감 기록](../superpowers/reports/2026-11-01-phase1-close.md)). 2단계로 넘긴 것은 그 기록 「2단계로 넘기는 것」에 있다. 진행 순서는 [D-47](../adr/d-47-feature-first-roadmap.md)(기능 작업 먼저)이고, 기능 작업(순서 1~6)은 모두 병합했다. 순서 3~6은 [D-53](../adr/d-53-two-track-roadmap.md)의 두 트랙으로 나눠 했다: 음성 트랙은 미리보기 편집([D-51](../adr/d-51-preview-editing-scope.md), [D-61](../adr/d-61-preview-reclean-and-respeak.md))과 선택 텍스트(맥락 방식 [판단 기록](../superpowers/reports/2026-11-13-selection-a.md), 명령 방식 [판단 기록](../superpowers/reports/2026-11-17-selection-b.md), [D-62](../adr/d-62-selection-copy-fallback-fixes.md)~[D-66](../adr/d-66-command-mode-without-a-rewrite.md)), 무음 트랙은 이월 정리·원격 연결([D-55](../adr/d-55-remote-stt-and-stt-chain.md))·플레이그라운드([D-56](../adr/d-56-playground-scope.md))·통계([D-57](../adr/d-57-stats-computation.md))다. [D-68](../adr/d-68-desktop-ui-redesign.md) 데스크톱 UI 재설계(설정 창·녹음 알약·미리보기 패널)와 [D-69](../adr/d-69-desktop-playground.md) 플레이그라운드 화면(A·B·C)은 병합했고, 순서 7(정확도 작업)은 보류다. 말소리 앞 가짜 첫 조각은 원인을 찾아([진단 기록](../superpowers/reports/2026-11-17-context-term-dump.md) 「첫 조각 원인 조사」) [D-67](../adr/d-67-drop-weak-chunks.md)로 막았다. 실제 앱 확인에 스피커·마이크가 필요한 작업과 그렇지 않은 작업을 함께 돌릴 때는 D-53 「두 트랙이 부딪히지 않게」를 지킨다. 전체 시험은 `paste::macos` 를 빼지 않고 돈다([D-58](../adr/d-58-paste-macos-tests-run-with-the-rest.md)).

이 문서는 구현을 시작하기 전에 읽을 순서, 어기면 안 되는 규칙, 1단계 작업과 완료 조건, 구현 중 확인할 것을 한곳에 모은 것이다. 세부 내용은 각 설계 문서가 원본이고, 이 문서는 길잡이다. 둘이 다르면 설계 문서를 따르고 이 문서를 고친다.

## 먼저 읽을 문서

| 순서 | 문서 | 왜 |
| --- | --- | --- |
| 1 | [MVP 설계](plan/mvp.md) | 무엇을 왜 만드는지, 성공 기준 세 가지, 로드맵 1~9단계 |
| 2 | [결정 로그](../adr/readme.md) | 확정·미결 결정 한눈에 보기 |
| 3 | [저장소와 크레이트 구조](design/workspace.md) | 크레이트 경계, 의존 방향, 1단계 구현 순서 |
| 4 | [제공자 인터페이스](design/providers.md) | core의 trait, 체인, 폴백, 시간 예산 |
| 5 | [설정 스키마와 저장](design/config.md), [로컬 저장소 스키마](design/storage.md) | 1단계 첫 작업 대상 |
| 6 | [로그와 진단 정보](design/logging.md) | 첫 줄부터 지켜야 할 내용 보호 규칙 |
| 7 | [평가 세트와 채점 도구](design/evaluation.md) | `talkloft eval`과 남은 결정을 정하는 방법 |
| 8 | 작업하는 영역의 설계 문서. 동기화·릴레이 서버면 [통합 서버](design/server.md) 부터 | 아래 "문서 지도" |

## 어기면 안 되는 규칙

설계 전체에 걸친 약속이다. 어겨야 할 이유가 생기면 구현하지 말고 결정부터 바꾼다(아래 "결정을 바꿀 때").

| # | 규칙 | 근거 |
| --- | --- | --- |
| 1 | `talkloft-core`는 OS, UI, 네트워크, STT 엔진을 모른다. 오디오·STT·LLM은 core의 trait으로만 쓴다 | [D-21](../adr/d-21-workspace.md) |
| 2 | 의존은 위에서 아래로만. `talkloft-platform`은 core에 의존하지 않는다 | [D-21](../adr/d-21-workspace.md) |
| 3 | 받아쓴 텍스트·선택 텍스트·프롬프트·LLM 응답은 `Sensitive<String>`으로 다루고, 로그에는 ID와 수치만 남긴다. 창 제목·클립보드·API 키·오디오는 어떤 로그에도 남기지 않는다 | [D-24](../adr/d-24-logging.md) |
| 4 | 오디오는 디스크에 쓰지 않는다. 예외는 `keep_audio`(디버그)와 사용자가 켠 최근 오디오 보관뿐. 통합 처리(D-74)의 조각 PCM 은 세션 동안 메모리에만 두고, 릴레이도 받은 오디오를 디스크에 쓰지 않는다 | [D-10](../adr/d-10-storage-schema.md), [D-17](../adr/d-17-playground.md), [D-74](../adr/d-74-model-relay-and-integrated-pipeline.md) |
| 5 | API 키는 OS 보안 저장소에만 둔다. 설정(설정 DB와 가져오는 YAML)에는 `keychain:`·`env:` 참조만 허용하고 평문 키는 오류로 거부한다. Android(2단계)는 Keystore AES 키로 감싼 앱 전용 파일(`noBackupFilesDir`)이 보안 저장소다. 예외는 서버의 릴레이 설정이다: OS 보안 저장소가 없으므로 `relay.yaml` 은 `env:`·`file:` 참조만 받고, 관리자 콘솔에서 넣은 키는 데이터 폴더의 키 파일(0600)에 둔다 | [D-09](../adr/d-09-config-schema.md), [D-27](../adr/d-27-settings-store.md), [D-72](../adr/d-72-android-ffi-boundary.md), [D-91](../adr/d-91-unified-server-admin-console.md) |
| 6 | 설정의 원본은 앱의 설정 DB다. 사용자가 설정 화면·첫 실행 안내·YAML 가져오기·에이전트 제안 확인·플레이그라운드 저장으로 바꾼 것과, 사용자가 켠 동기화로 받은 다른 기기의 변경만 저장한다. 앱이 사용자 모르게 설정 값을 바꾸지 않는다(스키마 판 올리기는 값의 뜻을 바꾸지 않는다) | [D-27](../adr/d-27-settings-store.md), [D-17](../adr/d-17-playground.md), [D-69](../adr/d-69-desktop-playground.md), [D-71](../adr/d-71-self-hosted-sync.md) |
| 7 | 받아쓴 텍스트는 녹음을 시작한 앱이 아직 앞에 있을 때만 붙여넣는다. 클립보드는 읽기 영수증을 받은 뒤, 아직 우리가 갖고 있을 때만 복원한다 | [D-11](../adr/d-11-text-insertion.md) |
| 8 | 맥락으로 쓴 선택 텍스트는 덮어쓰지 않는다 | [D-20](../adr/d-20-selection-context.md) |
| 9 | 사용자 프롬프트 층은 기본 규칙 뒤에 추가만 된다. 언어 팩의 언어 층은 기본 템플릿의 언어 자리(답변 금지 줄 앞)에만 들어간다. 답변 금지 규칙과 출력 검사는 끌 수 없다 | [D-12](../adr/d-12-cleanup-prompt.md), [D-17](../adr/d-17-playground.md), [D-76](../adr/d-76-language-packs.md) |
| 10 | LLM 체인 끝에는 항상 `raw`가 있다. 어떤 실패에도 무언가는 입력되거나 클립보드에 남는다(취소 제외). 선택 텍스트 명령 방식은 예외다: `raw` 는 지시라 넣지 않고, 다시 쓸 선택이 없으면 녹음을 버린다 | [D-08](../adr/d-08-provider-interface.md), [D-66](../adr/d-66-command-mode-without-a-rewrite.md) |
| 11 | 앱은 사용자가 시킨 일에만 네트워크를 쓴다: 모델 받기, 설정한 LLM 호출(녹음을 시작할 때 그 발화가 부를 자체 서버의 준비 운전 포함), 설정한 원격·클라우드 STT 호출, API 키 확인, 원격 STT 연결 확인(누를 때만), 설정한 릴레이와의 통합 처리와 릴레이 연결 확인(누를 때만, D-74), 사용자가 연결한 동기화 서버와의 동기화(D-71 이 정한 때에만: 변경 5초 뒤, 앱 시작, 설정 창 열 때, 「지금 동기화」, 켜져 있으면 15분마다), 업데이트 확인(사용자가 켠 자동 확인은 하루 한 번, 끄면 「업데이트 확인」을 누를 때만. 새 판이 있으면 그 파일 받기). 카탈로그를 받아 오거나 사용 기록을 보내지 않고, 원격 서버가 살아 있는지 주기적으로 묻지 않는다 | [D-22](../adr/d-22-models.md), [D-24](../adr/d-24-logging.md), [D-25](../adr/d-25-distribution.md), [D-54](../adr/d-54-llm-warm-up-at-recording-start.md), [D-55](../adr/d-55-remote-stt-and-stt-chain.md), [D-71](../adr/d-71-self-hosted-sync.md), [D-73](../adr/d-73-cloud-stt-and-shared-routing.md), [D-74](../adr/d-74-model-relay-and-integrated-pipeline.md) |
| 12 | 모델은 카탈로그의 고정 리비전에서 받고 sha256이 맞아야 쓴다 | [D-22](../adr/d-22-models.md) |
| 13 | `talkloft` CLI의 `--json` 출력과 `talkloft mcp`의 표준 출력은 기계용이다. 로그나 안내 문구를 섞지 않는다 | [D-17](../adr/d-17-playground.md), [D-24](../adr/d-24-logging.md) |
| 14 | DB의 모든 행은 ULID, `created_at`·`updated_at`·`device_id`를 가지고, 삭제는 톰스톤이다. 예외: `prompt_version.id`는 조립된 프롬프트의 해시다(D-17). 설정 DB의 행은 D-09의 자연 키(프로필 `id`, 치환 `match`, 용어, 문서 이름)가 기본 키이고, 이 기기의 변경 기록(`settings_change`)은 오래된 것을 실제로 지운다(D-27) | [D-10](../adr/d-10-storage-schema.md), [D-17](../adr/d-17-playground.md), [D-27](../adr/d-27-settings-store.md) |
| 15 | Handy에서 가져온 코드는 `UPSTREAM.md`(원본 경로·커밋·변경점)와 저작권 고지를 함께 둔다 | [D-04](../adr/d-04-handy-reuse.md), [D-21](../adr/d-21-workspace.md) |
| 16 | 공통 의존성 버전은 워크스페이스 루트에서 고정한다(`transcribe-cpp =0.6.0` 등, [D-84](../adr/d-84-cohere-transcribe2.md) 3, 확정) | [D-21](../adr/d-21-workspace.md) |

## 1단계 작업과 완료 조건

로드맵 1단계(기본 앱)의 범위: 녹음 → STT → 사전 치환 → 입력, 단축키, 녹음 알약, 첫 실행 안내(1~5, 8단계), 모델 받기, 트레이스·수정 로그 기록, `talkloft eval`과 읽기 전용 `traces`. LLM 정리는 3단계지만, `llm` 크레이트는 1단계 끝에 만들어 평가에서 미리 쓸 수 있다.

| # | 작업 | 완료 조건 | 설계 |
| --- | --- | --- | --- |
| 1 | 워크스페이스 뼈대 | 크레이트 10개와 실행 파일 2개가 빈 채로 빌드됨. `rust-toolchain.toml`, `THIRD_PARTY_NOTICES.md`. CI(macOS: fmt·clippy·test, Windows: 링크하지 않는 fmt·clippy([D-40](../adr/d-40-defer-windows-support.md)), Linux: OS 비의존 크레이트)가 통과. macOS 개발 빌드를 고정 자체 서명 인증서로 서명하는 스크립트(`TALKLOFT_SIGNING_IDENTITY`) | [workspace](design/workspace.md), [distribution](design/distribution.md#지금-권한이-풀리지-않게-하기) |
| 2 | `config` | 세 설정 파일 타입, 검증(오류에 파일·줄·키 경로), `version`, 평문 키 거부, 단축키 충돌 검사, 기본 파일 생성, JSON Schema 출력. 설계 문서의 예시 YAML이 그대로 읽힘 | [config](design/config.md) |
| 3 | `store` | 마이그레이션으로 `device`·`utterance`·`correction`·`prompt_version`·`prompt_proposal` 생성. 후속 단계 열도 NULL 허용으로 미리 둠. WAL, ULID, 톰스톤. 왕복 시험 | [storage](design/storage.md), [playground](design/playground.md#저장소-변경-d-10-확장) |
| 4 | `core` 골격 | trait(`SttProvider`, `LlmProvider`, `AudioSource`), `SttChain`·`LlmChain`(제공자별 타임아웃 + 발화 예산 + `raw`), 사전 치환(조사 허용, 긴 것 먼저, 정규식), `Sensitive<String>`, 녹음 세션과 조각 전사, 트레이스 기록, 말투 등급 분류. 가짜 제공자로 폴백·타임아웃·취소 시험 | [providers](design/providers.md), [config](design/config.md#dictionaryyaml) |
| 5 | `eval` + `talkloft eval` | 매니페스트 읽기, 정규화 CER, 단계별 용어 정확도, 과잉 복원율, 말투 유지율, `summary.md`·`items.jsonl`, `compare`. 텍스트만으로 지표를 계산하는 시험 | [evaluation](design/evaluation.md) |
| 6 | `audio`, `engine` | Handy `audio_toolkit`·`engine_supervisor` 옮기기(`UPSTREAM.md` 포함), `TranscribeCppStt`, 카탈로그 3개 모델, 받기·이어받기·sha256 검증, 준비 운전, GPU 실패 시 CPU 재시도. `talkloft models download whisper-small`과 `talkloft eval --realtime`이 공개 예제 음성으로 동작 | [models](design/models.md), [D-04](../adr/d-04-handy-reuse.md) |
| 7 | `llm` | `OpenAiCompatibleLlm`, `AnthropicLlm`, 오류 분류, 키는 `secrecy`. 정리 프롬프트 조립·출력 검사는 core. `talkloft eval`에서 LLM 단계까지 측정 | [providers](design/providers.md), [cleanup-prompt](design/cleanup-prompt.md) |
| 8 | `platform` + 데스크톱 앱 | 단축키 4방식(handy-keys), 포커스 앱 기록, 붙여넣기와 영수증 복원·클립보드 기록 제외 표시, 녹음 알약(프로필 이름·음량·시간), 첫 실행 안내 1~5·8단계, 트레이 준비 상태, 기록 화면 편집과 `fix_last`. 아래 "수동 확인 목록" 통과 | [hotkeys-profiles](design/hotkeys-profiles.md), [text-insertion](design/text-insertion.md), [floating-ui](design/floating-ui.md), [onboarding](design/onboarding.md) |
| 9 | `talkloft traces` | `list`, `show`, `diff` 읽기 전용, `--json` | [playground](design/playground.md#cli) |
| 10 | 로그 | 실행 파일별 로그, 교체·보존, 카나리아 누출 시험이 CI에서 통과, 진단 정보 내보내기 | [logging](design/logging.md) |
| 11 | 설정 DB와 가져오기·내보내기 | store에 `settings.db` 스키마·마이그레이션(마이그레이션 전 백업). config가 몫별 값(JSON)을 YAML과 같은 타입·같은 검증으로 읽음. runtime의 쓰기 경로(트랜잭션 안에서 다시 읽고 얹기 → 검증 → 커밋 → 실행 중 설정 교체), `data_version` 2초 감시(설정 파일 감시를 걷음), 시작 때 읽지 못함의 세 선택지(초기화는 백업 파일을 남김). YAML 가져오기(바꾸기·합치기, 미리보기, 오류 위치, `model_path`의 `~` 펼침과 상대 경로 거부)·내보내기(저장된 값만, 내보낸 것을 다시 가져오면 같은 설정이 되는 왕복 시험), 변경 기록과 되돌리기. CLI가 설정을 읽는 자리를 설정 DB로 옮기고 `talkloft settings export·import·history·undo`. 설계 문서의 예시 YAML이 가져오기로 그대로 들어감. 새 설정 DB에 기본 YAML을 넣을 때 내장 기본값과 같은 값은 저장하지 않음. 기본 YAML의 머리 주석, `manual-check.md`·`eval/README.md`의 설정 파일 고치기 절차를 이 방식으로 고침 | [config](design/config.md), [storage](design/storage.md#설정-db-settingsdb-d-27) |
| 12 | 설정 화면 | 기본 항목(단축키, 입력 장치, STT 모델, 언어), 사전(용어·치환 규칙 더하기·지우기), 로그·진단(내용 디버그, 진단 정보 내보내기), 가져오기·내보내기와 되돌리기, API 키 입력. 칸마다 쓰기 경로로 저장하고 검증 오류를 칸 옆에 보임. 상태 → 문구 로직의 UI 시험 | [config](design/config.md#1단계-설정-화면) |
| 13 | 첫 실행 안내의 값 저장 | 3단계 입력 장치, 4단계 저사양 기기의 whisper-small, 5단계 단축키 바꾸기를 쓰기 경로로 저장. 「설정 도우미 다시 실행」은 바꾼 항목만 저장. 안내 모드는 설정 DB를 새로 만들었는지로 정함 | [onboarding](design/onboarding.md) |
| 14 | 내용 디버그 버튼 | 설정 창 「문제 해결」에서 1시간·24시간 켜기, 끄기가 `logging.content_debug_until`을 쓰기 경로로 저장. 트레이 표시가 1초 안에 따라감 | [logging](design/logging.md#내용-디버그-모드) |

작업별 진행 상황과 남은 것은 판단 기록(가장 최근 것부터)을 본다: [1단계 마감](../superpowers/reports/2026-11-01-phase1-close.md), [이월 정리](../superpowers/reports/2026-10-25-carryover-wrapup.md), [설정 DB 후속 묶음](../superpowers/reports/2026-10-17-settings-db-followups.md), [설정 DB 묶음](../superpowers/reports/2026-10-17-settings-db.md), [사용자 결정 반영 묶음](../superpowers/reports/2026-10-17-user-decisions-impl.md), [사용자 결정 반영](../superpowers/reports/2026-10-16-user-decisions.md), [1단계 후속 작업](../superpowers/reports/2026-10-15-phase1-followups.md), [데스크톱 앱 셸과 eval 파이프라인](../superpowers/reports/2026-10-14-phase1-app-and-eval.md), [구현 1단계 판단 기록](../superpowers/reports/2026-10-14-phase1-implementation.md). 이 표에는 상태 칸을 두지 않는다.

## 1단계에서 정할 결정

평가 세트 녹음이 끝나면(사용자 작업, [eval/README.md](../../eval/README.md)) 아래 순서로 정하고, 결과 요약을 `eval/reports/`에 커밋한 뒤 결정 문서를 쓴다.

| 순서 | 결정 | 방법 |
| --- | --- | --- |
| 1 | D-05 STT 모델 | 확정: [D-05](../adr/d-05-stt-model.md)(기본 whisper-large-v3-turbo), 3번 뒤 [D-44](../adr/d-44-stt-default-qwen3-asr.md)로 대체(기본 Qwen3-ASR-1.7B). `dev` 세트로 STT CER, STT 단계 용어 정확도, 꼬리 지연을 비교했다. 기준 마이크는 맥북 내장(D-15) |
| 2 | D-13 조각 나누기 기준 | 확정: [D-13](../adr/d-13-chunking.md)(쉼 400 ms, 최대 조각 12초). 정한 STT 모델로 쉼 300·400·500 ms, 최대 조각 10·12·15초를 실시간 모드로 비교했다 |
| 3 | D-06 로컬 LLM, D-07 API LLM | 확정: [D-06](../adr/d-06-local-llm.md)(Gemma 4 E4B), [D-07](../adr/d-07-api-llm.md)(Claude Haiku 5.5, Anthropic만 잼). LLM 단계까지 돌려 최종 CER, 용어 정확도, 말투 유지율, 지연을 비교했다. STT 두 가지로 돌려 D-05 「다시 여는 조건」이 걸렸다([D-44](../adr/d-44-stt-default-qwen3-asr.md)) |
| 4 | D-12 기준값 | 확정: [D-45](../adr/d-45-output-guard-thresholds.md)(길이 비율 상한 2.0, 용어 보존은 사전 용어만). D-06·D-07 실행에서 걸린 응답 16건의 원문을 검사를 연 실행으로 확인해 오탐률을 봤다(누락률은 재지 못함) |
| 5 | 확인 | 마침: 고른 조합(STT Qwen3-ASR-1.7B, 체인 Claude Haiku 5.5 → Gemma 4 E4B, D-45 기준값)을 `holdout` 10발화 실시간으로 확인했다. 꼬리 지연 p90(정상 경로) 1,557 ms로 목표 안, 체인 폴백·출력 검사가 동작(Haiku 덧붙임을 걸러 Gemma가 받음). 최종 CER 41.1%·용어 정확도 27.3%로 dev(31.3%·56.8%)보다 낮은데 STT CER이 32.9% 대 23.3%라 STT 몫이다. 요약은 `eval/reports/final-*.md` |
| 6 | D-03 재검토 | 확정: [D-46](../adr/d-46-hardware-spec.md)(macOS 최소 16GB는 로컬 STT + API LLM, 권장 24GB는 로컬 LLM까지). STT 워커 정점 3.51 GB, Gemma 4 E4B 6.86 GB를 쟀다 |

## 구현 중 확인할 것

「(Windows 지원 단계)」가 붙은 줄은 1~9단계에서 보지 않고 Windows 지원 단계에서 본다([D-40](../adr/d-40-defer-windows-support.md)).

| 항목 | 확인 방법 | 출처 |
| --- | --- | --- |
| 붙여넣기 영수증이 실제 앱에서 오는지 | 아래 수동 확인 목록. 안 되는 앱은 `restore: fixed_delay`로 | [D-11](../adr/d-11-text-insertion.md) |
| 앱과 CLI가 같은 키체인 항목을 묻지 않고 읽는지 | 서명·키체인 접근 그룹 시험, 안 되면 첫 사용 때 한 번 허락 | [D-21](../adr/d-21-workspace.md) |
| 말투 등급 분류 정확도 | 평가 세트 `expected` 문장으로 분류기 점검 | [D-17](../adr/d-17-playground.md) |
| (Windows 지원 단계) Windows GPU: Vulkan 기본, CUDA 비교 | 같은 평가 세트로 꼬리 지연 비교 | [D-04](../adr/d-04-handy-reuse.md) |
| 카카오톡·Discord 번들 ID | `osascript -e 'id of app "KakaoTalk"'` 등 | [config](design/config.md#profilesyaml) |
| `vad-rs` Handy 포크 커밋 고정 | 가져올 때 커밋 해시를 `Cargo.toml`과 `UPSTREAM.md`에 기록 | [D-04](../adr/d-04-handy-reuse.md) |
| Handy 최신 녹음 구조(`handy-recorder` + transcribe.cpp 0.4의 Silero VAD)로 옮길지 | 녹음·VAD 는 Handy `48a3d8e` 의 구조(`vad-rs` Silero)에 고정한다. transcribe-cpp 는 0.6.0 이지만([D-84](../adr/d-84-cohere-transcribe2.md) 3, 확정) 그 판의 Silero VAD 는 쓰지 않아 D-13 결과는 그대로다. 옮기려면 VAD 가 바뀌므로 D-13 비교를 다시 잰다 | [D-04](../adr/d-04-handy-reuse.md), [workspace](design/workspace.md#가져온-코드-관리-d-04) |
| 자체 서명 인증서로 다시 빌드해도 접근성 권한이 유지되는지 | 서명 후 두 번 빌드해 권한 화면 확인. 안 되면 무료 Apple Development 인증서 | [D-25](../adr/d-25-distribution.md) |
| 접근성 권한을 켠 뒤 단축키가 재시작 없이 등록되는지 | 첫 실행 안내에서 확인, 안 되면 재시작 버튼 | [onboarding](design/onboarding.md#권한-macos) |
| 로컬 소형 LLM에서 템플릿 길이 영향 | 평가 세트로 축약 템플릿과 비교 | [cleanup-prompt](design/cleanup-prompt.md#평가로-조정할-것) |
| (Windows 지원 단계) Windows 한국어 키보드에서 `right_alt`가 눌리는지(Windows 기본 녹음 키를 수정 키 단독으로 되돌릴 수 있는지) | 한국어 배열에서 오른쪽 Alt는 한/영(VK_HANGUL), 오른쪽 Ctrl은 한자(VK_HANJA)를 보낼 수 있고 handy-keys의 Windows 키 표에는 둘 다 없다. 그래서 Windows 임시 기본은 `ctrl+alt+space`다. 맞으면 handy-keys 상류에 두 키 지원을 제안한다(D-31). `cargo test -p talkloft-platform -- --ignored --nocapture registers_real_hotkeys`로 두 키를 모두 본다 | [hotkeys-profiles](design/hotkeys-profiles.md) |
| 모델이 있어야 도는 엔진 시험(체인 타임아웃·취소 때 워커 정지, 모델 출처, 덤프 금지) | CI에서는 ignored로 빠진다. `TALKLOFT_TEST_MODEL=<whisper-small-Q8_0.gguf> TALKLOFT_TEST_WAV=<16 kHz WAV> cargo test -p talkloft-engine --test supervisor -- --nocapture`. lib 안의 ignored 엔진 시험(재로드 뒤 준비 운전 등)은 워커 실행 파일도 요구한다: `cargo build -p talkloft && TALKLOFT_TRANSCRIBE_WORKER_EXE=$PWD/target/debug/talkloft TALKLOFT_TEST_MODEL=<gguf> TALKLOFT_TEST_WAV=<16 kHz WAV> cargo test -p talkloft-engine --lib -- --ignored --nocapture --test-threads=1`(디버그 CLI가 워커다). 이 값이 없으면 `set TALKLOFT_TRANSCRIBE_WORKER_EXE` 패닉이 난다. `TALKLOFT_TRANSCRIBE_WORKER_EXE` 는 절대 경로로 준다(시험은 크레이트 폴더에서 돈다). 핸들이 제 모델로 전사하는지 보는 시험(`own_model`)은 다른 모델 하나를 `TALKLOFT_TEST_MODEL_OTHER`로 더 준다. lib 의 스트림 시험 넷(`*stream*`·`*finalize*`·`*feed*`)은 스트리밍 모델이 있어야 하고 Whisper로는 `not implemented` 로 실패한다. `TALKLOFT_TEST_WAV`는 말소리가 있어야 한다(무음·톤이면 빈 전사로 실패한다. 사람 목소리가 없으면 `say -o <파일>.wav --data-format=LEI16@16000 "<문장>"`) | [models](design/models.md) |
| 로그 줄을 보는 시험이 병렬 실행에서 줄을 놓치지 않는지 | 로그 줄이 남는지(또는 수준이 무엇인지) 보는 시험은 `set_default`·`with_default` 범위 구독자로 다른 시험과 같은 프로세스에서 병렬로 돌리지 않는다. tracing 이 구독자 없이 먼저 지난 호출 지점을 꺼 두어 줄이 가끔 빠진다. 자식 프로세스로 다시 띄우거나(`crates/host/src/settings/tests.rs` 의 `a_db_that_stays_broken_warns_once_per_commit`) 따로 된 시험 바이너리로 둔다. 「로그에 없어야 한다」만 보는 시험(카나리아)도 같다 — 줄이 빠지면 실패하지 않고 약해진다 | [logging](design/logging.md) |
| OS 가드 블록 안에서만 쓰이는 변수·가져오기가 다른 OS에서 경고가 되지 않는지 | `#[cfg(unix)]`·`#[cfg(target_os = "macos")]` 블록 안에서만 바뀌는 변수(`let mut`)나 쓰이는 가져오기는 다른 OS에서 `unused` 경고가 되고, Windows CI(`rust (windows-latest, check only)`)는 `-D warnings`라 실패한다. 맥에서는 이 경로가 컴파일되지 않아 로컬 clippy·리뷰가 잡지 못한다. 그 자리에 `#[cfg_attr(not(unix), allow(unused_mut))]`처럼 다른 OS에서만 허용을 단다(`apps/desktop/src-tauri/src/lib.rs` `run`, `apps/cli/src/eval/pipeline.rs` `file_fingerprint`). 맥에서 `--target x86_64-pc-windows-msvc`·`x86_64-unknown-linux-gnu`로 clippy를 돌리면 C 의존(`aws-lc-sys`·`libsqlite3-sys`·`transcribe-cpp-sys`)의 빌드 스크립트가 교차 C 툴체인을 찾지 못해 멈춘다. 로컬에서는 diff에 새 `#[cfg(...)]` 블록이 있는지 보고, 있으면 그 블록 밖에서 쓰이지 않게 된 변수·가져오기를 손으로 확인한 뒤 Windows·Linux 판정은 CI(`rust (windows-latest, check only)`·Linux 잡)에 맡긴다 | [D-40](../adr/d-40-defer-windows-support.md) |
| 실모델로 runtime 조립 끝까지 | `TALKLOFT_E2E_DATA_DIR=<데이터 폴더> cargo test -p talkloft-runtime --test real_model -- --nocapture`(데이터 폴더는 읽기만 한다) | [workspace](design/workspace.md) |
| 실모델로 `talkloft eval` fast·realtime | `TALKLOFT_REAL_MODEL_DIR=<whisper-small 을 받은 데이터 폴더의 models> TALKLOFT_REAL_AUDIO=<16 kHz 모노 WAV> cargo test -p talkloft --test eval_pipeline -- --ignored --nocapture`(임시 데이터 폴더에 모델을 링크해 돈다). 평가 세트로 돌리는 방법은 [eval/README.md](../../eval/README.md) 「실행」 | [evaluation](design/evaluation.md) |
| 쓰기 경로를 정하는 코드를 되돌려 구분력을 볼 때 | 경로를 샌드박스 밖으로 보내는 변형(`..`, 절대 경로)은 실행 파일이 실제로 그 자리에 쓴다. 가짜 `HOME`·`--data-dir`는 환경과 인자만 막고 경로 계산의 실수는 막지 못한다. 실증 뒤 그 자리(가짜 `HOME`의 부모 = 시스템 임시 폴더 등)에 생긴 파일을 확인해 지우고 보고에 적는다 | [workspace](design/workspace.md) |

### 수동 확인 목록 (작업 8)

1~9단계는 macOS에서 확인한다. Windows는 Windows 지원 단계([D-40](../adr/d-40-defer-windows-support.md))에서 같은 목록을 반복하고, 「(Windows 지원 단계)」가 붙은 줄도 그때 본다. 앱을 빌드·서명해 띄우는 방법(Silero VAD 모델이 없을 때 포함)과 항목별로 해 보는 방법은 [수동 확인 절차](manual-check.md)에 있다.

| 대상 앱 | 확인 |
| --- | --- |
| 터미널(Terminal, iTerm2) + Claude Code | 붙여넣기, 영수증 복원, `window_title` 프로필 매칭, Enter 안 누름 |
| VS Code·Cursor | 붙여넣기, 영수증 복원 |
| Slack, 카카오톡, Discord | 붙여넣기, 메신저 프로필 매칭 |
| Chrome·Safari 입력 칸 | 여러 번 읽는 앱의 조용한 시간 처리 |
| 메일 | 문서 프로필 매칭 |
| 공통 | 녹음 중 다른 앱으로 이동 시 클립보드에만 남김, 클립보드 관리자(Maccy 등)에 받아쓴 텍스트가 안 남음, 취소, 녹음 알약이 포커스를 빼앗지 않음 |
| 공통(알약) | 다른 앱을 전체 화면으로 띄운 Space에서도 녹음 알약이 보이는지 |
| 공통(녹음) | 처음 실제 마이크로 녹음할 때 권한 창, 말하다 키를 떼면 마지막 단어까지 들어가는지, 녹음 중 마이크를 뽑았을 때 |
| (Windows 지원 단계) 터미널(Windows, 관리자 권한) | 붙여넣기가 막혀 클립보드에 남고 알림, 포커스를 바꾼 뒤 Ctrl+V로 텍스트가 나옴 |
| (Windows 지원 단계) Windows 공통 | 영수증을 받은 뒤 이전 클립보드가 실제로 돌아오는지(`receipt: Received`이면서 `clipboard: Restored`) |
| 터미널(macOS, 한국어 입력 소스) | `paste_keys: ctrl+shift+v` 프로필로 붙여넣기 |

붙여넣기·단축키는 앱 없이도 `talkloft-platform`으로 먼저 볼 수 있다. 사람의 화면·클립보드·키보드를 건드리므로 사람이 돌린다.

```bash
cargo test -p talkloft-platform -- --ignored --nocapture registers_real_hotkeys   # 10초 동안 녹음 키 눌러 보기
cargo run -p talkloft-platform --example paste_probe -- [텍스트]                   # 3초 안에 대상 입력 칸 클릭
cargo run -p talkloft-platform --example paste_probe -- --enter                   # 붙여넣은 뒤 Enter
cargo run -p talkloft-platform --example paste_probe -- --fixed-delay             # 고정 지연 복원
cargo run -p talkloft-platform --example paste_probe -- --switch                  # 시작 뒤 다른 앱으로 이동
```

## 결정을 바꿀 때

1. 확정된 결정은 고쳐 쓰지 않는다. 새 ID(다음 빈 번호. 고르는 방법은 D-53 「두 트랙이 부딪히지 않게」)로 결정 문서를 추가하고, 기존 문서 상태 줄에 "D-xx에서 보완" 또는 "D-xx로 대체됨"을 적는다.
2. 해당 설계 문서를 새 결정에 맞게 고치고, 결정 로그 표와 이 문서의 규칙 표를 함께 고친다.
3. 결정 문서 형식: 상태(날짜), 설계 링크, 결정, 근거, 검토한 대안(있으면), 대가(있으면), 확인할 것.
4. 설계 문서와 결정 문서는 한국어 "~한다"체, 다이어그램은 Mermaid로 쓴다.

## 문서 지도

| 작업 영역 | 문서 |
| --- | --- |
| 설정 | [config](design/config.md) |
| DB | [storage](design/storage.md) |
| STT·LLM 호출과 폴백 | [providers](design/providers.md) |
| 모델 목록·받기 | [models](design/models.md) |
| 정리 프롬프트·출력 검사 | [cleanup-prompt](design/cleanup-prompt.md) |
| 받아쓰기 언어 팩 | [language-packs](design/language-packs.md) |
| 단축키·프로필 | [hotkeys-profiles](design/hotkeys-profiles.md) |
| 붙여넣기·포커스 앱 | [text-insertion](design/text-insertion.md) |
| 녹음 알약·미리보기 (5단계) | [floating-ui](design/floating-ui.md) |
| 선택 텍스트 (6단계) | [selection-context](design/selection-context.md) |
| 플레이그라운드·CLI·MCP (8단계) | [playground](design/playground.md) |
| 통계 (9단계) | [stats-dashboard](design/stats-dashboard.md) |
| 첫 실행 | [onboarding](design/onboarding.md) |
| 로그 | [logging](design/logging.md) |
| 평가 | [evaluation](design/evaluation.md), [eval/](../../eval/README.md) |
| 크레이트 구조 | [workspace](design/workspace.md) |
| 동기화·릴레이 서버(2단계) | [server](design/server.md), [sync](design/sync.md), [relay](design/relay.md) |
| 서명·설치 파일·업데이트 | [distribution](design/distribution.md) |
| 2단계(모바일·동기화) | [phase2](plan/phase2.md) |

공개 배포 전 할 일(Apple Developer 가입, 서명 키, 업데이트 확인 단계 등)은 [배포 설계](design/distribution.md#공개-배포-전-할-일)의 목록을 따른다.
