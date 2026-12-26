# 설정 스키마와 저장 (D-09, D-27)

- 상태: 확정 (2026-10-09). 저장 방식은 D-27 (2026-10-15)
- 관련 결정: [D-09](../../adr/d-09-config-schema.md), [D-27 설정 저장](../../adr/d-27-settings-store.md), [D-28](../../adr/d-28-profiles-dictionary-stt-timeout.md), [D-36](../../adr/d-36-settings-recovery-export-typing-keys.md), [D-48](../../adr/d-48-llm-settings-screen.md), [D-49](../../adr/d-49-profile-editor.md), [D-55](../../adr/d-55-remote-stt-and-stt-chain.md), [D-68 데스크톱 UI 재설계](../../adr/d-68-desktop-ui-redesign.md), [D-73](../../adr/d-73-cloud-stt-and-shared-routing.md), [D-08](providers.md), [D-16 단축키와 프로필](hotkeys-profiles.md)

설정의 원본은 앱의 설정 DB(`settings.db`)다. 사람은 설정 화면으로 고치고, 화면이 아직 없는 설정은 YAML로 내보내 고친 뒤 가져온다. 아래 YAML 세 파일과 프롬프트 사용자 층(`prompts/`, [D-17](playground.md#프롬프트-구조-사용자별-층))은 그 가져오기·내보내기 형식이다. 화면에서 바꾼 값도 가져오기와 같은 검증을 거친다. DB의 테이블은 [저장소](storage.md) 「설정 DB」에 있다.

설정은 몫으로 나눈다. 기기마다 다른 것(기기 설정)과 2단계에서 기기 간에 동기화할 것(프로필, 사전)을 처음부터 나누기 위해서다. 가져오기·내보내기는 몫 하나가 파일 하나다. 다른 설계 문서에서 `config.yaml`·`profiles.yaml`·`dictionary.yaml`이라고 부르는 것은 그 몫(설정 DB의 값)을 가리킨다.

| 몫 | 가져오기·내보내기 파일 | 내용 | 2단계 동기화 |
| --- | --- | --- | --- |
| 기기 설정 | `config.yaml` | 전역 단축키, 오디오, VAD, STT·LLM 제공자 정의와 기본값, 기록 설정 | 하지 않음. 제공자 정의와 릴레이 연결(`pipeline.*`, D-74)도 기기에 남고, 받은 프로필이 이 기기에 없는 제공자를 가리키면 그 몫을 보류한다([D-71](../../adr/d-71-self-hosted-sync.md)) |
| 프로필 | `profiles.yaml` | 프로필별 단축키, 대상 앱, STT·LLM 설정, 출력 방식 | 항목 단위 (전용 단축키는 기기별로 덮어쓰기 가능. 프로필 `pipeline.mode` 도 함께 가고, 릴레이 없는 기기는 단계별로 처리, D-74) |
| 사전 | `dictionary.yaml` | STT 용어 목록, 치환 규칙, 받아쓰기 언어 선택(`language`, [D-76](../../adr/d-76-language-packs.md)) | 항목 단위(`language` 는 문서 행 하나, 마지막 수정 우선) |
| 프롬프트 사용자 층 | `prompts/rules.md`, `prompts/styles.yaml`, `prompts/examples.yaml` | LLM 정리 프롬프트의 사용자 층: 공통 지침, 스타일 추가·정의, 예시 | 파일 단위 |

위치:

| OS | 데이터 폴더 (설정 DB, 기록 DB, 모델, 로그) |
| --- | --- |
| macOS | `~/Library/Application Support/talkloft/data/` |
| Windows | `%LOCALAPPDATA%\talkloft\` |

- 데이터 폴더에는 설정 DB `settings.db`, 기록 DB `talkloft.db`, 모델 `models/`, 로그 `logs/`, 이 기기 ID 파일 `device_id`([storage](storage.md#device))를 둔다. 녹음 중 낮춘 볼륨의 표시 `lowered-volume.json`([단축키와 프로필](hotkeys-profiles.md) 「녹음 중 미디어」)도 여기 두며, 낮춘 동안에만 있다.
- 데이터 폴더의 위치는 `talkloft-runtime`(`paths`)이 정하고 앱과 CLI가 같은 함수를 쓴다. 위 표에 없는 OS는 위치를 지어내지 않고 오류로 알린다. 그런 환경에서 CLI는 경로를 인자(`--data-dir`, `--db` 등)로 받는다.
- 설정 폴더는 두지 않는다. 앱은 macOS `~/Library/Application Support/talkloft/`, Windows `%APPDATA%\talkloft\`의 YAML을 읽지 않는다. YAML은 사용자가 고른 곳으로 내보내고, 고른 곳에서 가져온다.

## config.yaml

```yaml
version: 1

hotkeys:                   # 동작은 hotkeys-profiles.md 참고
  record:
    keys: right_option     # Windows 기본값은 ctrl+alt+space. 좌우는 앞에 쓴다(right_option)
    mode: hybrid           # hybrid | push_to_talk | toggle | double_tap
  cancel: escape           # 녹음·처리 중이거나 미리보기 패널이 열려 있을 때만 가로챔
  preview_once: tab        # 녹음 중에만 가로챔. 이번 발화만 미리보기로 바꾼다. 다른 단축키와 겹치면 쓰지 않음
  finish_recording: enter  # 녹음 중에만 가로챔. 녹음을 끝내고 제출한다. 다른 단축키와 겹치면 쓰지 않음
  paste_last: null
  retry_last: null
  fix_last: null
  edit_selection: null     # 선택 텍스트 명령 편집 (D-20)
  panel_edit_all: cmd+k          # 미리보기 패널 안에서만 들음(D-92, Windows 기본값은 ctrl+k·ctrl+j·ctrl+r). 전체 내용 수정. 다른 단축키와 겹치면 쓰지 않음
  panel_edit_selection: cmd+j    # 선택영역 수정
  panel_respeak: cmd+r           # 다시 녹음

audio:
  input_device: default    # 장치 이름 또는 default
  media_during_recording: keep  # keep | pause | lower_volume. 녹음하는 동안 재생 중인 미디어(D-89, macOS 만)

vad:
  backend: silero          # silero | earshot
  pause_ms: 400            # 이 길이 이상 쉬면 조각을 자름 (D-13)
  max_chunk_ms: 12000      # 쉼 없이 이 길이를 넘으면 가장 조용한 지점에서 자름

stt:
  default: local           # 이 기기 모델 제공자. 프로필이 지정하지 않을 때 쓴다. mode: local 이면 앱이 켜져 있는 동안 올려 둠
  # mode: local            # local | remote_first | remote_only. 원격 STT를 쓰는 방식, 생략하면 local (D-55)
  # remote: remote         # 원격 STT 제공자 ID(openai_compatible·deepgram·elevenlabs). mode 가 원격을 쓰면 필수
  # language: ko           # 생략하면 받아쓰기 언어 팩(dictionary.yaml 의 language.primary)을 따름, null이면 자동 감지
  use_vocabulary: true     # dictionary.yaml의 vocabulary를 STT에 전달(Whisper 모델은 받지 않음, D-39)
  idle_unload_s: 120       # 다른 모델을 쓴 뒤 이 시간 동안 안 쓰면 기본 모델로 되돌림(원격을 쓰면 내림)
  providers:
    local:
      type: transcribe_cpp
      model: qwen3-asr-1.7b           # 모델 카탈로그 ID. 기본 모델 (D-44)
      quant: q8_0
      device: auto                    # auto | gpu | cpu
      # timeout_ms: 60000             # 선택. 조각 하나 전사의 시간 제한 (D-28). 생략하면 60초
    local-whisper:
      type: transcribe_cpp
      model: whisper-large-v3-turbo
      quant: q8_0
    # my-model:              # 카탈로그 밖 모델: model 대신 model_path (D-22)
    #   type: transcribe_cpp
    #   model_path: /path/to/model.gguf   # 절대 경로. 가져올 때 ~는 홈 폴더로 펼친다
    # remote:                # 원격 STT: OpenAI 전사 API 형식 서버 (D-55)
    #   type: openai_compatible
    #   base_url: http://100.64.0.10:8080/v1
    #   model: whisper-large-v3-turbo     # 서버의 모델 이름
    #   api_key: keychain:remote-stt      # 선택
    #   timeout_ms: 10000                 # 선택. 생략하면 10초
    #   vocabulary: true                  # 선택. 사전 용어를 prompt 에 싣는다. 생략하면 false (D-55)
    # deepgram:              # 클라우드 STT: Deepgram Nova-3 (D-73)
    #   type: deepgram
    #   api_key: keychain:deepgram        # 필수
    #   model: nova-3                     # 선택. 생략하면 nova-3
    #   language: multi                   # 선택. 요청의 언어 대신 이 제공자에 보낼 값
    #   vocabulary: true                  # 선택. 사전 용어를 keyterm 으로 싣는다. 생략하면 false
    # elevenlabs:            # 클라우드 STT: ElevenLabs Scribe (D-73)
    #   type: elevenlabs
    #   api_key: keychain:elevenlabs      # 필수
    #   model: scribe_v2                  # 선택. 생략하면 scribe_v2
    #   zero_retention: true              # 선택. 무보존 모드(기업 요금제만). 생략하면 false

logging:                   # 로그 (D-24)
  level: info
  retention_days: 7
  max_total_mb: 50
  content_debug_until: null  # 내용 디버그 모드가 끝나는 시각(RFC 3339). 설정 창의 켜기·끄기 버튼이 쓴다

updates:                   # 업데이트 확인 (D-25, 공개 배포 버전)
  auto_check: false        # 첫 실행 안내 9단계·설정 창 「정보」에서 사용자가 정함. 켜면 하루 한 번 latest.json 확인
  channel: stable          # stable(정식) | preview(시험). 모르는 값은 stable

ui:                        # 데스크톱 앱 화면 (D-70)
  language: system         # system | ko | en. system 이면 OS 선호 언어에서 ko·en 중 앞의 것, 둘 다 없으면 en

models:                    # 모델 받기 (D-22)
  mirrors: []              # 선택. Hugging Face 실패 시 시도할 주소. 파일은 {mirror}/{repo}/{revision}/{filename}. sha256 검증은 같음

llm:
  chain: [anthropic-fast, local]      # 끝에 raw가 자동으로 붙음
  timeout_ms: 2000                    # 제공자별 기본값
  budget_ms: 3500                     # 키를 뗀 뒤부터 잰 발화 전체 예산
  edit_timeout_ms: 15000              # 미리보기 패널에서 지시로 고칠 때의 제공자 하나 타임아웃. 1~120000 (D-92)
  edit_budget_ms: 30000               # 그 수정 하나 전체의 예산. 1~120000 (D-92)
  providers:
    local:
      type: openai_compatible
      base_url: http://localhost:11434/v1
      model: gemma4:e4b               # D-06
      reasoning_effort: none          # 추론 끔 (D-06, D-12)
    anthropic-fast:
      type: anthropic
      model: claude-haiku-5-5         # D-07
      api_key: keychain:anthropic
      timeout_ms: 2000                # 제공자별로 덮어쓸 수 있음
      effort: low                     # 선택. low·medium·high·xhigh·max. 생략하면 보내지 않음 (D-07, D-29)
    openai-fast:
      type: openai_compatible
      base_url: https://api.openai.com/v1
      model: <빠른 소형 등급 모델>
      api_key: keychain:openai
      # reasoning_effort: low         # 선택. none·minimal·low·medium·high·xhigh·max. 생략하면 보내지 않음 (D-29)

history:
  enabled: true
  retention_days: null     # null이면 지우지 않음
  keep_audio: false        # 디버그용. 켜면 data/audio/에 WAV 저장
  store_context: true      # 선택 텍스트를 기록에 저장 (D-20). false면 길이·해시만
  keep_recent_audio:       # 플레이그라운드에서 STT부터 다시 돌리기용 (D-17). 기본 꺼짐. data/audio/recent/ 에 녹음 전체를 WAV 로
    enabled: false
    count: 20
    hours: 24

context:                   # 선택 텍스트를 읽지 않을 앱, 모든 프로필 공통 (D-20)
  exclude_apps:
    macos_bundle: [com.1password.1password, com.apple.keychainaccess]
    windows_exe: [1Password.exe, KeePassXC.exe]

stats:                     # 통계 대시보드 (D-18)
  typing_cpm: 300          # 내 타이핑 속도 (분당 글자 수)
  prices: {}               # 선택. 제공자별 토큰 단가

# pipeline:                # 통합 처리 (D-74, relay.md). 생략하면 단계별
#   mode: steps            # steps | integrated. 프로필 pipeline.mode 가 덮어씀
#   relay: home            # 통합 처리에 쓸 릴레이 ID. mode 가 integrated 면 필수
#   relays:
#     home:
#       base_url: https://relay.home.ts.net   # http 는 루프백·사설망 IP 만
#       token: keychain:relay-home            # 필수. keychain: 참조만
```

규칙:

- 제공자 `type`: STT는 `transcribe_cpp`(이 기기 모델), `openai_compatible`(원격 전사 서버, D-55), `deepgram`·`elevenlabs`(클라우드 STT, D-73)이고 `transcribe_cpp` 가 아닌 셋을 「원격 종류」라 부른다. LLM은 `openai_compatible`과 `anthropic`이다. Gemini와 OpenRouter는 `openai_compatible`로 쓴다.
- `transcribe_cpp` STT 제공자는 `model`(카탈로그 ID)과 `model_path` 중 정확히 하나를 쓴다. `base_url`·`api_key`·`vocabulary`를 쓰면 오류다.
- `openai_compatible` STT 제공자는 `base_url`(버전 경로까지, `http(s)`)과 `model`(서버의 모델 이름, 카탈로그와 맞추지 않는다)이 필수다. `api_key`(참조), `timeout_ms`, `vocabulary`(불리언, 사전 용어를 `prompt`에 싣는가, 생략하면 거짓, [D-55](../../adr/d-55-remote-stt-and-stt-chain.md))는 선택이다. Whisper 계열 서버는 용어를 실으면 짧은 한국어 발화가 영어로 깨지므로, 용어를 받는 서버에서만 `vocabulary: true`로 켠다. `model_path`·`quant`·`device`를 쓰면 오류다. 요청 모양은 [제공자 인터페이스](providers.md) 「원격 STT 제공자」.
- `deepgram`·`elevenlabs` STT 제공자는 `api_key`(참조)가 필수다. `model`(생략하면 `nova-3`·`scribe_v2`), `base_url`(생략하면 그 회사의 기본 주소, 검증은 `openai_compatible` 과 같다), `language`(문자열, 요청의 언어 대신 그 제공자에 보낼 값), `timeout_ms`, `vocabulary`(불리언, 사전 용어를 용어 힌트로 싣는가, 생략하면 거짓)는 선택이다. `zero_retention`(불리언, 생략하면 거짓)은 `elevenlabs` 에만, `language` 는 `deepgram`·`elevenlabs` 에만 쓸 수 있고 다른 종류에 쓰면 오류다(요청의 언어는 `stt.language`·프로필 `stt.language` 다). `model_path`·`quant`·`device`를 쓰면 오류다. 요청 모양은 [제공자 인터페이스](providers.md) 「클라우드 STT 제공자」([D-73](../../adr/d-73-cloud-stt-and-shared-routing.md)).
- `stt.default`와 프로필 `stt.provider`는 `transcribe_cpp` 제공자여야 한다. `stt.remote`와 프로필 `stt.remote`는 원격 종류 STT 제공자여야 한다. 기기 `stt.mode`가 원격을 쓰는데 `stt.remote`가 없으면, 어느 프로필(꺼진 프로필 포함)의 방식(프로필 `stt.mode`, 없으면 기기)이 원격을 쓰는데 그 프로필 `stt.remote`도 기기 `stt.remote`도 없으면 오류다(D-73). 원격을 쓰는 방식이 하나도 없으면 `stt.remote`는 남아 있어도 쓰지 않는다. 원격 경로 이름(`<원격 ID>><이 기기 모델 ID>`, 원격 ID 는 프로필 `stt.remote` 또는 `stt.remote`)이 어떤 STT 제공자 ID와 글자까지 같으면 오류다(경로 이름으로 체인을 고르기 때문이다). 방식별 체인과 경로 이름은 [제공자 인터페이스](providers.md) 「STT 방식과 체인」. `model`과 `quant`는 대소문자를 가리지 않고 카탈로그와 맞춘다(`qwen3-asr-1.7b` = `Qwen3-ASR-1.7B`, `q8_0` = `Q8_0`).
- Android(`Platform::Android`, [D-72](../../adr/d-72-android-ffi-boundary.md))는 이 기기 STT 모델이 없어 `stt.default`·프로필 `stt.provider` 규칙을 보지 않고, 원격 방식에 원격 ID(`stt.remote`·프로필 `stt.remote`)가 없어도 오류로 보지 않는다 — 첫 실행에는 아직 서버가 없고, 그때는 받아쓰기를 시작할 때 「STT 가 없음」으로 막는다([D-75](../../adr/d-75-android-ime-app.md)). 전역 단축키와 프로필 전용 단축키(표기·입력 키·겹침)도 보지 않는다. 원격 ID 가 가리키는 제공자가 있고 원격 종류인지 등 나머지 규칙은 같다.
- 통합 처리(2단계, [D-74](../../adr/d-74-model-relay-and-integrated-pipeline.md), 설계는 [모델 릴레이와 통합 처리](relay.md) 「기기 쪽 설정」, 위 예시에는 기본값과 같게 주석으로 둔다): 기기 설정에 `pipeline.mode`(`steps` 기본·`integrated`), `pipeline.relay`(릴레이 ID, `integrated` 면 필수), `pipeline.relays.<id>`(`base_url` 필수, 검증은 원격 STT 주소와 같고 `http` 는 루프백·사설망 주소만, `token` 필수이고 `keychain:` 참조만 — 화면이 만드는 이름은 `keychain:relay-<id>`, 선택 `timeout_ms`(1~60000, 생략하면 10초)·`finish_timeout_ms`(1~120000, 생략하면 30초)·`opus_kbps`(6~510))를 둔다. 프로필에는 `pipeline.mode` 만 둔다(생략하면 기기 값). 프로필의 `integrated` 는 이 기기에 릴레이가 없어도 오류가 아니다 — 그 기기에서는 단계별로 처리한다(동기화 보류를 일으키지 않는다). 선택 텍스트 명령 방식은 프로필이 `integrated` 여도 단계별이다. 릴레이 게이트웨이는 새 키 없이 `openai_compatible` 제공자(`base_url` = 릴레이 `/v1`, `api_key: keychain:relay-<id>`)로 붙인다.
- `model_path`는 절대 경로로 저장한다. 가져올 때 맨 앞의 `~`(`~`, `~/…`)는 홈 폴더로 펼쳐 저장하고, 상대 경로는 검증 오류라 가져오기를 거부한다. 설정 화면에서 고른 파일은 늘 절대 경로다.
- STT 제공자의 `timeout_ms`는 선택이고 1 이상이다. 조각 하나를 전사하는 시간 제한이고, 넘기면 그 칸은 `Timeout`이다([제공자 인터페이스](providers.md) 「체인과 폴백」). 생략하면 종류별 runtime 기본값이다: 원격 종류(`openai_compatible`·`deepgram`·`elevenlabs`)는 10초(D-55·D-73, 판단값. 원격이 멈췄을 때 첫 폴백을 오래 기다리지 않게), `transcribe_cpp`는 60초(`talkloft-runtime` `DEFAULT_STT_TIMEOUT`)다. 아래는 `transcribe_cpp`의 60초 근거다. 조각은 `vad.max_chunk_ms`(기본 12초)를 넘지 않고, 첫 조각 호출 안에 모델 올리기와 GPU 실패 뒤 CPU 재시도가 들어갈 수 있어, 12초 조각을 실시간의 5배 느리기까지 기다리는 값이다. 로컬 엔진에서 시간 제한은 워커를 끝내고 다시 올리게 하므로(D-30) 짧게 잡으면 비싸다. 값은 [D-44](../../adr/d-44-stt-default-qwen3-asr.md)(기본 Qwen3-ASR-1.7B)의 지연 측정으로 다시 정한다(D-44 「확인할 것」). STT에는 발화 예산(`budget_ms`)이 없다. 평가 도구(`talkloft eval`)는 STT 시간 제한을 두지 않는다(느린 조각의 시간을 재야 한다).
- LLM 제공자는 `model`이 필수다. `openai_compatible`은 `base_url`도 필수다.
- LLM 제공자의 `base_url`은 버전 경로까지 적는다(`.../v1`). `anthropic`은 생략하면 `https://api.anthropic.com/v1`이다.
- 추론 정도는 선택 필드다(D-29). `effort`(`low`·`medium`·`high`·`xhigh`·`max`)는 `anthropic`에만, `reasoning_effort`(`none`·`minimal`·`low`·`medium`·`high`·`xhigh`·`max`)는 `openai_compatible`에만 쓴다. 다른 종류의 제공자에 쓰면 오류다(보내지 않는 값이 남으면 사람이 추론을 껐다고 믿게 된다). 생략하면 요청에 싣지 않고 모델 기본값으로 돈다. Claude Haiku 5.5는 `effort`가 없거나 `high` 이하면 앱이 추론을 끈다([D-95](../../adr/d-95-anthropic-thinking-off.md)). `reasoning_effort`는 서버·모델마다 이 중 일부만 받는다.
- `api_key` 값은 참조만 허용한다. `keychain:<이름>`은 OS 보안 저장소(서비스 `talkloft`, 계정 `<이름>`), `env:<변수>`는 환경 변수다. 평문 키는 읽기를 거부하고 오류를 낸다. 숫자·불리언 값도 평문으로 본다. Android(2단계)에서 `keychain:<이름>` 은 앱의 비밀 저장소(Keystore AES 키로 감싼 `noBackupFilesDir` 아래 파일)의 `<이름>` 항목이고, `env:` 는 늘 없음이다([D-72](../../adr/d-72-android-ffi-boundary.md)).
- 모르는 키라도 이름이 API 키 자리로 보이고(`key`, `*_key`, `*-key`, 이름에 `apikey`·`api_key`·`api-key`·`token`·`secret`·`password`가 든 것) 값이 참조가 아니면 오류다.
- 체인이나 프로필에서 정의되지 않은 제공자 이름을 쓰면 오류다. 정의만 하고 쓰지 않는 제공자는 허용한다.
- `raw`는 예약된 이름이다. 제공자 ID로 쓰거나 체인에 적으면 오류다. 같은 제공자가 체인에 두 번 나오면 경고하고 두 번째는 시도하지 않는다.
- 단축키가 서로 겹치면(전역 단축키끼리, 프로필 전용 단축키 포함) 오류다. `preview_once`·`finish_recording`이 다른 단축키나 고정 키 `backspace`와 겹친 것은 경고이고 그 두 키를 쓰지 않는다([D-92](../../adr/d-92-preview-editor-voice-edits.md)). 수정 키만 쓴 단축키가 다른 단축키를 누르는 도중에 먼저 눌리면 경고한다. 등록이 읽지 못할 것이 확실한 표기(키가 둘, 좌우를 붙인 `fn`, `plus`)는 오류다. 겹침을 판단하는 표기 정규화는 [단축키와 프로필](hotkeys-profiles.md#녹음-단축키-동작-방식)에 있다.
- 미리보기 패널의 단축키(`panel_edit_all`·`panel_edit_selection`·`panel_respeak`, [D-92](../../adr/d-92-preview-editor-voice-edits.md))가 다른 단축키와 겹치면 경고이고 그 키를 쓰지 않는다. 에디터의 고정 키, 수정 키 없는 입력 키(F 키는 된다), 수정 키만 쓴 것, `fn`, 마우스 단추는 오류다. 목록은 [단축키와 프로필](hotkeys-profiles.md#미리보기-패널의-단축키)에 있다.
- `llm.edit_timeout_ms`·`llm.edit_budget_ms`는 1~120000이다. 벗어나면 오류다. 뜻은 [제공자 인터페이스](providers.md#미리보기-패널의-지시-수정-d-92)에 있다.
- 늘 등록되는 단축키(`cancel`·`preview_once`·`finish_recording` 밖의 전역 단축키)와 프로필 단축키(꺼진 프로필 포함)에 수정 키 없는 입력 키·Shift만 붙인 입력 키를 쓰면 오류다(D-36, [단축키와 프로필](hotkeys-profiles.md) 「녹음 단축키 동작 방식」).
- `stats.prices`에 정의되지 않은 LLM 제공자가 있으면 경고한다.
- `stats.typing_cpm`은 1 이상이어야 한다(절약 시간 식이 이 값으로 나눈다). `stats.prices`의 `input_per_mtok`·`output_per_mtok`는 0 이상의 수여야 한다. 어기면 오류다([통계](stats-dashboard.md) 「설정」).
- `vad.pause_ms`와 `vad.max_chunk_ms`는 1 이상이어야 한다. 0이면 설정 검증이 오류로 거부한다(녹음을 열 때 `talkloft-audio`도 거부한다). 쉼은 VAD 프레임(Silero 30 ms, Earshot 16 ms) 단위로 재므로 실제로 자르는 쉼은 `pause_ms`보다 한 프레임까지 길 수 있다. `max_chunk_ms`에 닿으면 조각 뒤쪽 절반에서 가장 조용한 30 ms 지점을 자른다. 자른 조각 중 가장 큰 30 ms RMS가 -60 dBFS 미만인 약한 조각은 STT에 보내지 않는다([D-67](../../adr/d-67-drop-weak-chunks.md)). 이 기준값은 설정 키가 아니라 앱 내장값이다(D-29처럼 기준값은 내장값만 둔다).
- `logging.content_debug_until`은 RFC 3339 시각이다(`talkloft-runtime`과 같은 해석, `jiff::Timestamp`). 읽을 수 없으면 설정 검증이 경고한다. 오류로 거부하지 않는 것은 앱이 그 값을 꺼진 것으로 보고 계속 돌 수 있기 때문이다([로그](logging.md) 「내용 디버그 모드」).
- `updates.channel` 은 `stable`·`preview` 다. 그 밖의 값은 오류가 아니라 `stable` 로 읽는다: 고른 적 없는 사람에게 시험 버전이 가지 않고, 뒤에 채널이 늘어도 옛 앱이 설정을 읽지 못하게 되지 않는다. 기기 설정이라 동기화하지 않는다. 0.5.0 이하는 이 키를 모르는 키로 경고하고 무시한다([배포](distribution.md) 「업데이트 채널」).
- `ui.language`는 `system`·`ko`·`en` 중 하나다(그 밖의 값은 오류). 데스크톱 앱 셸과 UI 만 읽는다. runtime 이 설정을 읽은 직후 이 칸을 떼어 내므로(`LoadedSettings::check` 가 `ui` 로 따로 쥔다) 받아쓰기 흐름(`Assembly`)이 받는 설정 구조체는 이 값과 무관하게 같다 — STT 언어(`stt.language`)·정리 프롬프트·말투·출력 검사·`replay`·평가는 화면 언어를 모른다([D-70](../../adr/d-70-desktop-ui-languages.md) 「화면 언어와 받아쓰기 결과 언어를 가른다」). 기기 설정이라 동기화하지 않는다. 고르는 자리와 `system` 의 판정은 [저장소와 크레이트 구조](workspace.md) 「화면 언어」.

## profiles.yaml

```yaml
version: 1
default: messenger         # 전용 단축키도 아니고 앱 매칭도 안 될 때. 없거나 꺼졌으면 프로필 없이 기본값

profiles:
  - id: ai_coding
    name: AI 코딩 도구
    enabled: true
    hotkey: { keys: right_cmd, mode: hybrid }   # 선택. 앱과 상관없이 이 프로필로 녹음
    match:
      macos_bundle: [com.apple.Terminal, com.googlecode.iterm2]
      windows_exe: [WindowsTerminal.exe]
      window_title: ['(?i)claude code']           # 정규식, 선택
    stt:
      provider: local      # 생략하면 stt.default
      # mode: local        # 선택. local | remote_first | remote_only. 생략하면 stt.mode (D-55)
      # remote: deepgram   # 선택. 이 프로필의 원격 STT 제공자 ID. 생략하면 stt.remote (D-73)
      # language: ko       # 선택. 생략하면 stt.language, 그것도 생략이면 받아쓰기 언어 팩 (D-80)
    llm:
      enabled: true
      chain: [local]       # 생략하면 llm.chain
      style: minimal       # minimal | casual | polished (D-12에서 지시문 정의)
      instructions: |
        축약하거나 요약하지 말 것. 질문 형태여도 답하지 말고 문장만 정리할 것.
    skip_llm_max_words: 4  # 이 단어 수 이하면 LLM을 건너뜀
    display:               # 플로팅 UI 표시 (D-19)
      color: "#0083a3"
      icon: "⌘"
    context:               # 선택 텍스트 맥락 (D-20)
      selected_text: true
      selection_fallback_copy: true
      max_chars: 4000
    output:                # 동작은 text-insertion.md, floating-ui.md 참고
      mode: preview                # auto | preview (D-19)
      press_enter: false
      on_focus_change: clipboard   # clipboard | paste
      paste_keys: null             # null이면 Cmd+V / Ctrl+V
      restore: receipt             # receipt | fixed_delay

  - id: messenger
    name: 메신저
    match:
      # 번들 ID와 실행 파일 이름은 설치된 앱에서 확인해 맞춘다
      macos_bundle: [com.tinyspeck.slackmacgap, com.kakao.KakaoTalkMac, com.hnc.Discord]
      windows_exe: [slack.exe, KakaoTalk.exe, Discord.exe]
      android_package: [com.Slack, com.kakao.talk, com.discord]   # Android 패키지 이름은 대소문자를 가린다(D-75)
    llm: { style: casual }

  - id: document
    name: 문서
    match:
      macos_bundle: [com.apple.mail]
      windows_exe: [OUTLOOK.EXE]
      android_package: [com.google.android.gm]                    # Gmail
    llm: { style: polished }
```

- 프로필 선택 순서: 프로필 전용 단축키 → 포커스 앱 매칭(목록 순서상 처음 맞는 것) → `default`. `default`를 생략했거나 그 프로필이 꺼져 있으면 프로필 없이 `config.yaml`의 기본값으로 녹음한다(D-28). 목록의 다른 프로필을 대신 쓰지 않는다. 자세한 동작은 [단축키와 프로필](hotkeys-profiles.md)에 있다.
- 한 프로필 안에서는 앱 조건(`macos_bundle`, `windows_exe`, `android_package`) 중 하나가 맞고, `window_title`이 있으면 그것도 맞아야 한다. `android_package`(Android 패키지 이름 목록, `EditorInfo.packageName`)는 Android 앱의 키다([D-75](../../adr/d-75-android-ime-app.md)). Android 는 `android_package` 만 보고 데스크톱 두 목록은 보지 않는다. 한 프로필이 데스크톱 목록과 Android 패키지를 함께 가질 수 있다(동기화되므로, 위 예시의 「메신저」).
    - `macos_bundle`·`windows_exe`는 대소문자를 가리지 않고 비교한다. `android_package` 는 대소문자를 가린다.
    - Android 에서는 `window_title` 이 늘 맞지 않는다(창 제목이 없다). 그래서 `window_title` 이 있는 프로필은 Android 에서 자동 선택되지 않는다. 같은 꼴로 `context.exclude_apps` 에도 `android_package` 를 둔다(Android 기본값은 비밀번호 관리자 Bitwarden `com.x8bit.bitwarden`·1Password `com.onepassword.android`·KeePassDX `com.kunzisoft.keepass.free`·`com.kunzisoft.keepass.libre` 이고 데스크톱 두 목록은 비어 있다. 데스크톱 기본값의 `android_package` 는 비어 있다). Android 는 `android_package` 만, 대소문자를 가려 비교한다. 목록만 쓴 형식(`exclude_apps: [...]`)은 데스크톱 두 OS 몫이고 `android_package` 를 채우지 않는다.
    - `android_package` 는 패키지 이름 꼴만 검증한다: 점으로 나뉜 두 마디 이상, 마디마다 영문자로 시작하고 영문자·숫자·`_` 만. 꼴이 틀리면 오류다(`match.android_package`, 프로필·전역 `context.exclude_apps.android_package`). 모든 OS 가 같은 규칙으로 본다.
    - 앱 조건 없이 `window_title`만 있으면 모든 앱에서 창 제목만 본다. 앱 조건도 `window_title`도 없으면 자동 선택하지 않는다.
    - 지금 OS의 앱 목록이 비어 있고 다른 OS의 목록만 있으면 지금 OS에서는 자동 선택하지 않는다(`window_title`이 있어도).
    - 전용 단축키의 프로필이 없거나 꺼졌으면(설정을 다시 읽은 사이) 앱 매칭으로 넘어간다.
- 프로필 `id`는 기록(D-10)과 2단계 동기화의 키다. 바꾸면 다른 프로필로 취급한다. 빈 `id`와 겹치는 `id`는 오류다.
- `default`가 `profiles`에 없는 프로필이면 오류다.
- `name`은 생략할 수 있고, 생략하면 녹음 알약에 `id`를 보인다.
- `match.window_title` 정규식을 컴파일할 수 없으면 오류다(사전 정규식과 달리 건너뛸 규칙 단위가 없다).
- `llm.style`은 내장 스타일이나 `prompts/styles.yaml`에 정의한 이름이어야 한다. 없는 이름이면 오류다.
- Android 는 출력 설정 가운데 `output.mode`·`output.press_enter` 만 읽고, 붙여넣기 쪽(`paste_keys`·`restore`·`on_focus_change`)은 읽지 않는다(입력이 `commitText` 라 클립보드를 쓰지 않는다, [D-75](../../adr/d-75-android-ime-app.md)).
- `output.mode`의 옛 값 `preview_on_change`는 오류 없이 `preview`로 읽는다([D-92](../../adr/d-92-preview-editor-voice-edits.md)). 저장된 값은 앱이 먼저 고치지 않고, 사용자가 그 프로필을 저장하거나 내보낼 때 `preview`로 쓴다. 가져오기·되돌리기·동기화로 받은 값은 그대로 저장된다. 옛 판 앱이 이 값을 동기화로 보낼 수 있으므로 해석을 지우지 않는다.
- `output.paste_keys`는 글자·숫자·`space` 하나와 `fn` 밖의 수정 키 조합만 쓴다. Windows는 `insert`도 쓸 수 있다. 그 밖의 키는 설정 검증이 오류로 거부한다. 설정 검증은 OS를 가리지 않고 `insert`를 받으므로, macOS의 `insert`는 `talkloft-platform`이 붙여넣기 설정을 만들 때 거부한다.
- 2단계 동기화 때 전용 단축키는 기기마다 다를 수 있으므로, 기기별 덮어쓰기를 `config.yaml`의 `hotkeys.profiles.<id>`로 허용한다. 값이 `null`이면 이 기기에서 그 프로필 전용 단축키를 끈다. `profiles.yaml`에 없는 `id`면 경고하고 쓰지 않는다(동기화로 나중에 올 수 있다).

## dictionary.yaml

새 설정 DB 의 처음 사전은 비어 있다. 용어와 치환은 고른 언어 팩([D-76](../../adr/d-76-language-packs.md))이 읽기 전용 층으로 채운다(아래 「언어 팩」).

```yaml
version: 1

# language:                # 받아쓰기 언어(D-76). 생략하면 아래 값이다
#   primary: ko            # 주 언어 팩 id
#   mixed: [en]            # 혼용 언어 0~2개, 주 언어 팩의 mixed 칸에 있는 것만
#   pack_dictionary: true  # false 면 팩의 용어·치환을 쓰지 않는다

vocabulary: []             # 내 용어. 고른 언어 팩의 용어(한국어 팩: React, useEffect, Kubernetes, talkloft)는 여기에 없어도 쓰인다

replacements: []           # 내 치환 규칙. 팩의 치환 규칙 위에 얹히고, 같은 match 면 이것이 이긴다
```

사용자가 고친 사전의 예(1단계가 처음 값으로 넣던 네 줄은 지금 한국어 팩에 있다. 1단계부터 쓰던 설정 DB 에는 이 줄들이 사용자 행으로 남아 있고, 팩의 같은 항목과 키가 같아 사용자 행이 이긴다):

```yaml
language:
  primary: ko
  mixed: [en]
  pack_dictionary: true
  hide:                    # 쓰지 않을 팩 항목의 자연 키
    vocabulary: [Kubernetes]
    replacements: ["쿠버(네티스|네티즈)"]

vocabulary:                # STT 용어 힌트(Whisper 제외, D-39)와 LLM 프롬프트에 함께 쓰는 목록, 앞쪽이 우선
  - React
  - useEffect
  - talkloft

replacements:              # 사전 치환, STT 출력에 적용
  - match: 리액트
    to: React
  - match: 유즈 이펙트
    to: useEffect
  - match: 디비
    regex: false
    to: DB
  - match: 톡 로프트
    to: talkloft
    particles: false       # 기본 true: 뒤에 붙은 조사·「들」·「하다」 활용형을 살려 둔 채 치환
```

- 치환은 긴 `match`부터 적용한다. 길이는 `match` 문자열의 글자 수다(정규식 규칙도 패턴 문자열 길이). 길이가 같으면 파일 순서다. 기본은 글자 그대로 비교하고(대소문자 구분), 앞은 단어 경계, 뒤는 단어 경계 또는 아래의 붙는 꼴을 허용한다("리액트를" → "React를").
- 단어 경계는 앞뒤 글자가 글자·숫자(한글 음절 포함)나 `_`가 아닌 자리다.
- 뒤에 붙어도 되는 것은 조사, 복수 접미사 `들`, `하다` 활용형이다(D-28). 조사는 `talkloft-core`의 조사 목록(`replace.rs`의 `PARTICLES`: 격조사·보조사와 서술격 조사 활용형)에 있는 것을 최대 세 개까지 이어 붙인 꼴만 인정한다("에서는", "까지도"). `들`은 조사와 같은 줄에서 함께 세 개 한도 안에 센다("컴포넌트들을"은 둘, "컴포넌트들에서부터는"은 넷이라 바뀌지 않는다). `하다` 활용형은 두 단계로 본다: 어간(`VERB_STEMS`: 하·해·했·할·한·합·하시·하셨) 뒤에 어미 목록(`VERB_ENDINGS`)의 꼴을 세 개까지 이어 붙인 것만 받는다("커밋했어", "커밋하겠습니다", "커밋하는대로"). 어간이 「해」일 때만 그 사이에 보조 용언 어간(`AUXILIARY_STEMS`: 주다·보다·놓다·두다·버리다·드리다) 하나가 올 수 있다("커밋해줘", "커밋해봤어". "커밋하줘"는 받지 않는다). 어간 뒤에는 조사가 오지 않고 「활용형 + 조사」도 받지 않는다("할인"을 막는 대가로 "하는가"는 바뀌지 않는다. 「라」·「잖아」·「대로」만 어미로 받는다). 「하」 단독과 「하」 뒤의 「나」는 활용형이 아니다("하나"). 받는 꼴의 목록과 판정 방식은 `replace.rs`가 정본이다. 그 밖의 글자가 붙으면 다른 단어로 보고 치환하지 않는다("리액트네이티브"). 넓힌 꼴의 오치환은 평가 세트로 본다.
- 치환은 한 번에 한다. 긴 규칙이 먼저 자리를 잡고 겹치는 짧은 규칙은 버린다. 이미 바뀐 자리는 다시 바꾸지 않는다.
- `to`는 글자 그대로 넣는다. 정규식 캡처 참조(`$1`)는 펼치지 않는다.
- `regex: true`인 규칙은 Rust `regex` 문법을 쓴다. 불러올 때 컴파일하고, 실패한 규칙만 건너뛰고 경고한다. 건너뛰는 자리는 설정 검증 하나다: 중복 규칙처럼 읽은 설정 값(`ConfigSet`)에서 뺀다(설정 DB의 행은 그대로 둔다). `talkloft-core`의 치환기는 받은 규칙만 쓰고, 컴파일 실패를 건너뛰는 것은 설정 검증을 거치지 않은 값에 대한 방어로만 남는다. 정규식 규칙도 위의 경계·조사 규칙을 따른다.
- 치환 규칙의 키는 `match` 문자열이다. 2단계 동기화는 이 자연 키로 항목을 합친다. 빈 `match`는 오류다. 같은 `match` 규칙이 두 번 나오면 앞의 것만 쓰고 경고한다.
- `vocabulary`에 같은 용어가 두 번 나오면 경고한다.

언어 팩([D-76](../../adr/d-76-language-packs.md), 작업 B 구현. 형식과 합치는 순서는 [언어 팩](language-packs.md) 「설정과 합친 사전」):

- 사전 몫에 문서 행 `language` 를 둔다: `primary`(주 언어 팩 `id`, 내장 기본값 `ko`), `mixed`(혼용 언어 0~2개, 주 언어 팩의 혼용 칸에 있는 것만, 내장 기본값 `[en]`), `pack_dictionary`(거짓이면 팩의 용어·치환을 쓰지 않음, 기본 참), `hide.vocabulary`·`hide.replacements`(쓰지 않을 팩 항목의 자연 키). 가져오기·내보내기 꼴은 `dictionary.yaml` 맨 위의 `language:` 키다. 프로필은 `language.primary`·`mixed` 만 덮어쓴다.
- 팩의 용어·치환은 설정 DB 에 쓰지 않는다. 실행 중 설정을 만들 때 읽기 전용 층으로 얹고, 같은 자연 키는 사용자 항목 > 혼용 칸(고른 순서) > 팩 바탕 칸 순서로 앞의 것 하나만 쓴다. 용어 순서는 사용자 → 혼용 칸 → 바탕 칸이다.
- `stt.language`(기기·프로필)를 생략하면 그 발화의 주 언어 팩 `stt.language` 를 따른다(한국어 팩은 `ko` 라 지금과 같다). `null`(자동 감지)과 명시한 코드는 지금 뜻 그대로다. 그래서 기본 YAML 에는 `stt.language` 줄이 주석으로만 있다(새 설정 DB 에 `ko` 를 사용자 값으로 넣으면 주 언어 팩을 바꿔도 STT 언어가 따라오지 않는다). 내보낸 `config.yaml` 은 저장하지 않은 `stt.language` 를 지금 고른 주 언어 팩의 값으로 기본값 주석 줄(`# language: ko  # 기본값`)에 써 키를 찾을 수 있게 한다. 그 줄의 주석을 풀면 그 값으로 고정된다(팩을 바꿔도 따라가지 않는다). 기본 `profiles.yaml` 의 `ai_coding` 도 같은 까닭으로 `stt.language` 를 적지 않는다([D-80](../../adr/d-80-ai-coding-stt-language-follows-the-pack.md), 1단계 기본값은 `ko`). 이미 그 값이 저장된 설정 DB 는 그대로다.
- 검증: `primary` 는 이 기기에 있는 팩이어야 하고(앱 내장 팩과 파일로 가져온 팩, 같은 `id` 면 가져온 팩), `mixed` 는 2개까지·같은 코드 두 번 없이·주 언어 팩의 `mixed` 칸에 있는 것만이다. 어기면 오류다. 프로필이 `primary` 만 바꾸고 물려받은 `mixed` 가 그 팩에 없으면 프로필의 `language.primary` 에 오류를 낸다(프로필에 `mixed` 를 적어 고친다). `hide` 의 키는 팩에 없어도 오류가 아니다(쓰이지 않을 뿐).

## 불러오기, 검증, 변경 반영

### 시작할 때

- runtime이 데이터 폴더의 `settings.db`를 연다. 없으면 만들고, 그 OS의 기본 설정(`crates/config/defaults/`의 YAML, 그 OS의 기본 녹음 키)을 가져오기와 같은 길로 넣는다. Android(2단계)의 기본 설정은 STT 방식 원격, 전역 단축키 없음, 로컬 엔진 칸 없음이다. 데스크톱 전용 키(단축키, 출력 방식)는 스키마에 남고 Android 에서는 읽기만 하며, 동기화로 받은 프로필의 전용 단축키는 Android 에서 검증 대상이 아니다([D-72](../../adr/d-72-android-ffi-boundary.md)). 앱 내장 기본값과 같은 값은 저장하지 않는다(아래 「기본 설정」). 이번 실행에서 설정 DB를 새로 만들었는지는 첫 실행 안내가 쓴다(`Runtime::settings_created`, [첫 실행 안내](onboarding.md) 「준비 상태와 다시 실행」).
    - 처음 값은 행이 톰스톤까지 하나도 없고 변경 기록도 없는 설정 DB에 넣는다(`SettingsStore::is_empty`). 처음 값 넣기도 쓰기 경로와 같은 검증을 지나는 한 트랜잭션이다. 만들기와 처음 값 넣기 사이에 멈추면 다음 실행이 다시 넣고, 그 실행을 설정 DB를 새로 만든 실행으로 센다.
    - 감시(아래 「다른 프로세스가 쓴 변경」)가 비교할 `data_version`은 행을 읽기 전에 잰다. 그 사이에 다른 프로세스가 커밋하면 다음 감시가 한 번 더 읽을 뿐 놓치지 않는다.
- 스키마 판이 낮으면 판을 올린다. 올리기 전에 기록 DB와 같은 규칙으로 백업한다([배포](distribution.md) 「버전과 호환」). 판 올리기는 저장된 값의 모양만 바꾸고 뜻은 바꾸지 않는다.
- 몫의 행을 모아 YAML을 읽은 것과 같은 타입(`ConfigSet`)으로 만들고, 가져오기와 같은 검증(파일 간 검증 포함)을 돌린다. 행에는 사용자가 정한 값만 있고 정하지 않은 값은 앱의 기본값이 채운다.

### 시작할 때 설정 DB를 읽지 못하면

다음은 모두 「읽지 못함」이다: 파일을 열 수 없거나 SQLite DB가 아님(깨짐), 스키마 판이 앱이 아는 것보다 새것(더 새 판 앱이 만든 DB), 판을 올리다 실패함(올리기 전 백업의 실패 포함), 행의 값을 읽을 수 없거나 검증에 실패함(내용 오류). 열린 뒤 행을 읽다 SQLite 오류가 나도 깨짐이다. 행의 JSON이 맵이 아니거나 이 판이 모르는 문서 몫이면 내용 오류다. CLI 쪽 열기에는 「옛 판」(앱이 아직 올리지 않은 DB)이 더 있다(아래 「CLI가 설정을 읽는 자리」).

- 받아쓰기를 시작하지 않는다. 단축키를 등록하지 않고, 트레이 준비 상태에 「설정을 읽지 못함」을 할 일로 세고, 설정 창을 열어 알린다(1단계는 데스크톱 알림을 쓰지 않는다, D-36). 기록 DB·모델·로그는 그대로 쓴다. 이 상태의 설정 창은 아래 화면만 보인다(받아쓰기 서비스가 없어 기록 화면 등은 열지 않는다).
- 설정 창은 사유의 종류(깨짐·더 새 판·판 올리기 실패·내용 오류)와 선택지 셋을 보인다. 내용 오류면 키 경로도 보인다(값은 싣지 않는다). 내용 오류일 때 저장된 값은 `talkloft settings export`로 꺼내 고친 뒤 「YAML 가져오기」로 넣을 수 있다(아래 「CLI가 설정을 읽는 자리」).
    - **기본값으로 초기화**: `settings.db`를 `settings.db.unreadable-YYYYMMDD-HHMMSS`(사용자 시간대)로 옮기고(`-wal`·`-shm`도 같은 이름 뒤에 붙여 옮긴다) 새 설정 DB를 기본 설정으로 만든다. 옮긴 파일은 지우지 않는다. 더 새 판 앱을 다시 설치하면 이름을 되돌려 쓸 수 있다. 같은 이름이 이미 있으면 `-2`부터 번호를 붙인다. 그 파일을 연 연결이 없어야 옮길 수 있다(Windows는 열린 파일을 옮기지 못한다). 읽지 못한 채 떠 있는 앱은 그 파일을 열어 두지 않는다.
    - **YAML 가져오기**: 파일을 고르면 먼저 검증한다(고르지 않은 몫은 그 OS 기본 설정으로 본다). 통과하면 위와 같이 옮긴 뒤 새 설정 DB를 만들고 고른 몫을 넣는다. 검증에 실패하면 아무것도 옮기지 않고 오류 위치를 보인다. 이 가져오기도 변경 기록을 남긴다(이전 값은 그 OS 기본 설정).
    - 초기화와 가져오기는 그 자리에서 새 설정 DB를 만들어 값을 넣은 뒤 앱을 다시 시작한다. 다시 시작한 실행은 이 설정 DB를 새로 만든 것으로 세지 않는다(D-36, [첫 실행 안내](onboarding.md) 「준비 상태와 다시 실행」).
    - **진단 정보 내보내기**: [로그](logging.md) 「충돌 기록과 진단 정보 내보내기」. 설정 사본 대신 읽지 못한 사유의 종류만 싣는다.
- 앱이 스스로 초기화하거나 기본값으로 받아쓰지 않는다. 사용자 설정과 다른 단축키·제공자로 받아쓰게 되기 때문이다.

### 쓰기 경로

설정을 바꾸는 길은 일곱뿐이다: 설정 화면, 첫 실행 안내, 내용 디버그 버튼, YAML 가져오기, 에이전트 제안 적용(D-17), 플레이그라운드 저장(D-69), 되돌리기. 모두 같은 쓰기 경로를 지난다. 앱이 사용자 모르게 값을 바꾸지 않는다(예: 내용 디버그 끝 시각이 지나도 값을 지우지 않는다. 지난 시각은 꺼진 것이다).

```mermaid
flowchart LR
    ui[설정 화면] --> ch
    ob[첫 실행 안내] --> ch
    dbg[내용 디버그 버튼] --> ch
    imp[YAML 가져오기] --> ch
    ag["에이전트 apply<br/>(CLI)"] --> ch
    pg["플레이그라운드 저장<br/>(설정 창)"] --> ch
    undo[되돌리기] --> ch
    ch["바꿀 것<br/>(몫별)"] --> tx["트랜잭션 시작<br/>지금 행을 다시 읽고 얹기"]
    tx --> v{"talkloft-config 검증<br/>(가져오기와 같은 함수)"}
    v -- 오류 --> err["되돌리고<br/>키 경로로 알림"]
    v -- 통과 --> w["행 쓰기 · 변경 기록<br/>커밋"]
    w --> run["실행 중 설정 교체<br/>다음 발화부터"]
```

- 바꿀 것은 몫별로 넷 중 하나다: 한 키의 값을 정하거나 지움(화면의 `hotkeys.record.keys`, 지우면 앱 기본값. `null`을 쓰는 것과 다르다, 아래 「기본 설정」), 항목 하나를 더하거나 지움(사전 화면), 몫 전체를 바꿈(가져오기의 바꾸기, 되돌리기), 항목을 자연 키로 합침(가져오기의 합치기).
    - 단축키 바인딩(`hotkeys.record`, `hotkeys.paste_last` 등)의 키나 방식만 바꿀 때(화면·첫 실행 안내의 누른 키 기록, 녹음 방식)는 `Change::SetHotkeyBinding`이 저장된 꼴에 맞춰 얹는다. 저장된 값이 맵이면 그 안의 `keys`·`mode`만 바꾼다. 문자열 줄임 꼴·`null`·없음이면 `{ keys, mode }` 맵으로 바꿔 쓰고, 줄임 꼴의 키와 `null`은 `keys`로 옮긴다(뜻은 같다). 그래서 키를 바꿔도 방식이, 방식을 바꿔도 「없음」이던 키가 기본값으로 돌아가지 않는다. 화면이 기록한 전역 단축키도 맵 꼴(`paste_last: { keys: ctrl+alt+v }`)로 저장되고 내보내진다. 이 변환은 트랜잭션 안에서 다시 읽은 값에 한다.
- 트랜잭션은 쓰기 잠금으로 시작하고(`BEGIN IMMEDIATE`, `busy_timeout` 5초), 그 안에서 지금 행을 다시 읽은 뒤 바꿀 것을 얹는다. 앱과 CLI가 같은 때 써도 한쪽 변경을 덮어 잃지 않는다.
- 검증은 바꾼 몫만이 아니라 설정 전체(파일 간 검증: 제공자 참조, 단축키 겹침 등)를 본다. 오류가 하나라도 있으면 아무것도 쓰지 않는다. 경고는 쓰고 알린다.
- 화면에서 바꾼 값의 오류는 그 칸 옆에 키 경로로 보인다. 진단 메시지 규칙(아래 「검증과 오류 위치」)은 같다.
- 가져오기·에이전트 적용·플레이그라운드 저장·되돌리기는 바꾸기 전 그 몫들의 저장된 값을 변경 기록에 남긴다(아래 「되돌리기」). 변경 기록의 출처는 `import`·`agent_apply`·`playground`·`undo`·`sync` 다. `sync` 는 사용자가 켠 동기화로 받은 다른 기기의 변경이고(D-71), 값이 실제로 바뀐 풀 한 번이 한 줄이다(바꾼 몫의 바꾸기 전 값, [동기화](sync.md) 「호스트가 할 일」). `playground` 는 설정 창 플레이그라운드의 「프로필로 저장」([플레이그라운드](playground.md) 「프로필로 저장」)이고, 저장 단추 한 번이 기록 한 줄이다(프로필과 함께 쓴 공통 지침·사전도 그 한 줄에 든다). 이 기록은 설정 되돌리기(앱의 「가져오기·내보내기」, `talkloft settings undo`)로 되돌리고 `talkloft prompt rollback` 의 대상이 아니다(그것은 `agent_apply` 만 받는다). 화면·첫 실행 안내·내용 디버그 버튼은 한 칸씩 바꾸고 그 자리에서 다시 고칠 수 있어 남기지 않는다.
- 커밋한 뒤 실행 중인 설정을 바꾼다. 제공자는 새로 만들어 `Arc`로 교체하고, 단축키는 목록이 바뀌었을 때만 다시 등록하며, 로그는 `Logging::apply_config`로 끝 시각을 반영한다. 진행 중인 발화는 시작할 때의 설정을 끝까지 쓰고, 바뀐 내용은 다음 발화부터 적용한다. 녹음·처리 중이나 단축키 칸을 기록하는 중에 바뀐 단축키 목록은 그것이 끝난 뒤 등록한다([단축키와 프로필](hotkeys-profiles.md) 「녹음 단축키 동작 방식」).

### 다른 프로세스가 쓴 변경

- CLI(`talkloft settings import`, `talkloft prompt apply` 등)가 쓴 변경은 앱이 2초마다 `PRAGMA data_version`을 읽어 알아챈다. 값이 바뀌었으면(다른 연결이 커밋했으면) 행을 다시 읽어 위와 같이 바꾼다. 앱 자신의 쓰기는 다시 읽지 않고 커밋한 값으로 바로 바꾼다. 감시는 앱이 설정을 쓰는 그 연결에서 한다. `data_version`은 같은 연결의 커밋으로는 바뀌지 않으므로, 그래야 앱 자신의 커밋으로 제공자를 다시 만들고 API 키를 다시 읽는 일이 없다.
- 다시 읽기는 한 번에 하나씩 한다. 겹치면 나중에 읽은 설정이 이긴다.
- 다시 읽은 설정이 검증에 실패하면(다른 판 실행 파일이 쓴 경우) 마지막으로 정상이던 설정을 계속 쓰고, 키 경로를 설정 창 「홈」에 보인다. 그 커밋은 읽은 것으로 쳐서 다음 감시가 같은 오류를 다시 알리지 않는다.
- 다시 읽다 설정 DB를 읽지 못하면(깨짐: SQLite 오류) 그 커밋을 읽지 않은 것으로 두고 다음 감시에서 다시 읽는다. 받아쓰기는 마지막 정상 설정으로 계속하고, 로그에는 사유의 종류만 남긴다. 깨진 채로 남으면 감시마다 다시 읽지만, 경고(`warn`)는 커밋(`data_version`)마다 처음 한 번만 남기고 같은 커밋의 다음 실패는 `debug`다. 설정 화면은 열 때마다 저장된 값을 바로 읽으므로 그 이유를 화면에 보인다.
- 설정 화면·첫 실행 안내가 지금 저장된 값을 읽는 길은 `Runtime::stored_settings`(저장된 값과, 기본값을 채워 검증한 설정)와 `Runtime::settings_changes`·`settings_change`(변경 기록)다. 쓰기 경로와 같은 연결에서 읽으므로 다른 프로세스가 방금 쓴 값도 감시를 기다리지 않고 보인다. 그래서 실행 중인 설정보다 앞설 수 있다.

### 검증과 오류 위치

- 오류 위치는 YAML이면 파일·줄·열(1부터)·키 경로(`profiles[2].match.app` 꼴), 설정 DB의 값이면 몫과 키 경로다. 의미 검증 오류는 한 번에 모두 모은다. 타입 오류는 파일마다 첫 하나만 나온다.
- 설정 DB 행의 진단도 같은 꼴로 행 순서의 색인(`profiles[2]`, `replacements[0]`)을 쓰고, 프로필 `id`·치환 `match` 같은 자연 키는 싣지 않는다. 이 판이 모르는 문서 몫 이름은 사용자 값이 아니라 그대로 싣는다.
- 가져오는 파일 중 하나라도 읽지 못하면 파일 간 검증은 건너뛴다. 다른 파일의 파일별 오류는 그대로 보고한다.
- 합치기는 파일만으로 몫별 검증(파일·줄·열)을 하고, 파일 간 검증은 합친 결과로 한다. 합친 결과의 파일 간 오류는 몫과 합친 목록의 키 경로(`profiles[5].stt.provider`)로 보이고 줄·열이 없다. 합친 목록에는 파일에 없던 항목이 섞여 파일 위치로 옮길 수 없기 때문이다.
- 진단 메시지에는 사용자 값을 옮기지 않는다. serde 오류의 큰따옴표 값과 첫 백틱 값, 평문 키 값은 가린다. 진단의 키 경로와 문구에서 키처럼 보이는 낱말(`sk-` 등의 접두사, UUID, 영숫자·`_`·`-`·`.`로 된 24자 이상에 글자·숫자가 섞인 것)도 가린다 — 맵 키(제공자 ID 등)에 붙여 넣은 키가 모르는 키 경고, 참조 오류(「제공자 `…`가 없다」), YAML 파싱 오류(같은 키 두 번)로 나가지 않게 한다. `_`·`-`·`.`로 나눈 조각이 모두 낱말처럼 보이는 ID(글자만·숫자만·4자 이하, 또는 8자 이하에 글자·숫자가 한 번만 바뀌는 조각. `openrouter-claude-sonnet-4-5-20250929`·`openrouter-qwen2.5-coder-32b-instruct`)만 가리지 않는다. 무작위 토큰은 `-` 등으로 끊겨 있어도 글자·숫자가 뒤섞인 긴 조각이 남아 가려진다.
    - 예외는 화면 단계 오류(설정 화면이 쓰기 전에 거른 것)다. 화면 단계 오류는 사용자가 방금 고른 값(키 표기·모델 ID·모드)을 함께 보인다. 고칠 수 있게 하려는 것이다. 이 값들은 내용 보호 대상이 아니고 로그에는 싣지 않는다. 쓰기 경로가 거부한 오류와 같은 타입(아래 「1단계 설정 화면」의 칸 옆 오류)으로 보인다.
    - 설정 화면은 단축키 표기를 쓰기 전에 등록 때와 같은 파서(`talkloft_platform::hotkey::parse_keys`)로 본다. 설정 검증은 입력 키 규칙(D-36)과 등록이 읽지 못할 것이 확실한 표기(키가 둘, 좌우를 붙인 `fn`, `plus`) 밖에서는 키 이름을 보지 않아(handy-keys가 읽는 이름인지), 이것이 없으면 등록할 때에야 실패한다.

## YAML 가져오기·내보내기

가져오기·내보내기의 단위는 몫이다. 파일 이름으로 몫을 안다(`config.yaml`, `profiles.yaml`, `dictionary.yaml`, `prompts/rules.md`, `prompts/styles.yaml`, `prompts/examples.yaml`). 폴더를 고르면 그 안의 이 이름 파일들을 고른 것으로 보고 다른 파일은 무시한다. 몫 파일이 하나도 없는 폴더와, 이름이 몫 파일이 아닌 파일을 직접 고른 것은 오류다.

### 가져오기

1. 읽기와 검증은 위 YAML 형식과 「검증과 오류 위치」 그대로다. 파일 간 검증은 가져오는 몫과 설정 DB의 나머지 몫을 합쳐 본다(`profiles.yaml`만 가져오면 제공자 참조는 지금 기기 설정에서 찾는다).
2. `version`이 없거나 0이거나 정수가 아니면 오류다. 낮으면 코드에서 단계별로 변환해 읽는다. 앱이 아는 것보다 새것이면 경고하고 아는 키만 읽는다.
3. 모르는 키는 경고하고 저장하지 않는다. 키처럼 보이는 모르는 키는 오류다(위 「config.yaml」 규칙).
4. `model_path`의 `~`를 홈 폴더로 펼친다. 상대 경로는 오류다.
5. 방식은 둘이다.
    - **변경**(기본): 그 몫 전체를 파일 내용으로 바꾼다. 항목 몫(프로필, 사전)은 파일에 없는 항목을 지운다(톰스톤). 문서 몫(기기 설정, 프롬프트)은 값을 통째로 갈아 끼우므로 파일에 없는 키는 앱 기본값이 된다.
    - **병합**: 프로필과 사전만. 자연 키(프로필 `id`, 치환 `match`, 용어 문자열)가 같은 항목은 파일의 것으로 바꾸고, 새 항목은 끝에 더하고, 파일에 없는 항목은 그대로 둔다. `profiles.yaml`의 목록 밖 키(`default`)는 파일에 있을 때만 바꾼다. 합치기로 다른 몫의 파일을 고르면 오류다(그 몫은 바꾸기로 따로 가져온다).
6. 쓰기 전에 미리보기를 보인다: 몫별로 더함·바뀜·지움 수와 그 항목(프로필 `id`, 치환 `match`, 용어), 기기 설정은 바뀐 키 경로. 항목이 같고 순서만 바뀐 목록은 「순서 변경됨」으로 따로 보인다(프로필 매칭 순서와 용어 우선순위가 바뀌기 때문이다). 더함·바뀜·지움 수에는 넣지 않는다. 확인하면 쓰기 경로로 한 트랜잭션에 쓴다.
7. 같은 몫의 파일을 둘 이상 고르면 오류다.

언어 팩은 사전 몫에 복사하지 않는다. 내장 팩과 파일로 가져온 팩을 읽기 전용 층으로 얹고, 고르기는 사전 몫의 `language` 키로 한다(위 「dictionary.yaml」 끝, [D-76](../../adr/d-76-language-packs.md)). 팩 파일 가져오기는 이 몫 가져오기와 다른 길(`talkloft packs import`, 설정 창 「받아쓰기 언어」)이다.

### 내보내기

- 고른 몫(기본은 전부)을 몫 파일로 쓴다. 프롬프트 사용자 층은 고른 폴더 아래 `prompts/`에 쓴다.
- 저장된 값만 쓰고 앱 기본값으로 채우지 않는다. 그래서 내보낸 파일을 그대로 가져오면 같은 설정이 된다.
- 기기 설정에서 저장되지 않은 키는 앱 기본값을 주석 줄로 함께 쓴다(`# pause_ms: 400  # 기본값`). 화면이 없는 설정을 고칠 때 키를 찾아 쓸 수 있게 하려는 것이다. 주석이라 다시 가져와도 저장되지 않는다.
- YAML 몫 파일은 맨 위에 에디터(yaml-language-server)가 JSON Schema를 찾는 줄 `# yaml-language-server: $schema=<몫>.schema.json`과 스키마 파일을 얻는 방법(`talkloft settings schema --output <내보낸 폴더>`) 한 줄을 단다. `$schema`는 몫 파일 옆의 파일을 가리키는 상대 경로이고(`prompts/styles.yaml`이면 `prompts/styles.schema.json`), 스키마 파일은 내보내기가 쓰지 않는다 — 내보낸 폴더에 `settings schema`로 따로 쓴다. 가져오기는 폴더에서 몫 파일 이름만 고르므로 스키마 파일이 같은 폴더에 있어도 무시한다. 그 아래에 「talkloft에서 내보낸 설정이고, 고친 뒤 가져오기로 넣는다」는 주석과 형식 설명 위치(이 문서)를 단다. 키 순서는 스키마 순서, 목록은 저장 순서다. 설정 DB는 주석을 갖지 않으므로, 가져온 파일의 주석과 원래 키 순서는 내보낸 파일에 없다. `prompts/rules.md`는 본문 그대로 쓰고 스키마 줄도 머리 주석도 달지 않는다(마크다운 본문 전체가 값이라 주석도 내용이 된다). 저장된 본문이 없으면 그 파일을 쓰지 않는다.
- API 키는 참조(`keychain:`·`env:`)뿐이다. 프로필 지시문, 프롬프트, 창 제목 정규식은 사용자가 고른 곳에 쓰는 사용자 파일이라 가리지 않는다(진단 정보의 설정 사본은 따로 가린다, [로그](logging.md)).
- 앱은 폴더를 고른다(몫 파일 여럿을 한 폴더에 쓰므로 파일마다 저장 대화 상자가 없다). 같은 이름 파일이 있으면 그 목록을 화면에 보이고, 사용자가 덮어쓰기를 승인한 파일만 같은 폴더의 임시 파일에 다 쓴 뒤 바꿔치기로 덮어쓴다(D-33의 방식을 폴더에 옮긴 것, D-36). 승인하지 않은 같은 이름 파일이 하나라도 있으면(목록을 보인 뒤에 생긴 파일 포함) 아무것도 쓰지 않는다. 바꿔치기는 파일마다 한다. 그래서 중간 파일에서 실패하면 앞 파일만 새 것인 폴더가 남을 수 있다.
- CLI는 같은 이름 파일이 하나라도 있으면 아무것도 쓰지 않고 거부한다. `--output` 폴더가 없으면 만든다.

### 되돌리기

- 변경 기록은 가져오기·에이전트 적용·플레이그라운드 저장·되돌리기마다 한 행이고, 바꾸기 전 그 몫들의 저장된 값을 담는다. 최근 50개를 남기고 오래된 것은 지운다.
- 설정 창 「가져오기·내보내기」에 기록 목록(시각, 종류, 바뀐 몫)을 보이고, 「되돌리기」는 그 기록의 이전 값으로 그 몫들을 바꾼다. 되돌리기도 가져오기와 같은 미리보기(몫별 더함·바뀜·지움)를 보이고 확인을 받는다. 화면에서 바꾼 값은 기록을 남기지 않으므로, 그 기록 뒤에 화면에서 바꾼 같은 몫의 값도 함께 되돌아간다. 미리보기가 그것을 보인다. 쓰기 경로를 지나므로, 그 사이 다른 몫이 바뀌어 검증에 실패하면 되돌리지 않고 오류를 보인다. 되돌리기도 기록에 남아 다시 되돌릴 수 있다.

### 에이전트 제안 (D-17)

에이전트의 `propose → 확인 → apply`([플레이그라운드](playground.md) 「안전장치」)에서 `apply`는 이 쓰기 경로로 쓰고 변경 기록(출처 `agent_apply`)을 남긴다. `talkloft prompt rollback`은 그 기록을 되돌린다(`settings undo`와 같은 되돌리기, 대상은 `agent_apply` 기록뿐).

- 바꿀 것은 쓰기 잠금을 잡고 다시 읽은 저장된 값으로 만든다(runtime `settings::write_agent_apply`). 제안이 바꾸는 몫들의 저장된 값이 제안 때와 다르면(해시) 아무것도 쓰지 않고 거부한다 — 미리보기가 보지 않은 값 위에 얹지 않기 위해서다. 같으면 그 값에 변경안을 다시 얹어 몫 전체를 바꾼다(`Change::ReplaceParts`). 다시 얹어 바뀌는 몫이 제안 때와 다르면 해시가 같아도 거부한다(제안 때 건너뛴 항목의 몫이 그사이 달라졌다). 변경 기록의 몫은 값이 바뀐 사용자 층 몫이고, `write_agent_apply`는 돌려준 몫이나 바꿀 것이 사용자 층 밖(`config`)이면 거부한다(변경안 문법과 겹 방어).
- 변경안·제안·이력·팩의 규칙은 [플레이그라운드](playground.md) 「CLI」의 변경안 절에 있다.

## CLI가 설정을 읽는 자리

| 명령 | 읽는 설정 | 설정 DB가 없을 때 |
| --- | --- | --- |
| 모든 명령의 로그 초기화 | 설정 DB의 `logging` | 기본값 |
| `talkloft eval` | 설정 DB. `--config-dir <폴더>`면 그 폴더의 몫 파일을 가져오기와 같은 읽기·검증으로 읽고 DB에는 넣지 않는다(없는 몫은 그 OS 기본 설정) | 그 OS 기본 설정으로 돌고 경고한다 |
| `talkloft diagnostics export` | 설정 DB → `system.txt`의 STT 줄과 zip의 설정 사본 | 설정 사본 대신 「없음」 |
| `talkloft models download` | `models.mirrors` | 대체 주소 없음 |
| `talkloft traces` | 읽지 않는다(기록 DB만) | - |
| `talkloft prompt show [--profile id] [--layers] [--pack <id·파일> [--mixed <코드,…>]] [--data-dir <폴더>] [--json]` | 설정 DB(읽기 전용). `--pack` 은 그 팩을 가져오지 않고 이 조립에만 주 언어 팩으로 쓴다(D-76) | 오류 |
| `talkloft packs list`·`show <id·파일>`·`check <파일…> [--license <SPDX>]`·`test <파일…>`·`schema [--output <파일>]` | 읽지 않는다(앱 내장 팩과 준 팩 파일만, [언어 팩](language-packs.md) 「CLI」) | 그대로 돈다 |
| `talkloft replay`·`compare [--data-dir <폴더>]` | 설정 DB와 기록 DB(둘 다 읽기 전용)에 변형을 얹는다. 둘 다 쓰지 않고 결과는 `playground/runs/`에 남긴다([플레이그라운드](playground.md) 「CLI」) | 오류(다른 설정으로 돌면 앱과 다른 결과가 된다) |
| `talkloft settings export --output <폴더> [--only <몫,...>] [--db <파일>] [--json]` | 설정 DB(`--db`면 그 파일) | 오류 |
| `talkloft settings schema --output <폴더> [--json]` | 읽지 않는다(스키마는 설정 타입에서 만든다. `--data-dir`도 보지 않는다). 몫 파일 자리마다 `<몫>.schema.json`을 쓰고, 같은 이름 파일이 하나라도 있으면 `settings export`처럼 아무것도 쓰지 않는다 | 그대로 돈다 |
| `talkloft settings import <경로...> [--merge] [--yes] [--json]` | 설정 DB에 쓴다. `--yes` 없이는 미리보기만 보이고 쓰지 않는다 | 오류(설정 DB는 앱이 만든다) |
| `talkloft settings history [--json]` / `undo <기록 ID> [--yes]` | 변경 기록과 되돌리기. `undo`도 `--yes` 없이는 무엇이 바뀌는지만 보인다 | 오류 |
| `talkloft prompt propose`·`import`, `examples add`, `dict add [--data-dir <폴더>]` | 설정 DB(읽기 전용)에 변경안을 얹어 검증하고 회귀 확인을 돌린다. 설정 DB에 쓰지 않고, 제안은 기록 DB의 `prompt_proposal`에 남긴다([플레이그라운드](playground.md) 「CLI」) | 오류 |
| `talkloft prompt apply <제안 ID> [--force]` | 설정 DB에 쓴다(아래 「에이전트 제안」) | 오류 |
| `talkloft prompt history` / `rollback <기록 ID> [--yes]` | 변경 기록(사용자 층 몫만)과 되돌리기. `rollback`은 `agent_apply` 기록만, `--yes` 없이는 미리보기 | 오류 |
| `talkloft prompt export --output <파일>` | 설정 DB(읽기 전용)의 사용자 층을 프롬프트 팩 하나로 쓴다. 같은 이름 파일이 있으면 쓰지 않는다 | 오류 |

- `--only`는 몫 이름(`config`·`profiles`·`dictionary`·`prompt_rules`·`prompt_styles`·`prompt_examples`)을 쉼표로 준다. `settings import`·`undo`와 `prompt propose`·`apply`·`rollback --yes`는 이 기기 ID를 데이터 폴더의 `device_id` 파일에서 읽는다(없으면 오류). `settings import`·`undo`의 미리보기는 몫별 수와 「순서 변경됨」을 함께 보인다(`--json`이면 `preview[].reordered`와 목록마다 `reordered`).
- 설정 DB를 읽지 못하면(「시작할 때 설정 DB를 읽지 못하면」의 사유) 로그 초기화는 기본값을 쓰고, `eval`·`diagnostics export`·`models download`는 「설정 DB가 없을 때」와 같게 하되 사유의 종류를 알린다. `settings import`·`undo`는 거부한다. `settings history`는 값을 해석하지 않으므로 내용 오류인 설정 DB에서도 보인다.
- `talkloft settings export`는 스키마 판이 같으면 검증에 실패한 설정 DB도 저장된 값 그대로 내보낸다(복구용. 경고와 오류 키 경로를 함께 보인다). `--db <파일>`로 초기화가 옮겨 둔 `settings.db.unreadable-*`에서도 내보낼 수 있다.
- 설정 DB의 위치는 데이터 폴더를 따른다. 데이터 폴더가 정해지지 않은 OS에서는 `--data-dir`로 준다. `diagnostics export`의 `--config-dir` 인자는 걷는다.
- CLI는 설정 DB를 만들지 않고 스키마 판을 올리지 않는다. 판이 그 실행 파일과 다르면 열지 않는다. 더 새 판이면 실행 파일을, 옛 판이면 앱을 한 번 실행해 올리라고 알린다([저장소](storage.md) 「운영」과 같다). 그래서 CLI의 읽지 못함 사유에는 「옛 판」이 더 있다.
- 앱이 켜져 있어도 CLI가 같은 설정 DB를 읽고 쓴다(WAL). 읽기는 한 읽기 트랜잭션 안에서 모든 행을 읽어 도중의 쓰기와 섞이지 않게 한다. CLI의 쓰기는 앱이 2초 안에 알아채 다음 발화부터 반영한다(위 「다른 프로세스가 쓴 변경」).
- `--json` 출력 규칙은 다른 명령과 같다(규칙 13).

## 설정 창의 틀

[D-68](../../adr/d-68-desktop-ui-redesign.md). 아래 절들의 칸이 놓이는 틀이다. 칸·쓰는 키·저장 규칙은 각 절이 정하고, 이 절은 자리와 조작만 정한다.

| 내비 묶음 | 화면 | 탭 |
| --- | --- | --- |
| 홈 | 홈(상태 카드, 오늘 요약, 최근 기록, 바로가기) | |
| 받아쓰기 | 기본 설정 | 입력 · 음성 인식 · 정리 |
| 받아쓰기 | 프로필 | 대상 · 받아쓰기 · 정리 · 출력 |
| 받아쓰기 | 사전 | |
| 받아쓰기 | 플레이그라운드([D-69](../../adr/d-69-desktop-playground.md), [플레이그라운드](playground.md) 「데스크톱 화면」) | |
| 활동 | 기록 | |
| 활동 | 통계 | |
| 관리 | API 키, 동기화([D-71](../../adr/d-71-self-hosted-sync.md)), 릴레이([D-74](../../adr/d-74-model-relay-and-integrated-pipeline.md), [모델 릴레이와 통합 처리](relay.md) 「데스크톱 화면(작업 E)」), 가져오기·내보내기, 문제 해결, 정보(앱 판과 라이선스 고지, [배포](distribution.md) 「라이선스 고지」) | |

- 내비는 위 네 묶음이고 묶음 제목과 항목마다 SVG 아이콘을 둔다. 내비 아래에 준비 상태와 녹음 단축키를 늘 보인다. 기록 항목 옆 숫자는 「주의 필요」 발화 수다([저장소](storage.md) 「수정을 어떻게 수집하나」).
- 설정 도우미(첫 실행 안내)는 내비에 없다. 홈의 상태 카드·바로가기와 준비 상태 할 일에서 연다([첫 실행 안내](onboarding.md) 「준비 상태와 다시 실행」).
- 칸은 묶음 카드 안에 라벨 왼쪽·값 오른쪽으로 놓는다. 폼 화면의 폭은 640px, 대시보드(통계·기록)와 플레이그라운드는 창 폭이다.
- 2~3개 선택은 분할 버튼이다.
- 「기본값」 배지는 두지 않는다. 칸의 값이 설정 DB에 사용자 값으로 있으면(화면 값의 `origin` 이 `stored`) 되돌리기 아이콘을 보인다(D-101). 되돌리기 아이콘이 이 문서에서 「기본값으로」라 부르는 쓰기(키 지우기)다. 내장 기본값이 없는 칸(「API 모델」의 「기본 모델로 초기화」처럼 값을 써 넣는 칸)은 그 칸의 규칙을 따르고 이 아이콘을 붙이지 않는다.
- 저장은 한 가지다: 고르면 즉시, 글칸은 `Enter`·칸을 떠날 때. 값을 바꿨을 때만 쓴다. 저장되면 칸 옆에 「저장됨」을 1.5초 보이고, 오류는 칸 아래에 고정한다. API 키 넣기만 칸을 떠날 때 저장하지 않고 단추로 넣는다(비밀 값). 플레이그라운드의 칸은 실험 값이라 이 저장 방식을 따르지 않는다([플레이그라운드](playground.md) 「데스크톱 화면」).
- 설정 반영 알림(`config-reloaded`)은 창 아래 토스트로 보인다. 창 안에서 저장한 것은 칸 옆에만 보이고 토스트는 창 밖(CLI·다른 프로세스)에서 온 변경만 알린다(`ConfigReloaded` 의 `source`). 진단 줄이 있는 알림(적용하지 못함·경고)은 닫을 때까지 남고, 깨끗한 성공만 4초 뒤 사라진다(D-68 「오류일 때만 고정」을 사람이 읽어야 할 진단을 놓치지 않는다는 뜻으로 읽은 것이다).
- 문구: 라벨·단추로 뜻이 서면 설명을 두지 않는다. 두면 한 문장이다. 파일·설정 키 이름, 괄호 덧말, 내부 동작의 순서, 설계 용어(「약한 조각」「사용자 층」「폴백」처럼 설계 문서에만 쓰는 낱말)는 화면 문구에 넣지 않는다. 구현 용어(`keychain:이름`, GGUF, `talkloft settings`)가 보여야 하면 「자세히」나 마우스 올림 아래에 둔다. 예외는 사용자가 그 값을 직접 적어야 하는 경우(설정 키 구문 `api_key: keychain:이름`, CLI 명령)이고, 그때는 기본 문구에 둔다. 데이터가 기기 밖으로 가는 것, 되돌릴 수 없는 동작의 경고, 사용자가 할 일(어느 화면에서 무엇을 하는지, 예: 「내보내 고친 뒤 가져온다」)은 줄여도 남긴다. 라벨에 붙는 경고·설명은 라벨 안 괄호에 두지 않고 그 줄의 힌트로 둔다. 자세한 설명은 [사용자 매뉴얼](../../manual/README.md)에 둔다. 녹음 알약·알림·미리보기 패널([플로팅 UI](floating-ui.md))도 이 규칙을 따른다. 어기면 화면이 말한 것을 다시 말하는 글에 할 일과 경고가 묻혀 사람이 읽지 않게 된다.
- 되돌릴 수 없는 동작은 확인 창 하나로 묻는다([D-101](../../adr/d-101-desktop-develma-ui-and-wording.md)): 묻는 말이 제목이고, 사라지는 것이 설명이며, 빨간 동작 버튼과 「취소」를 둔다. 열리면 포커스는 「취소」에 가고 `Esc` 는 취소다(`settings/uikit.tsx` 의 `Ask`·`ConfirmButton`). 대상은 보안 저장소의 API 키 지우기, 프로필 지우기, 플레이그라운드의 실험 값 버리기, 동기화 기기 해제, 서버의 복구본을 덮는 복구 암호문구 바꾸기, 동기화·릴레이 연결 끊기, 동기화 키 바꾸기다. 변경 기록으로 되돌릴 수 있거나 원래 것을 옮겨 남기는 동작(설정을 읽지 못한 화면의 「기본값으로 초기화」, 「설정 도우미 다시 실행」)에는 붙이지 않는다.
- 아이콘은 SVG 한 벌이다. 글자 아이콘과 프로필 이모지를 아이콘 자리에 쓰지 않는다. 색 토큰·대비 기준·다크 모드·시스템 글꼴은 [저장소와 크레이트 구조](workspace.md) 「데스크톱 UI」의 것을 그대로 쓴다.

## 1단계 설정 화면

| 화면·탭 | 항목 | 쓰는 키 |
| --- | --- | --- |
| 기본 설정 · 입력 | 녹음 단축키(누른 키를 기록, 동작 방식), 전역 단축키(`cancel`, `preview_once`, `finish_recording`, `paste_last`, `retry_last`, `fix_last`), 「선택 텍스트 수정」(`edit_selection`, 기본값 없음, D-68), 「미리보기 패널」 묶음의 「전체 내용 수정」·「선택영역 수정」·「다시 녹음」(`panel_edit_all`·`panel_edit_selection`·`panel_respeak`, D-92) | `hotkeys.*` |
| 기본 설정 · 입력 | 입력 장치(목록에서 고르기, 기본 장치)와 음량 막대 | `audio.input_device` |
| 기본 설정 · 입력 | 녹음 중 미디어(그대로 두기·일시 정지·볼륨 낮추기) — [단축키와 프로필](hotkeys-profiles.md) 「녹음 중 미디어」. macOS 가 아니면 보이지 않는다(D-89) | `audio.media_during_recording` |
| 기본 설정 · 입력 | 받아쓰기 언어(주 언어 팩), 섞어 쓰는 언어, 언어 자동 감지 — [언어 팩](language-packs.md) 「설정 창」 | 사전 몫 `language.primary`·`language.mixed`, `stt.language`(자동 감지 `null`, 끄면 지움) |
| 홈 · 화면 | 화면 언어(시스템 언어, 한국어, English, D-70) | `ui.language` |
| 기본 설정 · 음성 인식 | STT 모델: 카탈로그 모델 고르기, 또는 GGUF 파일 고르기(절대 경로) | `stt.providers.<stt.default>.model`·`model_path`(하나를 쓰면 다른 하나는 지운다) |
| 사전 | 용어 목록 더하기·지우기 | 사전 `vocabulary` |
| 사전 | 치환 규칙 더하기·고치기·지우기(`match`, `to`, 정규식 여부, 조사 살리기) | 사전 `replacements` |
| 문제 해결 | 내용 디버그 켜기(1시간, 24시간)·끄기, 진단 정보 내보내기 | `logging.content_debug_until` |

- 칸을 바꾸면 그 값 하나를 쓰기 경로로 저장한다. 검증 오류면 칸 옆에 보이고 저장하지 않는다.
- 칸 옆 오류는 몫·키 경로·이유로 나뉜 한 타입(`FieldError`)이고 첫 실행 안내도 같이 쓴다. 저장하지 않은 까닭인 오류만 싣고 경고는 싣지 않는다. 화면은 「키 경로: 이유」 한 줄로 보이고, 기기 설정이 아닌 몫(가져오기·되돌리기 확인에서 온 오류)이면 앞에 몫 이름을 붙인다.
- 단축키 칸의 누른 키 기록은 첫 실행 안내와 같은 기록기다([첫 실행 안내](onboarding.md) 「단축키 연습」). 화면에 칸이 있는 늘 등록되는 단축키(녹음, `paste_last`·`retry_last`·`fix_last`·`edit_selection`)는 수정 키 없는 입력 키와 Shift만 붙인 입력 키를 저장하기 전에 거른다(판정은 `talkloft_config::hotkey::typing_key_refusal`이고 화면은 `talkloft_platform::hotkey::record_key_refusal`로 부른다, [단축키와 프로필](hotkeys-profiles.md) 「녹음 단축키 동작 방식」, D-36). 프로필 단축키는 프로필 화면 「대상」 탭의 칸이 같은 판정으로 거르고, 가져오기 등 화면 밖에서 온 값은 쓰기 경로의 설정 검증이 같은 판정으로 거부한다. `edit_selection` 칸은 키만 고르고 동작 방식은 저장된 값(없으면 hybrid)을 그대로 둔다(아래 「쓰기 경로」의 `Change::SetHotkeyBinding`). 단축키 칸은 키캡을 누르면 기록을 시작한다.
    - 키가 있으면 키캡 오른쪽에 제거 단추(✕)를 둔다([D-92](../../adr/d-92-preview-editor-voice-edits.md)). 누르면 바로 「없음」(`null`)을 저장하고 포커스를 키캡으로 옮긴다. 단추의 이름에 어느 단축키인지 넣는다(「<줄 이름> 단축키 제거」, 프로필은 「<프로필 이름> 전용 단축키 제거」). 기록 중에는 숨긴다. 녹음 단축키에는 두지 않는다(받아쓰기를 못 하게 된다. 필요하면 가져오기로 넣는다).
    - 수정 키 없는 `Delete` 도 다른 키처럼 기록한다. 쓸 수 없는 칸이면 저장할 때 거부한다.
    - 기록 중에 온 키와 누르고 있는 키의 반복은 키캡 단추를 누르지 않는다. 그래서 `Enter`·`Space` 를 기록해도 「취소」가 눌리지 않고, 키보드로는 `Esc` 로 그만둔다.
    - `cancel`·`preview_once`·`finish_recording` 칸은 단독 입력 키를 받는다. 이번 저장으로 `preview_once`·`finish_recording` 과 새로 겹치면 어느 쪽을 저장하든 「<상대 이름>에서 이미 쓰는 키예요」로 거부하고 아무것도 쓰지 않는다. 이미 겹쳐 쓰지 않는 두 키의 줄은 키를 그대로 보이고 아래에 「…와 같은 키라서 지금은 쓰지 않아요」를 적는다([단축키와 프로필](hotkeys-profiles.md) 「녹음 단축키 동작 방식」).
    - 「미리보기 패널」 칸도 새로 생기는 겹침을 같은 방법으로 거부하고, 진 키의 줄에 까닭을 적는다. 받지 않는 키는 `panel_key_refusal` 의 까닭으로 거부한다.
- 녹음 방식은 네 가지(`hybrid`·`push_to_talk`·`toggle`·`double_tap`, [단축키와 프로필](hotkeys-profiles.md) 「녹음 단축키 동작 방식」) 모두 고른다. 꼴은 D-68 이 남긴 둘(4칸 분할 버튼, 2칸 + 「자세히」) 중 4칸 분할 버튼이다. 2칸 + 「자세히」는 기본값 hybrid 를 「자세히」 뒤에 숨기는데, D-68 이 넷을 남긴 까닭이 「두 칸이면 기본값을 화면에서 고를 수 없다」였다. 고른 방식의 설명은 라벨 아래 한 줄이다.
- 입력 장치의 「시스템 기본 장치」는 `audio.input_device: default`를 쓴다(첫 실행 안내 3단계도 같다). 「기본값으로」는 키를 지운다.
- 음량 막대는 고른 장치가 실제로 들리는지 보인다. 마이크는 입력 탭이 보이고 설정 창에 포커스가 있는 동안만 열고, 녹음을 시작하면 닫는다. 첫 실행 안내 3단계의 음량 확인과 같은 명령(`start_level_preview`·`stop_level_preview`)이다(D-68).
- STT 모델은 카드 행이다(D-68): 이름, 크기, 한 줄 설명, 언어 칩(한·영 / 영어만, 카탈로그의 `korean_and_english`), 지금 기본 STT 제공자가 쓰는 모델이면 「사용 중」 표시, 아니면 받음·받기 버튼을 같은 자리에 둔다. 한 줄 설명은 카탈로그 `recommended` 로 고른다(기본 → 「가장 정확함」, 저사양 → 「저사양 기기용」, 없으면 두지 않음). 받기는 그 모델을 받아 검증한 뒤 `stt.default` 제공자의 모델로 쓴다([D-86](../../adr/d-86-download-then-switch-model.md)).
- 카탈로그 모델을 고를 때 지금 `quant`가 그 모델에 없으면 저장하지 않고 칸 옆에 알린다. 양자화는 앱이 바꾸지 않는다(바꾸려면 내보내 고친 뒤 가져온다).
- 받아쓰기 언어 칸은 이 기기의 언어 팩(내장·가져온 팩) 중 하나를 고르고, 섞어 쓰는 언어와 언어 자동 감지 칸이 그 아래에 있다(D-76 작업 C, [언어 팩](language-packs.md) 「설정 창」). 가져오기로 넣은 `stt.language` 코드(`ko` 등)는 「고정돼 있어요」 안내로 보이고 되돌리면 지운다. 프로필 화면의 STT 언어 칸(`ScreenEdit` 가 아닌 프로필 칸)은 그대로다.
- 화면 언어 칸은 홈 아래쪽 「화면」 묶음에 둔다(받아쓰기 언어 칸과 붙어 있으면 둘을 헷갈린다, D-70). 「시스템 언어」는 키를 지우고(`system` 은 저장된 값이 없는 상태다), 한국어·English 는 `ko`·`en` 을 쓴다. 언어 이름은 그 언어로 쓴다. 저장하면 다시 시작하지 않고 바뀐다([저장소와 크레이트 구조](workspace.md) 「화면 언어」).
- 치환 규칙의 기본값(`regex: false`, `particles: true`)은 저장하지 않는다. 같은 `match`로 다시 더하면 그 자리에서 바꾼다.
- 사전 화면(D-68): 용어는 개수를 붙인 칩 목록과 입력 칸 하나(`Enter` 로 더함)다. 치환 규칙은 머리에 개수와 「규칙 검색」 검색(화면 안 거르기)을 두고, 더하기는 목록 맨 위 첫 행이다(찾을 말 → 바꿀 말 → `Enter`). 방식은 기본값과 다른 것만 칩으로 보인다(「정규식」, 「조사 유지 안 함」). 행 끝에 최근 30일 적용 횟수를 보이고 0회는 흐리게 한다(셈은 [통계](stats-dashboard.md) 「지표」의 사전 지표와 같은 판정). 지우기는 행에 마우스를 올리거나 포커스할 때 아이콘으로 보인다. 행을 누르면 그 자리에서 고치는 칸과 「정규식」·「조사 유지」 스위치가 열리고, 찾을 말을 바꿔도 규칙의 자리(순서)는 그대로다. 쓰기는 `Change::EditReplacement` 다: 고치던 규칙이 그 사이 지워졌으면 다시 더하지 않고, 다른 규칙이 이미 쓰는 찾을 말이면 합치지 않고 칸 아래에 알린다. 설정 DB 의 행은 `match` 가 키라 찾을 말을 바꾸면 새 행이 이웃 사이 `position` 을 받고(순서 그대로, 이웃 행은 고치지 않는다), 지운 뒤 다시 더한 규칙은 끝에 붙는다. 적용 횟수는 맞은 때의 `match` 로 세므로 찾을 말을 바꾼 규칙은 새 찾을 말로 맞은 것부터 센다. 「최근 30일」은 통계 화면 「30일」과 같은 범위(오늘을 포함한 달력 30일, 로컬 시각)다.
- API 키 입력은 LLM 제공자와 `stt.remote` 제공자, 원격을 쓰는 프로필이 가리키는 원격 제공자(프로필 `stt.remote`, D-73)가 참조하는 이름만 보인다. `keychain:`은 넣기·지우기, `env:`는 상태만 보인다. 키 줄의 주 줄에는 그 키를 쓰는 제공자 이름(여럿이면 쉼표로 잇는다)과 상태를 보이고, 참조(`keychain:<이름>`·`env:<변수>`)는 그 줄의 「자세히」 아래에 둔다(위 절의 구현 용어 규칙, D-68). 「API 키」 화면과 「기본 설정」의 정리·음성 인식 탭의 키 줄이 같은 줄이다. 키 상태는 있음·없음·읽지 못함 셋이다. 보안 저장소가 잠겼거나 접근을 거부해 읽지 못하면(`env:` 값이 UTF-8이 아닐 때도) 「없음」과 나눠 보이고 그 이유(참조 이름과 OS 사유, 키 값은 싣지 않는다)를 칸 옆에 둔다. 「삭제」는 있음일 때만 보이고, 읽지 못함이어도 넣기(덮어쓰기)는 둔다. 설정 화면 값을 만들 때는 보안 저장소를 읽지 않는다. 키 상태는 API 키 화면을 열 때, 다른 곳에서 설정이 바뀐 뒤, 키를 넣고 지운 뒤에 따로 읽는다(넣기·지우기 명령이 도는 동안 온 설정 바뀜 알림으로는 다시 읽지 않는다 — 명령 결과가 이미 다시 읽은 값이다). 칸 저장 뒤 구성을 다시 만들 때는 `llm.chain`과 원격을 쓰는 경로가 가리키는 원격(프로필 `stt.remote`, 없으면 `stt.remote`)이 참조하는 키를 runtime이 읽는다. 키를 넣거나 지운 뒤에는 설정 값이 그대로라 쓰기 경로를 지나지 않고 runtime이 키를 다시 읽는다(`Runtime::reload`).
- API 키 입력(보안 저장소 저장)과 「가져오기·내보내기」(가져오기, 내보내기, 변경 기록과 되돌리기)를 함께 둔다.
- 화면에 없는 설정을 가리키는 안내는 그 칸을 쓰는 탭 안에 둔다.
- 화면이 없는 설정(아래 「정리 방식」 칸 밖의 LLM 제공자·체인, 아래 「음성 인식(STT) 방식」 칸 밖의 원격 STT 필드(`timeout_ms`·`vocabulary`), 프롬프트, 아래 「프로필」 칸 밖의 프로필 필드, VAD, 기록, 선택 텍스트, 통계의 단가(`stats.prices`) 등)은 내보내 고친 뒤 가져온다.

## 설정 화면: 통계의 타이핑 속도

[D-18](../../adr/d-18-stats-dashboard.md). `stats.typing_cpm`은 설정 창 「통계」 탭의 「절약한 시간」 카드 정보 단추 안의 「내 타이핑 속도」 칸에서 바꾼다(기본 설정이 아니라 그 값을 쓰는 화면에 둔다, D-68). 칸마다 쓰기 경로로 저장하는 것은 위 절과 같다: 값을 바꿨을 때만 저장하고(손대지 않고 포커스를 옮기면 쓰지 않는다), 1 이상의 정수만 저장하고(0·정수 아님은 칸 옆에 알린다), 내장 기본값과 같은 값으로 바꾸면 키를 지운다(「기본 설정」 — 기본값을 사용자 값으로 굳히지 않는다). 「기본값으로」도 키를 지운다. 저장한 적이 없으면(기본값) 카드에 「타이핑 속도 측정」 링크가 뜬다. 단가(`stats.prices`)는 칸이 없다 — 가격이 자주 바뀌어 사용자가 내보내 고친 뒤 가져온다([통계](stats-dashboard.md) 「화면」).

## 설정 화면: 정리 방식(LLM)

[D-48](../../adr/d-48-llm-settings-screen.md). 로드맵 3단계의 기능 부분([D-47](../../adr/d-47-feature-first-roadmap.md) 순서 1)에서 설정 화면에 더한다. 칸은 기본 설정의 「정리」 탭에 있다(D-68). 칸마다 쓰기 경로로 저장하는 것은 위 절과 같다.

| 칸 | 하는 일 | 쓰는 키 |
| --- | --- | --- |
| 방식 | 「API 우선, 실패하면 로컬」·「로컬만」·「API만」·「LLM 사용 안 함」 중 하나 | `llm.chain`(각각 `[anthropic-fast, local]`·`[local]`·`[anthropic-fast]`·`[]`) |
| API 모델 | 모델 이름 글칸. 비우면 저장하지 않는다. 「기본 모델로 초기화」는 `claude-haiku-5-5`(D-07)를 값으로 써 넣는다. LLM 제공자 정의에는 내장 기본값이 없어(아래 「기본 설정」) 키를 지우면 필수 필드가 빠져 저장되지 않기 때문이다. 앱 판이 기본 모델을 바꿔도 따라가지 않는다 | `llm.providers.anthropic-fast.model` |
| API 키 | 위 절의 API 키 입력과 같은 칸(`keychain:anthropic`) | 보안 저장소 |
| 자체 서버 주소 | 글칸과 「검색」. 이 기기의 서버(Ollama·LM Studio)나 내 서버(같은 망·사설망의 GPU 서버)의 주소 | `llm.providers.local.base_url` |
| 자체 서버 모델 | 서버가 알려 준 모델 목록에서 고르기. 목록을 못 받으면 글칸 | `llm.providers.local.model` |
| 릴레이 주소 쓰기 | 단추(D-74 게이트웨이). 「릴레이」 화면에서 연결해 쓰는 릴레이(`pipeline.relay`)가 있고 자체 서버 주소가 그 게이트웨이가 아닐 때만 보인다. 이미 주소가 있으면 무엇을 덮는지 보이고 한 번 더 받는다. `local` 이 `openai_compatible` 이 아니면 제공자를 통째로 게이트웨이로 쓴다. 한 쓰기에서 주소를 릴레이 주소 + `/v1`, 키를 `keychain:relay-<id>` 로 바꾼다(모델·체인은 그대로, `local` 이 없으면 `openai_compatible`·모델 `relay` 로 만든다). 게이트웨이를 쓰는 동안 칸 아래에 「준비 운전을 보내지 않는다」(D-74 「대가」)를 보인다. 쓰는 릴레이가 없으면 `no_relay` | `llm.providers.local.base_url`·`api_key` |

- 저장된 `llm.chain`이 위 넷과 다르면 방식 칸은 「사용자 지정」을 보이고, 고르기 전까지 바꾸지 않는다. 방식에 따라 쓰지 않는 칸(「API만」의 로컬 칸 등)은 숨기지 않고 흐리게 둔다(값은 남는다).
- 화면의 방식 이름 「로컬」은 이 제공자(`local`)를 가리킨다. 주소가 원격이어도 같은 칸이다(D-55). 원격 주소는 글칸에 직접 넣는다(`http://100.x.y.z:11434/v1`).
- 「검색」은 누를 때만 `http://localhost:11434/v1`(Ollama)과 `http://localhost:1234/v1`(LM Studio)에 `GET /models`를 보낸다(규칙 11, 사용자가 시킨 일). 다른 기기는 찾지 않는다. 응답한 서버를 고르면 주소를 저장하고 그 서버의 모델 목록을 보인다. 둘 다 응답하지 않으면 칸 옆에 「로컬 서버를 찾지 못했다」와 설치 안내 링크(첫 실행 안내와 같다)를 둔다. 주소 칸을 저장한 뒤와, 방식이 로컬을 쓸 때(「API 먼저」·「로컬만」) 기본 설정의 「정리」 탭을 열면(저장된 주소가 있으면) 그 주소에 `GET /models`를 한 번 보낸다. 한 주소의 시간 제한은 2초다.
- 모델 목록의 항목은 서버가 주는 ID 그대로다. 임베딩 모델 등 정리에 쓸 수 없는 것도 섞여 나오며 거르지 않는다.
- 방식이 로컬을 쓰고(「API 먼저」·「로컬만」) 자체 서버 주소가 없거나 루프백(`localhost`·루프백 IP)이고 macOS 기기 메모리가 24GB 미만이면 칸 아래에 「메모리가 권장 사양(24GB)보다 작아 다른 앱이 느려질 수 있다」를 보인다([D-46](../../adr/d-46-hardware-spec.md)). 고르는 것은 막지 않는다.
- 방식이 API를 쓰면 「받아쓴 텍스트가 Anthropic으로 전송된다」를 칸 아래에 보인다(첫 실행 안내 1단계와 같은 표현). 방식이 로컬을 쓰고 자체 서버 주소가 루프백이 아니면 「받아쓴 텍스트가 <호스트>로 전송된다」를 보인다(호스트는 주소의 호스트 부분, D-55). 판정은 `OpenAiCompatibleLlm`의 `text_leaves_device`와 같다.
- 자기 체인을 가진 프로필(`profiles.*.llm.chain`)은 이 칸을 따르지 않는다. 칸 아래에 그 프로필 이름과 체인을 보인다(기본 `ai_coding`: `[local]`). `llm.enabled: false`인 프로필도 이름과 「정리 안 함」으로 보인다.
- 다른 필드(`timeout_ms`·`budget_ms`·`edit_timeout_ms`·`edit_budget_ms`·`effort`·`reasoning_effort`, 다른 제공자)는 화면에 없다. 가져오기로 고친다.

## 설정 화면: 음성 인식(STT) 방식

[D-55](../../adr/d-55-remote-stt-and-stt-chain.md). 체인 편집기가 아니라 방식 셋 중 하나를 고르는 칸이다(D-48과 같은 까닭). 칸은 기본 설정의 「음성 인식」 탭에 STT 모델 칸과 함께 있다(D-68). 칸마다 쓰기 경로로 저장하는 것은 위 절들과 같다.

| 칸 | 하는 일 | 쓰는 키 |
| --- | --- | --- |
| 기본 방식 | 「이 기기만」·「원격 우선, 실패하면 이 기기」·「원격만」. 프로필이 덮어쓰지 않을 때의 방식 | `stt.mode`(「이 기기만」은 키를 지운다, 나머지는 `remote_first`·`remote_only`) |
| 원격 종류 | 「내 서버(OpenAI 전사 형식)」·「Deepgram」·「ElevenLabs」(D-73). 「원격 음성 인식」 묶음의 맨 위 | `stt.remote`(아래 규칙) |
| 원격 서버 주소 | 글칸. 버전 경로까지(`http://100.64.0.10:8080/v1`) | `stt.providers.<stt.remote>.base_url` |
| 원격 모델 | 글칸. 서버의 모델 이름(whisper.cpp 서버는 무시하지만 비울 수 없다) | `stt.providers.<stt.remote>.model` |
| 인증 키 | 「키 사용」 켜기·끄기. 켜면 API 키 화면에 `remote-stt` 칸이 생긴다 | `stt.providers.<stt.remote>.api_key`(`keychain:remote-stt` 또는 지움) |
| 클라우드 모델 | (Deepgram·ElevenLabs) 글칸. 비우면 기본 모델 | `stt.providers.<stt.remote>.model`(비우면 지움) |
| 클라우드 키 | (Deepgram·ElevenLabs) API 키 줄(키 화면과 같은 줄, 이름 `deepgram`·`elevenlabs`) | `stt.providers.<stt.remote>.api_key`(`keychain:deepgram`·`keychain:elevenlabs`) |
| 무보존 모드 | (ElevenLabs) 켜기·끄기, 「기업 요금제만」 | `stt.providers.<stt.remote>.zero_retention`(끄면 지움) |
| 릴레이 주소 쓰기 | (내 서버) 단추(D-74 게이트웨이). 쓰는 릴레이(`pipeline.relay`)가 있을 때만 보이고, 주소가 이미 그 게이트웨이면 「쓰고 있다」를 보인다. 다른 주소가 있으면 무엇을 덮는지 보이고 한 번 더 받는다. 한 쓰기에서 `stt.remote` 제공자의 주소를 릴레이 주소 + `/v1`, 키를 `keychain:relay-<id>` 로 바꾼다(모델은 그대로). 「내 서버」가 없으면 `stt.providers.remote`(`openai_compatible`, 모델 `relay` — 릴레이는 요청의 모델을 보지 않는다)를 만들고 `stt.remote` 를 같은 쓰기에서 쓴다. 쓰는 릴레이가 없으면 `no_relay` | `stt.providers.<stt.remote>.base_url`·`api_key`(또는 `stt.providers.remote`·`stt.remote`) |
| 연결 확인 | 단추. 저장된 설정으로 한 번 보낸다 | 저장하지 않는다 |

- 원격 제공자가 없으면(`stt.remote`가 없음) 주소와 모델 칸은 함께 저장한다. 한 쓰기에서 `stt.providers.remote`(`type: openai_compatible`, `base_url`, `model`)를 만들고 `stt.remote: remote`를 쓴다. 그 이름의 제공자가 이미 있으면(가져온 것) `remote-2`부터 번호를 붙인다. 원격 제공자가 있으면 각 칸을 따로 저장하고, 가져오기로 넣은 다른 ID의 제공자면 그 ID의 값을 고친다.
- 칸 이름 「주소」·「모델」·「인증 키」는 종류가 「내 서버」일 때의 칸이다. 종류를 Deepgram·ElevenLabs 로 고르면 지금 `stt.remote` 가 그 종류면 그대로 두고, 아니면 그 종류의 제공자가 있으면(ID 순 첫 것) `stt.remote` 를 그것으로 바꾸고, 없으면 한 쓰기에서 `stt.providers.deepgram`(`type: deepgram`, `api_key: keychain:deepgram`) 또는 `stt.providers.elevenlabs`(`type: elevenlabs`, `api_key: keychain:elevenlabs`)를 만들고 `stt.remote` 를 쓴다(그 ID 가 이미 다른 종류로 있으면 `-2` 부터). 「내 서버」로 되돌리면(지금 원격이 「내 서버」면 그대로) `openai_compatible` 제공자가 있으면 그것을 가리키고, 없으면 주소·모델 칸을 함께 저장하는 아래 규칙대로다. 앞의 제공자는 지우지 않는다. 가격은 보이지 않고 「요금은 <회사> 계정에 청구된다」를 보인다(D-73).
- 원격 제공자가 없을 때 「원격 우선」·「원격만」을 고르면 저장하지 않고 칸 옆에 「원격 서버의 주소와 모델을 먼저 저장하세요」를 보인다(화면 단계 오류).
- 주소는 저장하기 전에 LLM 주소와 같은 검사(`http(s)`, 호스트 있음)를 한다.
- 「키 사용」을 끄면 `api_key` 참조만 지운다. 보안 저장소의 키는 API 키 화면에서 지운다(다른 제공자가 같은 이름을 참조할 수 있다).
- 종류 칸에서 「내 서버」를 골랐는데 `openai_compatible` 제공자가 없으면 쓰지 않고 주소·모델 칸을 보인다(그 칸이 제공자를 만든다). 클라우드 칸의 「요금은 <회사> 계정에 청구된다」는 종류 칸 아래에, 무보존이 꺼져 있을 때의 「ElevenLabs 정책대로 기록이 남는다」는 무보존 칸 아래에 보인다. 「키가 없음」은 그 제공자의 키 이름(`remote-stt`·`deepgram`·`elevenlabs`)으로 안내한다.
- 연결 확인은 누를 때만 보낸다(규칙 11). 저장된 주소·모델·언어·키로 1초짜리 무음(16 kHz 0 샘플)을 그 종류의 전사 요청 하나로 보낸다(`openai_compatible` 은 WAV 를 `POST {base_url}/audio/transcriptions`에, 클라우드는 [제공자 인터페이스](providers.md) 「클라우드 STT 제공자」의 요청). `prompt`·용어는 싣지 않는다(받아쓴 내용·사전 용어가 나가지 않는다). 요청을 만드는 것은 `talkloft-host` 다(데스크톱과 Android 가 같이 쓴다, D-73). 클라우드는 그 1초도 요금이 매겨진다. 시간 제한은 20초(모델을 늦게 올리는 서버를 기다린다, 판단값)다. 응답 텍스트는 보이지 않고 버린다. 결과는 「연결됨(걸린 시간)」, 「인증 실패(401·403)」, 「경로가 없음(404, 주소에 `/v1`까지 적었는지)」, 「서버 오류(상태 코드)」, 「연결 실패」, 「시간 초과」, 「응답 모양이 다름」, 「키가 없음」으로 나눈다. 로그에는 분류와 상태 코드만 남긴다.
- 방식이 원격을 쓰면 칸 아래에 전송 표시를 둔다: 주소가 루프백이 아니면 「말한 오디오와 사전 용어·앞 문장이 <호스트>로 전송된다」, 루프백이면 「이 기기의 서버로 보낸다」. 원격 제공자가 용어를 싣지 않거나(`vocabulary` 생략 또는 `false`) 기기 `stt.use_vocabulary` 가 꺼져 있으면(요청에 사전 용어가 없다) 「사전 용어」를, 앞 문장을 받지 않으면(클라우드 둘) 「앞 문장」을 빼고 보인다. 용어를 싣는 제공자이고 그 프로필이 선택 텍스트 맥락을 쓰면 「선택 텍스트의 용어」를 더한다(`stt.use_vocabulary` 와 상관없이 실린다, D-65). 클라우드면 회사 이름과 「클라우드」를 붙이고(「말한 오디오와 사전 용어가 Deepgram(api.deepgram.com, 클라우드)으로 전송된다」), 보존을 한 문장 더한다: Deepgram 은 「학습에 쓰지 않도록 요청한다」, ElevenLabs 는 무보존이 꺼져 있으면 「ElevenLabs 정책대로 기록이 남는다」. 문구는 `talkloft-host` 의 `SttDisclosure`(보내는 곳 종류·호스트·오디오·사전 용어·선택 텍스트 용어·앞 문장·보존)로 고른다. Android 화면(D-75)도 같은 값을 쓴다(D-73).
- 방식이 원격을 쓰지 않으면 원격 칸은 흐리게 두고 값은 남는다(D-48과 같다).
- 「원격 우선」이고 이 기기 모델(`stt.default`)을 받지 않았으면 「원격이 실패하면 받아쓰지 못한다」와 받기 단추를 보인다. 「원격만」이면 위 「1단계 설정 화면」의 STT 모델 칸 옆에 「원격만 쓰는 동안은 쓰지 않는다」를 보인다.
- 이 칸은 기본 방식이다. 자기 방식을 가진 프로필(`profiles.*.stt.mode`)은 따르지 않고, 칸 아래에 그 프로필 이름과 방식을 보인다(D-48의 자기 체인 프로필 목록과 같다). 프로필의 방식은 아래 「프로필」의 방식 칸에서 고친다.
- 화면에 없는 필드(`timeout_ms`, `vocabulary`, 클라우드의 `language`·`base_url`, 다른 원격 제공자)는 가져오기로 고친다.
- 원격 서버 쪽 설정은 화면이 바꾸지 못한다. whisper.cpp `whisper-server`(1.9.5에서 확인)는 요청에 `language` 칸이 있으면 그것을 따르고, 없으면 서버를 띄울 때의 `-l`(기본 `en`)을 쓴다. 앱은 `stt.language`가 있을 때만 `language`를 싣으므로(D-55), 자동 감지(`null`)로 쓸 때는 서버를 `-l ko`나 `-l auto`로 띄운다. `prompt` 칸은 따른다.

## 설정 화면: 프로필

[D-49](../../adr/d-49-profile-editor.md), 화면 꼴은 [D-68](../../adr/d-68-desktop-ui-redesign.md). 로드맵 4단계([D-47](../../adr/d-47-feature-first-roadmap.md) 순서 2)에서 더한다. 왼쪽은 프로필 목록, 오른쪽은 고른 프로필의 편집(머리 + 탭 넷)이다. 칸마다 쓰기 경로로 저장하는 것은 위 절들과 같다. 프로필의 뜻과 고르는 순서는 [단축키와 프로필](hotkeys-profiles.md)에 있다.

| 자리 | 칸 | 쓰는 키 |
| --- | --- | --- |
| 목록 | 「만들기」(빈 프로필), 끌어서 순서 바꾸기(키보드 `⌥↑`·`⌥↓`, 놓을 때 한 번 쓰고 바뀐 순서를 화면 읽기 프로그램에 알린다) | `profiles` 목록 |
| 머리 | 색, 이름, 켜기 스위치, `⋯` 메뉴(복제, 기본 프로필로, 아이콘, 지우기) | `display.color`, `name`, `enabled`, `default`, `display.icon` |
| 대상 탭 | 앱(설치된 앱 목록에서 고르기, 번들 ID 직접 입력, 빼기), 창 제목 정규식, 전용 녹음 단축키(누른 키 기록, 제거 단추)와 동작 방식 | `match.macos_bundle`, `match.window_title`, `hotkey` |
| 받아쓰기 탭 | 처리 방식(「기본 설정 사용」·단계별·통합 처리, D-74), STT 방식(「기본 방식 사용」·이 기기만·원격 먼저·원격만, D-55), 원격 서버(「기본 설정 사용」 또는 원격 종류 제공자, D-73), STT 모델(「기본 모델 사용」 또는 카탈로그 모델), 언어(「기본 설정 사용」·한국어·영어·자동 감지) | `pipeline.mode`, `stt.mode`, `stt.remote`, `stt.provider`(필요하면 `config` 몫의 `stt.providers`), `stt.language` |
| 정리 탭 | 정리 방식, 스타일, 추가 지시문, LLM 건너뛸 단어 수 | `llm.enabled`·`chain`·`style`·`instructions`, `skip_llm_max_words` |
| 입력 탭 | 입력 방식(바로 입력·미리보기, D-92), 붙여넣은 뒤 Enter, 포커스가 바뀌었을 때(클립보드에만·그대로 붙여넣기), 붙여넣기 키, 클립보드 복원(붙여넣은 것을 확인한 뒤·고정 지연. 설정 값은 `receipt`·`fixed_delay`) | `output.mode`·`press_enter`·`on_focus_change`·`paste_keys`·`restore` |

- 목록 행은 색 점·이름·대상 앱 이름·전용 단축키 요약이고, 기본 프로필은 「기본 프로필」, 꺼진 프로필은 「꺼짐」이다(둘 다면 「꺼짐」). 앱이 셋을 넘으면 둘과 「외 N」, 창 제목 정규식이 있으면 「창 제목」을 붙이고, 전용 단축키는 이 기기 덮어쓰기를 따른다(작성자 판단). 목록 위에 「우선순위 순」을 적는다(순서는 앱 매칭에서 처음 맞는 것을 고르는 순서다).
- 머리 아래에 한 줄 요약을 보인다: 대상 앱과 전용 단축키로 「<앱>·<앱> 에서 말하거나 <단축키> 를 누르면 이 프로필로 받아써요」. 대상도 단축키도 없으면 그렇다고 적는다.
- 「만들기」와 복제는 이름 하나만 묻는 작은 창을 띄운다. `id` 는 이름에서 만들고(한글 이름이면 겹치지 않는 영문 꼴, 겹치면 뒤에 번호), 그 작은 창의 「자세히」에서 만들 때만 고친다. 만드는 규칙(작성자 판단): 한글 음절은 국어의 로마자 표기의 자모 값으로 음절마다 옮기고 음절 사이 소리 바뀜은 따르지 않는다(「회의록」→ `hoeuirok`, 「업무」→ `eopmu`). ASCII 글자·숫자는 소문자로 남기고 띄어쓰기와 `-` `_` `.` `/` `·` 는 `_` 하나로, 그 밖(이모지·낱자모·다른 문자)은 뺀다. 32자에서 자르고, 남는 것이 없으면 `profile` 이다. 목록의 `id` 나 목록에 없는 프로필의 이 기기 덮어쓰기(`hotkeys.profiles.<id>`)와 대소문자를 가리지 않고 겹치면 `_2`, `_3`… 를 붙인다(남은 덮어쓰기를 새 프로필이 모르게 물려받지 않게). 「자세히」에서 고치지 않았으면 저장하는 순간의 목록으로 다시 만든다. 「자세히」에서 고친 `id` 도 같은 겹침 판정(목록 + 남은 덮어쓰기, 대소문자 무시)으로 거르고 겹치면 칸 옆 오류다(꼴은 거르지 않는다). 지운 프로필의 `id` 는 피하지 않는다(기록 DB 를 읽지 않는다). 같은 `id` 로 다시 만들면 기록이 이어진다. 복제는 처음 이름이 「<원래 이름> 사본」이다. 만든 뒤로는 화면에서 바꾸지 않는다(`id` 는 기록·동기화의 키다, 아래 「profiles.yaml」). 빈 것과 겹치는 것은 칸 옆 오류다. 복제는 `id`·`name`·`hotkey`를 빼고 복사한다.
- 프로필 아이콘(`display.icon`)은 머리 `⋯` 메뉴(또는 「자세히」)의 칸에서 고친다. 녹음 알약은 아이콘을 쓰지 않는다([플로팅 UI](floating-ui.md) 「상태와 화면」).
- 켜기를 끄면 `enabled: false`를 쓰고, 켜면 `enabled` 키를 지운다(앱 기본값이 켜짐. 정리 방식의 「기본 설정 사용」이 `llm.enabled`를 지우는 것과 같다). 앱 기본값과 같은 값을 사용자 값으로 굳히지 않는다. 첫 실행 안내 7단계도 같다([첫 실행 안내](onboarding.md) 「프로필」).
- 지우기는 `⋯` 메뉴에서 고르고 확인 창으로 받는다. 기본 프로필을 지우면 같은 쓰기에서 `default`도 지운다. 이 기기의 덮어쓰기(`hotkeys.profiles.<id>`)는 지우지 않는다(설정 검증이 경고한다).
- 언어의 「기본 설정 사용」은 키를 지우고, 「자동 감지」는 `null`을 쓴다(위 「기본 설정」의 키 없음과 `null`).
- STT 모델: 고른 카탈로그 모델과 양자화를 가진 로컬 제공자(`type: transcribe_cpp`, `model_path` 없음)가 있으면 그 ID를 쓴다(대소문자 무시). 없으면 `config` 몫에 `local-<카탈로그 ID 소문자>`(겹치면 `-2`…)를 `stt.default` 제공자의 `quant`·`device`로 만들고 같은 쓰기에서 가리킨다. `stt.default`가 파일 제공자(`model_path`)면 `quant`는 옮기지 않고 카탈로그 기본을 쓴다(D-50. 검사와 저장이 같은 값을 본다). 그 양자화가 모델에 없으면 저장하지 않고 칸 옆에 알린다. 「기본 모델 사용」은 `stt.provider`를 지운다. 프로필이 더는 쓰지 않는 제공자는 지우지 않는다. 이 프로필의 방식이 `local`이고 고른 모델이 `stt.default`와 다르거나 기본 방식이 원격이면(앱이 그 모델을 올려 두지 않는다) 「녹음을 시작할 때 모델을 올려 첫 조각이 늦어진다」를(이 프로필의 방식이 원격 먼저면 이 안내 대신 「원격이 실패하면 이 모델로 받아쓴다」를), 받지 않았으면 받기 단추를 보인다.
- STT 방식: 「기본 방식 사용」은 프로필 `stt.mode`를 지우고, 나머지 셋은 `local`·`remote_first`·`remote_only`를 쓴다(「이 기기만」도 값으로 쓴다 — 기본 방식이 원격이어도 이 프로필은 이 기기로 받아쓰게 하는 덮어쓰기다). 원격 서버(프로필 `stt.remote`·기기 `stt.remote`)가 둘 다 없으면 원격 방식은 저장하지 않고 칸 옆에 「‘기본 설정’의 ‘음성 인식’에서 원격 서버를 먼저 저장하세요」를 보인다. 방식이 원격을 쓰면 STT 전송 표시를 「음성 인식(STT) 방식」 절과 같이 보이고, 「원격만」이면 STT 모델 칸을 흐리게 둔다(값은 남는다). 「원격 우선」면 STT 모델 칸 아래 안내는 「원격이 실패하면 이 모델로 받아쓴다」이고, 그 모델을 받지 않았으면 받기 단추를 보인다.
- 처리 방식(D-74): 「기본 설정 사용」은 프로필 `pipeline.mode` 를 지우고, 단계별·통합 처리는 `steps`·`integrated` 를 쓴다. 통합 처리는 사람이 고를 때만 쓰고, 이 기기에 쓰는 릴레이(`pipeline.relay`)가 없으면 저장하지 않고 칸 옆에 `no_relay`(「릴레이를 먼저 연결하세요」)를 보인다. 동기화로 온 `integrated` 프로필은 이 칸을 지나지 않아 그대로 남고, 이 기기에 쓰는 릴레이가 없으면 칸 아래에 「이 기기에 릴레이가 없어 단계별로 처리한다」를 보인다(relay.md 「기기 쪽 설정」).
- 원격 서버: 「기본 설정 사용」은 프로필 `stt.remote`를 지우고, 나머지는 원격 종류 STT 제공자 목록(제공자 ID 와 종류, 예: 「home(내 서버)」·「deepgram(Deepgram)」)에서 골라 그 ID 를 쓴다. 제공자를 새로 만들지 않는다(만드는 것은 기본 설정의 「음성 인식」 탭). 원격 종류가 아닌 ID 는 저장하지 않고 칸 옆에 알린다(`not_remote_provider`). 방식이 원격을 쓰지 않으면 흐리게 두고 값은 남는다. 전송 표시는 이 프로필의 방식·원격·선택 텍스트 맥락으로 보인다(`SttDisclosure`, D-73). 칸 아래의 「연결 확인」은 이 프로필이 쓰는 원격(프로필 `stt.remote`, 없으면 기기 `stt.remote`)으로 보낸다. 언어는 기기 `stt.language` 다(연결 확인은 받아쓰기가 아니라 주소·키·모델을 보는 것이라 프로필 언어로 바꾸지 않는다).
- 정리 방식: 「기본 설정 사용」(`llm.chain` 지움, `llm.enabled` 켬), 「API 우선, 실패하면 로컬」·「로컬만」·「API만」(`llm.chain`, 값은 위 「정리 방식」 표와 같다), 「정리 안 함」(`llm.enabled: false`, 체인은 남긴다). 저장된 체인이 넷과 다르면 「사용자 지정」을 보이고 고르기 전까지 바꾸지 않는다. 방식이 API를 쓰면 전송 안내를, 로컬을 쓰고 24GB 미만이면 메모리 경고를 위 절과 같이 보인다.
- 스타일은 내장 셋과 `prompts/styles.yaml`의 이름에서 고른다. 추가 지시문을 비우면 키를 지운다.
- 대상 앱 목록은 macOS 표준 폴더(`/Applications`, `/Applications/Utilities`, `/System/Applications`, `/System/Applications/Utilities`, `~/Applications`)의 `.app`에서 이름과 번들 ID를 읽는다. 화면을 열 때 한 번 읽고 로그에 남기지 않는다. 저장된 번들 ID가 목록에 없으면 ID 그대로 보인다. `windows_exe`·`android_package`는 보이기만 한다(D-75).
- 이미 있는 대상을 다시 더하면 저장하지 않고 칸 옆에 알린다. 번들 ID는 대소문자를 가리지 않고 같은 것으로 보고(쓰기 경로의 더하기도 같다. 화면을 연 사이 CLI가 대소문자만 다른 ID를 넣어도 둘이 되지 않는다), 창 제목 정규식은 같은 문자열만 같은 것으로 본다(대소문자가 정규식의 뜻을 바꾼다).
- 전용 단축키는 위 「1단계 설정 화면」의 단축키 칸과 같은 기록기·거부 규칙이고(없애는 것은 키캡 옆 제거 단추), 동작 방식도 네 가지 모두 고른다. `hotkeys.profiles.<id>` 덮어쓰기가 있으면 칸 아래에 그 값과 「이 기기의 설정 삭제」를 둔다.
- 붙여넣기 키는 「기본(Cmd+V)」과 직접 입력이다. 검증은 `output.paste_keys` 규칙(위 「profiles.yaml」)을 쓰기 경로가 한다.
- 화면에 없는 필드(`context`, `llm.command_chain`, `match.windows_exe`, `match.android_package`)는 가져오기로 고친다. 프로필마다 다른 원격 서버는 받아쓰기 탭의 「원격 서버」 칸에서 고른다(프로필 `stt.remote`, 생략하면 기기 `stt.remote`, [D-73](../../adr/d-73-cloud-stt-and-shared-routing.md)).

## 기본 설정

- 새 설정 DB에는 그 OS의 기본 YAML(`crates/config/defaults/`)을 가져오기와 같은 길로 넣되, 앱 내장 기본값과 같은 값은 저장하지 않는다. 사용자가 정한 값이 아니기 때문이다. 그래서 앱 판이 바뀌어 내장 기본값(`vad.pause_ms`, `timeout_ms`, 기본 녹음 키 등)이 바뀌면, 사용자가 정하지 않은 값은 새 기본값을 따른다.
- 내장 기본값이 없는 것(STT·LLM 제공자 정의, `llm.chain`, 프로필 목록, 사전 예시)은 기본 YAML의 값을 저장한다. 제공자 정의는 정의째로 저장한다(정의 안의 `device: auto` 같은 필드도 거르지 않는다). 그래서 처음 넣은 제공자·체인·프로필·사전 예시는 앱 판이 기본 YAML을 바꿔도 따라가지 않는다. D-05 등으로 기본 모델이 바뀌면 사용자는 설정 화면에서 고르거나 초기화한다. 값을 읽을 때 저장되지 않은 제공자 정의·`llm.chain`은 비어 있다(설계 예시로 채우지 않는다). 그래서 기기 설정을 바꾸기로 가져올 때 파일에 제공자가 없으면 `stt.default`가 가리킬 제공자가 없어 거부된다.
- 값 트리에서 키가 없는 것과 값이 `null`인 것은 다르다. 키가 없으면 앱 기본값이고, `null`은 그 키의 뜻대로(자동 감지, 단축키 없음, 그 기기에서 끔 등) 저장된 사용자 값이다. 화면의 「기본값으로」는 키를 지우고, 「자동 감지」·「없음」은 `null`을 쓴다.
- 기본 YAML은 이 문서의 예시와 같은 내용이다(`crates/config/tests/doc_examples.rs`가 확인한다). 파일 맨 위 주석은 「새 설정 DB의 처음 값이고, 앱이 설정 DB를 만들 때 넣는다」를 말한다.
