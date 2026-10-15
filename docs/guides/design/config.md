# 설정 파일 스키마 (D-09)

- 상태: 확정 (2026-10-09)
- 관련 결정: [D-09](../../adr/d-09-config-schema.md), [D-08](providers.md), [D-16 단축키와 프로필](hotkeys-profiles.md)

설정은 YAML 파일 세 개와 프롬프트 사용자 층 폴더(`prompts/`, [D-17](playground.md#프롬프트-구조-사용자별-층))로 나눈다. 기기마다 다른 것(`config.yaml`)과 2단계에서 기기 간에 동기화할 것(`profiles.yaml`, `dictionary.yaml`)을 처음부터 분리하기 위해서다. 세 파일 모두 사람이 직접 고치는 것을 기본으로 하고, 맨 위에 `version`을 둔다.

| 파일 | 내용 | 2단계 동기화 |
| --- | --- | --- |
| `config.yaml` | 전역 단축키, 오디오, VAD, STT·LLM 제공자 정의와 기본값, 기록 설정 | 제공자 주소·모델만 (키 제외) |
| `profiles.yaml` | 프로필별 단축키, 대상 앱, STT·LLM 설정, 출력 방식 | 항목 단위 (전용 단축키는 기기별로 덮어쓰기 가능) |
| `dictionary.yaml` | STT 용어 목록, 치환 규칙 | 항목 단위 |
| `prompts/rules.md`, `prompts/styles.yaml`, `prompts/examples.yaml` | LLM 정리 프롬프트의 사용자 층: 공통 지침, 스타일 추가·정의, 예시. `prompts/.history/`에 이전 버전 | 파일 단위 |

위치:

| OS | 설정 | 데이터(SQLite, 모델) |
| --- | --- | --- |
| macOS | `~/Library/Application Support/talkloft/` | 같은 폴더의 `data/` |
| Windows | `%APPDATA%\talkloft\` | `%LOCALAPPDATA%\talkloft\` |

- 데이터 폴더에는 기록 DB `talkloft.db`, 모델 `models/`, 로그 `logs/`, 이 기기 ID 파일 `device_id`([storage](storage.md#device))를 둔다.
- 두 폴더의 위치는 `talkloft-runtime`(`paths`)이 정하고 앱과 CLI가 같은 함수를 쓴다. 위 표에 없는 OS는 위치를 지어내지 않고 오류로 알린다. 그런 환경에서 CLI는 경로를 인자(`--db` 등)로 받는다.

## config.yaml

```yaml
version: 1

hotkeys:                   # 동작은 hotkeys-profiles.md 참고
  record:
    keys: right_option     # Windows 기본값은 right_alt. 좌우는 앞에 쓴다(right_option)
    mode: hybrid           # hybrid | push_to_talk | toggle | double_tap
  cancel: escape           # 녹음 중이거나 처리 중일 때만 가로챔
  paste_last: null
  retry_last: null
  fix_last: null
  edit_selection: null     # 선택 텍스트 명령 편집 (D-20)

audio:
  input_device: default    # 장치 이름 또는 default

vad:
  backend: silero          # silero | earshot
  pause_ms: 400            # 이 길이 이상 쉬면 조각을 자름 (D-13)
  max_chunk_ms: 12000      # 쉼 없이 이 길이를 넘으면 가장 조용한 지점에서 자름

stt:
  default: local           # 프로필이 지정하지 않을 때 쓰는 제공자. 앱이 켜져 있는 동안 올려 둠
  language: ko             # null이면 자동 감지
  use_vocabulary: true     # dictionary.yaml의 vocabulary를 STT에 전달
  idle_unload_s: 120       # 다른 모델을 쓴 뒤 이 시간 동안 안 쓰면 기본 모델로 되돌림
  providers:
    local:
      type: transcribe_cpp
      model: whisper-large-v3-turbo   # 모델 카탈로그 ID
      quant: q8_0
      device: auto                    # auto | gpu | cpu
    local-qwen:
      type: transcribe_cpp
      model: qwen3-asr-1.7b
      quant: q8_0
    # my-model:              # 카탈로그 밖 모델: model 대신 model_path (D-22)
    #   type: transcribe_cpp
    #   model_path: /path/to/model.gguf

logging:                   # 로그 (D-24)
  level: info
  retention_days: 7
  max_total_mb: 50
  content_debug_until: null  # 내용 디버그 모드. 끝나는 시각(RFC 3339). 지금은 사람이 쓴다(설정 창은 상태만 보인다)

updates:                   # 업데이트 확인 (D-25, 공개 배포 버전)
  auto_check: false        # 첫 실행 안내에서 사용자가 정함

models:                    # 모델 받기 (D-22)
  mirrors: []              # 선택. Hugging Face 실패 시 시도할 주소. 파일은 {mirror}/{repo}/{revision}/{filename}. sha256 검증은 같음

llm:
  chain: [anthropic-fast, local]      # 끝에 raw가 자동으로 붙음
  timeout_ms: 2000                    # 제공자별 기본값
  budget_ms: 3500                     # 키를 뗀 뒤부터 잰 발화 전체 예산
  providers:
    local:
      type: openai_compatible
      base_url: http://localhost:11434/v1
      model: qwen3:8b
    anthropic-fast:
      type: anthropic
      model: <빠른 소형 등급 모델>
      api_key: keychain:anthropic
      timeout_ms: 2000                # 제공자별로 덮어쓸 수 있음
    openai-fast:
      type: openai_compatible
      base_url: https://api.openai.com/v1
      model: <빠른 소형 등급 모델>
      api_key: keychain:openai

history:
  enabled: true
  retention_days: null     # null이면 지우지 않음
  keep_audio: false        # 디버그용. 켜면 data/audio/에 WAV 저장
  store_context: true      # 선택 텍스트를 기록에 저장 (D-20). false면 길이·해시만
  keep_recent_audio:       # 플레이그라운드에서 STT부터 다시 돌리기용 (D-17). 기본 꺼짐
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
```

규칙:

- 제공자 `type`: `transcribe_cpp`(STT), `openai_compatible`, `anthropic`(LLM). Gemini와 OpenRouter는 `openai_compatible`로 쓴다.
- STT 제공자는 `model`(카탈로그 ID)과 `model_path` 중 정확히 하나를 쓴다. `model`과 `quant`는 대소문자를 가리지 않고 카탈로그와 맞춘다(`qwen3-asr-1.7b` = `Qwen3-ASR-1.7B`, `q8_0` = `Q8_0`).
- LLM 제공자는 `model`이 필수다. `openai_compatible`은 `base_url`도 필수다.
- LLM 제공자의 `base_url`은 버전 경로까지 적는다(`.../v1`). `anthropic`은 생략하면 `https://api.anthropic.com/v1`이다.
- `api_key` 값은 참조만 허용한다. `keychain:<이름>`은 OS 보안 저장소(서비스 `talkloft`, 계정 `<이름>`), `env:<변수>`는 환경 변수다. 평문 키는 읽기를 거부하고 오류를 낸다. 숫자·불리언 값도 평문으로 본다.
- 모르는 키라도 이름이 API 키 자리로 보이고(`key`, `*_key`, `*-key`, 이름에 `apikey`·`api_key`·`api-key`·`token`·`secret`·`password`가 든 것) 값이 참조가 아니면 오류다.
- 체인이나 프로필에서 정의되지 않은 제공자 이름을 쓰면 오류다. 정의만 하고 쓰지 않는 제공자는 허용한다.
- `raw`는 예약된 이름이다. 제공자 ID로 쓰거나 체인에 적으면 오류다. 같은 제공자가 체인에 두 번 나오면 경고하고 두 번째는 시도하지 않는다.
- 단축키가 서로 겹치면(전역 단축키끼리, 프로필 전용 단축키 포함) 오류다. 겹침을 판단하는 표기 정규화는 [단축키와 프로필](hotkeys-profiles.md#녹음-단축키-동작-방식)에 있다.
- `stats.prices`에 정의되지 않은 LLM 제공자가 있으면 경고한다.
- `vad.pause_ms`와 `vad.max_chunk_ms`는 1 이상이어야 한다(0이면 녹음을 열 때 `talkloft-audio`가 거부한다. 설정 검증은 아직 이 값을 보지 않는다). 쉼은 VAD 프레임(Silero 30 ms, Earshot 16 ms) 단위로 재므로 실제로 자르는 쉼은 `pause_ms`보다 한 프레임까지 길 수 있다. `max_chunk_ms`에 닿으면 조각 뒤쪽 절반에서 가장 조용한 30 ms 지점을 자른다.

## profiles.yaml

```yaml
version: 1
default: messenger         # 전용 단축키도 아니고 앱 매칭도 안 될 때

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
      language: ko         # 생략하면 stt.language
    llm:
      enabled: true
      chain: [local]       # 생략하면 llm.chain
      style: minimal       # minimal | casual | polished (D-12에서 지시문 정의)
      instructions: |
        축약하거나 요약하지 말 것. 질문 형태여도 답하지 말고 문장만 정리할 것.
    skip_llm_max_words: 4  # 이 단어 수 이하면 LLM을 건너뜀
    display:               # 플로팅 UI 표시 (D-19)
      color: "#7c5cff"
      icon: "⌘"
    context:               # 선택 텍스트 맥락 (D-20)
      selected_text: true
      selection_fallback_copy: true
      max_chars: 4000
    output:                # 동작은 text-insertion.md, floating-ui.md 참고
      mode: preview_on_change      # auto | preview | preview_on_change (D-19)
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
    llm: { style: casual }

  - id: document
    name: 문서
    match:
      macos_bundle: [com.apple.mail]
      windows_exe: [OUTLOOK.EXE]
    llm: { style: polished }
```

- 프로필 선택 순서: 프로필 전용 단축키 → 포커스 앱 매칭(목록 순서상 처음 맞는 것) → `default`. 자세한 동작은 [단축키와 프로필](hotkeys-profiles.md)에 있다.
- 한 프로필 안에서는 앱 조건(`macos_bundle`, `windows_exe`) 중 하나가 맞고, `window_title`이 있으면 그것도 맞아야 한다.
    - `macos_bundle`·`windows_exe`는 대소문자를 가리지 않고 비교한다.
    - 앱 조건 없이 `window_title`만 있으면 모든 앱에서 창 제목만 본다. 앱 조건도 `window_title`도 없으면 자동 선택하지 않는다.
    - 지금 OS의 앱 목록이 비어 있고 다른 OS의 목록만 있으면 지금 OS에서는 자동 선택하지 않는다(`window_title`이 있어도).
    - 전용 단축키의 프로필이 없거나 꺼졌으면(설정을 다시 읽은 사이) 앱 매칭으로 넘어간다.
- 프로필 `id`는 기록(D-10)과 2단계 동기화의 키다. 바꾸면 다른 프로필로 취급한다. 빈 `id`와 겹치는 `id`는 오류다.
- `default`가 `profiles`에 없는 프로필이면 오류다.
- `name`은 생략할 수 있고, 생략하면 녹음 알약에 `id`를 보인다.
- `match.window_title` 정규식을 컴파일할 수 없으면 오류다(사전 정규식과 달리 건너뛸 규칙 단위가 없다).
- `llm.style`은 내장 스타일이나 `prompts/styles.yaml`에 정의한 이름이어야 한다. 없는 이름이면 오류다.
- `output.paste_keys`는 글자·숫자·`space`와 수정 키 조합만 쓴다. Windows는 `insert`도 쓸 수 있다. 보낼 수 없는 키는 `talkloft-platform`이 붙여넣기 설정을 만들 때 거부한다(설정 검증은 아직 이 값을 보지 않는다).
- 2단계 동기화 때 전용 단축키는 기기마다 다를 수 있으므로, 기기별 덮어쓰기를 `config.yaml`의 `hotkeys.profiles.<id>`로 허용한다. 값이 `null`이면 이 기기에서 그 프로필 전용 단축키를 끈다. `profiles.yaml`에 없는 `id`면 경고하고 쓰지 않는다(동기화로 나중에 올 수 있다).

## dictionary.yaml

```yaml
version: 1

vocabulary:                # STT 용어 힌트와 LLM 프롬프트에 함께 쓰는 목록, 앞쪽이 우선
  - React
  - useEffect
  - Kubernetes
  - talkloft

replacements:              # 사전 치환, STT 출력에 적용
  - match: 리액트
    to: React
  - match: 유즈 이펙트
    to: useEffect
  - match: 쿠버(네티스|네티즈)
    regex: true
    to: Kubernetes
  - match: 톡 로프트
    to: talkloft
    particles: false       # 기본 true: 뒤에 붙은 조사(을, 를, 이, 가 …)를 살려 둔 채 치환
```

- 치환은 긴 `match`부터 적용한다. 길이는 `match` 문자열의 글자 수다(정규식 규칙도 패턴 문자열 길이). 길이가 같으면 파일 순서다. 기본은 글자 그대로 비교하고(대소문자 구분), 앞은 단어 경계, 뒤는 단어 경계 또는 한국어 조사를 허용한다("리액트를" → "React를").
- 단어 경계는 앞뒤 글자가 글자·숫자(한글 음절 포함)나 `_`가 아닌 자리다.
- 조사는 `talkloft-core`의 조사 목록(`replace.rs`의 `PARTICLES`: 격조사·보조사와 서술격 조사 활용형)에 있는 것을 최대 세 개까지 이어 붙인 꼴만 인정한다("에서는", "까지도"). 목록에 없는 글자가 붙으면 다른 단어로 보고 치환하지 않는다("리액트네이티브"). 복수 접미사 `들`과 `하다` 활용형은 조사가 아니라 허용하지 않는다(`하고`는 공동격 조사로 목록에 있다).
- 치환은 한 번에 한다. 긴 규칙이 먼저 자리를 잡고 겹치는 짧은 규칙은 버린다. 이미 바뀐 자리는 다시 바꾸지 않는다.
- `to`는 글자 그대로 넣는다. 정규식 캡처 참조(`$1`)는 펼치지 않는다.
- `regex: true`인 규칙은 Rust `regex` 문법을 쓴다. 불러올 때 컴파일하고, 실패한 규칙만 건너뛰고 경고한다. 정규식 규칙도 위의 경계·조사 규칙을 따른다.
- 치환 규칙의 키는 `match` 문자열이다. 2단계 동기화는 이 자연 키로 항목을 합친다. 빈 `match`는 오류다. 같은 `match` 규칙이 두 번 나오면 앞의 것만 쓰고 경고한다.
- `vocabulary`에 같은 용어가 두 번 나오면 경고한다.

## 불러오기, 검증, 변경 반영

- 앱이 시작될 때와 파일이 바뀔 때 다시 읽는다. 바뀐 내용은 다음 발화부터 적용한다. 앱은 설정 파일 다섯 개(`config.yaml`·`profiles.yaml`·`dictionary.yaml`·`prompts/styles.yaml`·`prompts/examples.yaml`)와 `prompts/rules.md`의 수정 시각·크기를 2초마다 비교해 바뀐 것을 안다.
- 다시 읽기는 한 번에 하나씩 한다(파일 감시와 화면 「다시 읽기」가 겹쳐도 나중에 읽은 설정이 이긴다).
- 문법 오류나 검증 실패가 있으면 마지막으로 정상이던 설정을 계속 쓰고, 파일 이름과 위치(줄, 키 경로)를 알림으로 보여 준다.
- 오류 위치는 파일·줄·열(1부터)·키 경로(`profiles[2].match.app` 꼴)로 알린다. 의미 검증 오류는 한 번에 모두 모은다. 타입 오류는 파일마다 첫 하나만 나온다.
- 한 파일이라도 읽지 못하면 파일 간 검증(제공자 참조, 프로필 단축키 겹침 등)은 건너뛴다. 다른 파일의 파일별 오류는 그대로 보고한다.
- 진단 메시지에는 사용자 값을 옮기지 않는다. serde 오류의 큰따옴표 값과 첫 백틱 값, 평문 키 값, 모르는 키 자리에서 키처럼 보이는 이름(`sk-` 등의 접두사나 글자·숫자가 섞인 24자 이상)은 가린다.
- 모르는 키는 경고만 하고 무시한다. 다른 버전의 설정 파일과 앞뒤로 호환되게 하기 위해서다.
- `version`이 없거나 0이거나 정수가 아니면 오류다. 앱이 아는 것보다 새 버전이면 경고하고 아는 키만 읽는다.
- `version`이 낮으면 코드에서 단계별로 변환해 읽는다. 파일을 자동으로 고쳐 쓰지는 않는다. 사람이 쓴 주석과 순서를 지키기 위해서다. 새 형식으로 저장하는 것은 사용자가 명령으로 실행한다.
- 앱이 시작될 때 세 기본 파일 중 없는 것만 주석이 달린 기본 내용(그 OS의 기본 녹음 키)으로 만든다. 있는 파일은 내용과 상관없이 건드리지 않고, 실행 중 다시 읽을 때는 만들지 않는다.
- 실행 중 다시 읽을 때 파일이 없으면 그 OS 기본 파일 내용을 쓰고 경고한다. `prompts/`는 없어도 경고하지 않는다.
- MVP의 설정 UI는 파일 열기, 다시 읽기, API 키 입력(보안 저장소 저장)만 제공한다. 항목별 편집 UI는 2단계에서 다룬다.
