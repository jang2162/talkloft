# MVP 설계

> 원본: Claude Docs 기획서 "로컬 음성 받아쓰기 도구 기획서"(2026-10-09). 원본은 동결하고, 이후 설계 변경은 이 문서와 [결정 로그](../../adr/readme.md)에 반영한다.

## 개요 및 목표

데스크톱에서 단축키를 누르고 말하면, 한국어와 영어 개발 용어가 섞인 발화를 정리된 텍스트로 바꿔 현재 앱에 바로 입력하는 개인용 로컬 도구를 새로 만들되 오픈소스 Handy가 쓰는 검증된 부품을 가져다 쓴다. 음성 인식은 항상 내 컴퓨터에서 하고, 정리 단계의 LLM은 로컬 모델과 프론티어 모델 API 중 골라 쓴다. 오디오는 외부로 나가지 않는다.

성공 기준은 세 가지다.

- 영어 개발 용어(React, useEffect, Kubernetes 등)가 영어 철자 그대로 입력된다.
- 필러, 반복, 말하다 고친 부분이 정리되어 바로 보낼 수 있는 문장이 된다.
- 키를 뗀 뒤 1~2초 안에 텍스트가 커서 위치에 들어간다.

## 범위

MVP는 macOS 데스크톱에서 "음성 인식 → 후처리 → 입력"만 다룬다([D-01](../../adr/d-01-mvp-platform.md), [D-40](../../adr/d-40-defer-windows-support.md)). Windows 데스크톱은 9단계 뒤 [2단계 확장 계획](phase2.md)의 모바일 앱과 함께 지원한다. 모바일, 다국어, 기기 간 동기화, BYO API도 2단계에서 다룬다.

| 구분 | 항목 |
| --- | --- |
| 포함 | 전역 단축키 녹음(VoiceInk 방식 동작 4가지, 프로필 전용 단축키), 로컬 STT, 개발 용어 사전 치환, LLM 정리(로컬 또는 프론티어 API), 앱별 프로필, 현재 앱에 자동 입력, 로컬 기록 |
| 포함 (후속) | 플로팅 UI 미리보기·부분 편집([설계](../design/floating-ui.md)), 선택 텍스트 맥락과 음성 명령 편집([설계](../design/selection-context.md)), 수정 로그 기반 개인화, 플레이그라운드(에이전트로 보정 과정 확인·프롬프트 조절, [설계](../design/playground.md)), 사용 통계 대시보드([설계](../design/stats-dashboard.md)) |
| 제외 | 번역, 검색, 결제 (Windows·모바일·다국어·계정 연동·다른 사용자 지원은 2단계) |

## 참고 서비스 분석: Typeless

Typeless의 본체는 클라우드 음성 인식 위에 LLM 정리 단계를 얹은 파이프라인이며, 이 구조를 로컬로 옮기는 것이 이 프로젝트다. ([공식 기능 안내](https://www.typeless.com/help/quickstart/key-features), [데이터 정책](https://typeless.com/data-controls))

| 기능 | Typeless 방식 | 이 프로젝트 |
| --- | --- | --- |
| 필러·반복 제거, 자기 수정 반영 | 클라우드 LLM | 로컬 LLM 또는 프론티어 API |
| 앱별 톤 조정 | 사용 중인 앱과 주변 텍스트를 서버로 전송 | 포커스 앱 이름으로 로컬 프로필 선택 |
| 다국어 자동 감지·혼용 | 100+ 언어 | 한국어 중심, 영어 용어는 LLM·사전으로 처리 |
| 개인 사전 | 사용자 등록 단어 | STT 프롬프트 + 정규식 치환 + LLM 3중 반영 |
| 선택 텍스트 음성 편집 | 지원 | 후속 단계 |
| 처리 위치 | 클라우드 전용, 오프라인 불가 | STT는 로컬, LLM은 로컬 또는 API (로컬만으로 오프라인 동작 가능) |

시사점: 음성 인식 자체는 공개 모델로 충분히 대체되고, 체감 품질은 후처리 프롬프트와 개인 사전, OS 통합에서 갈린다.

## 유사 도구

MVP 구성(로컬 STT + LLM 후처리 + BYO API + 자동 입력)은 이미 오픈소스로 여럿 있지만, 셀프 호스팅 기기 간 동기화와 GPU 없는 동기화 서버에 이미 쓰는 추론 서버(Ollama 등)를 붙이는 셀프 호스팅 구성을 갖춘 도구는 찾지 못했다. 이 두 가지가 이 기획의 차별점이다.

| 도구 | 플랫폼 | 라이선스 | 로컬 STT | LLM 후처리 | 이 기획과의 관계 |
| --- | --- | --- | --- | --- | --- |
| [VoiceInk](https://openapps.pro/apps/voiceink) | macOS, iOS | GPLv3 (서명 빌드는 유료) | whisper.cpp, Parakeet, Apple Speech | 클라우드 BYOK, Ollama, 내장 MLX | MVP와 가장 비슷. 앱별 Power Mode, 개인 사전, 짧은 발화 우회 |
| [OpenWhispr](https://github.com/OpenWhispr/openwhispr) | macOS, Windows, Linux, iOS | MIT | Whisper, Parakeet | OpenAI·Anthropic·Gemini BYOK, llama.cpp | 기기 간 동기화는 Pro 요금제의 자체 클라우드 기능, 셀프 호스팅 아님 |
| [Whispering](https://tech.slator.com/whispering-open%e2%80%91source-local%e2%80%91first-transcription-app/) | macOS, Windows, Linux, 웹 | MIT | 로컬 서버(Speaches) | OpenAI·Anthropic·Groq·Google BYOK, 변환 체인 | 로컬 우선 철학이 같음 |
| [Superwhisper](https://spokenly.app/blog/superwhisper-review) | macOS, iOS | 상용 | Whisper, Parakeet | BYOK, 앱별 자동 전환 모드 | 상용 기준점. 리뷰에 API 키 평문 저장 지적 |
| [Handy](https://github.com/cjpais/handy) | macOS, Windows, Linux | MIT | Whisper 계열, Parakeet V3 | 후처리 토글 존재 | 부품(크레이트) 재사용과 OS 연동 참고 구현 (아래 "구현 기반") |
| [Diction](https://hub.docker.com/r/dictionlabs/gateway) | iOS + 셀프 호스팅 게이트웨이 | 게이트웨이 오픈소스 | 서버 측(OpenAI 호환 백엔드) | 선택적 LLM 정리 | 2단계 iOS + 추론 중계와 거의 같음. 종단간 암호화, docker compose 배포 |
| [FUTO Keyboard / Voice Input](https://github.com/futo-org/voice-input) | Android | FUTO Source First (OSI 아님) | Whisper | 없음 | Android 오프라인 음성 입력 참고. 코드 재사용 제약 |

빈자리:

- 셀프 호스팅 서버로 사전·프로필·기록을 기기 간 동기화하는 도구는 없다.
- 데스크톱, Android, iOS를 한 오픈소스 프로젝트로 모두 덮는 도구도 없다.
- 동기화 서버와 추론 서버를 나눠 원하는 곳에 두는 셀프 호스팅 구성도 없다.

조사 시점: 2026년 10월. 각 도구의 기능은 빠르게 바뀌므로 부품 선택·벤치마크 전에 다시 확인한다.

## 시스템 구성

발화는 녹음 → STT → 사전 치환 → LLM 정리 → 입력의 다섯 단계를 거치고, 개인 사전·앱 프로필·수정 로그가 로컬에서 각 단계에 개입한다.

```mermaid
flowchart TB
    subgraph steps[처리 단계]
        rec["녹음<br/>전역 단축키 · VAD로 쉼마다 조각 분리"]
        stt["음성 인식 (STT)<br/>말하는 동안 조각별 전사 · whisper-large-v3-turbo"]
        rep["사전 치환<br/>정규식으로 음차를 영어 철자로 (리액트 → React)"]
        llm["LLM 정리<br/>로컬 또는 프론티어 API · 필러·자기 수정 정리"]
        ins["앱에 입력<br/>클립보드 붙여넣기 후 원래 내용 복원"]
        rec --> stt --> rep --> llm --> ins
    end
    subgraph data[로컬 설정과 데이터]
        dict["개인 사전<br/>STT 용어 목록 · 음차 → 영어 치환 규칙 (설정 DB)"]
        prof["앱 프로필<br/>포커스 앱으로 톤·정리 강도 선택"]
        log["수정 로그 (SQLite)<br/>원문·최종본 쌍 → 사전 주기 갱신"]
    end
    dict -.-> stt
    dict -.-> rep
    prof -.-> llm
    ins -.-> log
    log -.-> dict
```

선택 텍스트(후속)는 녹음 시작 때 읽어, 일반 녹음 단축키면 정리 단계의 참고 맥락으로, `edit_selection` 단축키면 발화를 지시로 보고 선택 텍스트를 다시 쓰는 명령 방식으로 쓴다([D-20](../design/selection-context.md)). STT·LLM 호출은 처음부터 "제공자" 인터페이스로 감싸 2단계에서 서버나 API로 바꿔 끼울 수 있게 한다.

## 스트리밍 (VAD 조각 전사)

말하는 동안 쉼마다 오디오를 조각으로 나눠 바로 전사해, 키를 뗀 뒤에는 마지막 조각 전사와 LLM 정리만 남긴다. 스트리밍은 처리 위치와 무관해서 로컬, 단계별 원격, 통합 처리 모두에 같은 방식으로 적용한다.

1. 녹음 중 오디오를 버퍼에 쌓고, Silero VAD가 일정 길이 이상의 쉼(예: 300~500ms)을 감지하면 그 지점까지를 한 조각으로 자른다.
2. 조각은 백그라운드 워커가 순서대로 전사한다. 앞 조각들의 전사 결과를 STT 문맥 프롬프트(transcribe-cpp의 `prompt`)로 넘겨 문맥과 표기를 이어 준다.
3. 쉼 없이 길게 말하면 10~15초 안에서 가장 조용한 지점을 골라 강제로 자른다.
4. 키를 떼면 남은 마지막 조각만 전사하고, 전체 원문을 이어 붙여 사전 치환과 LLM 정리로 넘긴다.
5. 취소 단축키를 누르면 대기 중인 조각 작업을 모두 버린다.

LLM 정리는 전체 문장이 나온 뒤 한 번만 돌린다. 끝에서 앞부분을 뒤집는 자기 수정("화요일, 아 아니다 수요일")과 톤·서식 판단에 전체 문맥이 필요하기 때문이다.

주의할 점:

- 말하는 동안 CPU·GPU를 계속 쓰므로 노트북 배터리와 발열을 확인한다. 기기가 실시간을 따라가지 못하면 조각을 모았다가 키를 뗀 뒤 처리하는 일괄 방식으로 자동 전환한다.
- 쉼 기준 시간은 평가 세트로 조정한다. 너무 짧으면 단어 중간이 잘리고, 너무 길면 지연 이득이 줄어든다.
- 말하는 도중 글자를 보여 주는 실시간 표시와 스트리밍 전용 모델은 MVP에서 다루지 않는다. 한국어 정확도가 Whisper보다 낮고 연산이 크다.

## LLM 제공자 설정

정리 단계의 LLM은 설정에서 로컬 모델과 프론티어 모델 API 중 고른다. MVP의 음성 인식은 항상 로컬이므로 오디오는 밖으로 나가지 않고, API를 쓸 때도 나가는 것은 받아쓴 텍스트와 정리 지시문뿐이다.

| 제공자 | 연결 방식 | 적합한 경우 |
| --- | --- | --- |
| 로컬 | Ollama·llama.cpp·MLX 서버의 OpenAI 호환 엔드포인트 | 오프라인, 민감한 내용, AI 코딩 도구 프로필 |
| OpenAI | OpenAI API 직접 호출 | 정리 품질 우선 |
| Anthropic | Anthropic Messages API 직접 호출 | 정리 품질 우선 |
| Google Gemini | OpenAI 호환 엔드포인트 | 정리 품질 우선 |
| 기타 | OpenRouter 등 OpenAI 호환 엔드포인트 | 여러 모델 비교 |

구현은 Rust에서 "OpenAI 호환 HTTP 클라이언트 하나 + Anthropic 클라이언트 하나"로 대부분을 덮는다. 인터페이스와 폴백은 [제공자 인터페이스](../design/providers.md), 전체 설정 형식은 [설정 스키마와 저장](../design/config.md)에 있다. 아래는 LLM 부분만 줄인 예다.

```yaml
# config.yaml
llm:
  chain: [anthropic-fast, local]   # 앞에서부터 시도, 끝에 raw(사전 치환까지 한 원문)가 자동으로 붙음
  timeout_ms: 2000
  budget_ms: 3500
  providers:
    local:
      type: openai_compatible
      base_url: http://localhost:11434/v1
      model: qwen3:8b
    anthropic-fast:
      type: anthropic
      model: <빠른 소형 등급 모델>
      api_key: keychain:anthropic

# profiles.yaml (일부)
profiles:
  - id: ai_coding
    llm: { chain: [local], style: minimal }
```

운영 원칙:

- 모델 등급: 받아쓰기 정리는 짧고 지연에 민감하므로 각 사의 빠른 소형 등급(Claude Haiku, GPT mini, Gemini Flash 계열)을 기본으로 한다. 큰 모델은 문서 프로필에서만 시험한다.
- 지연과 장애: 타임아웃을 넘기거나 오류가 나면 `chain`의 다음 제공자로 넘어가, 받아쓰기가 API 때문에 멈추지 않게 한다.
- 키 보관: API 키는 macOS Keychain·Windows 자격 증명 관리자에 저장하고(Rust `keyring` 크레이트), 설정에는 참조만 둔다.
- 전송 범위: 받아쓴 텍스트와 정리 지시문만 보낸다. 앱 이름, 화면 주변 텍스트, 클립보드는 보내지 않는다. 선택 텍스트는 후속 6단계에서 사용자가 켠 경우에만 보낸다([D-20](../design/selection-context.md)).
- 선택 기준: 같은 평가 세트로 로컬과 API의 품질·지연을 비교해 프로필별 기본값을 정한다. 사용량은 로컬 기록에 남겨 비용을 확인한다.

## 용어 처리

개발 용어가 섞인 발화는 별도 파이프라인을 두지 않고 LLM 정리 프롬프트, 개인 사전, STT 힌트 설정으로 처리한다. VoiceInk 시험 사용에서 영어 용어 복원의 대부분이 LLM 단계에서 이뤄지는 것을 확인했다.

- LLM 프롬프트: 영어 용어와 코드 식별자는 원래 철자·대소문자를 유지하고, 남은 한글 음차는 영어로 복원한다. 단, 한국어로 정착된 외래어(서버, 데이터, 리뷰, 로그인 등)는 한글로 둔다.
- 개인 사전: LLM이 알 수 없는 프로젝트명, 사람 이름, 사내 용어와 반복되는 오인식을 치환 규칙으로 등록한다. LLM이 실패해 원문으로 폴백할 때의 품질도 사전이 책임진다.
- STT 힌트: `ko` 고정과 자주 쓰는 용어 힌트(transcribe-cpp의 `vocabulary`)는 평가 세트에서 효과가 확인될 때만 적용한다.
- 확인할 것: 로컬 소형 LLM에서도 프론티어 API와 비슷한 복원 품질이 나오는지, 외래어를 영어로 바꾸는 과잉 복원이 없는지.

## 앱별 프로필

포커스된 앱 이름이나 프로필 전용 단축키로 프로필을 고른다([단축키와 프로필](../design/hotkeys-profiles.md)). 기본 프로필은 세 가지다. AI 코딩 도구 프로필이 가장 보수적이어야 한다. 프롬프트를 말로 넣을 때 LLM이 내용을 요약하거나 답변해 버리는 것이 가장 치명적인 실패이기 때문이다.

| 프로필 | 대상 앱 | 처리 방식 |
| --- | --- | --- |
| AI 코딩 도구 | Claude Code, Cursor 채팅, 터미널 | 최소 정리, 축약 금지, 붙여넣기 후 Enter 누르지 않음 |
| 메신저 | Slack, 카카오톡, Discord | 구어체 유지, 필러·반복만 정리 |
| 문서 | 메일, Notion, PR 설명 | 문장 다듬기, 목록 서식 허용 |

짧은 발화(몇 단어)는 LLM을 건너뛰고 사전 치환까지만 적용해 지연과 오류를 줄인다. 프로필마다 LLM 제공자를 따로 지정할 수 있다(예: AI 코딩 도구는 로컬, 메신저와 문서는 API).

## 개인화 전략

화자가 나 한 명이고 어휘가 개발 도메인으로 좁다는 점을 활용한다. 모델을 학습시키지 않고 설정, 사전, 프롬프트로 개인화한다.

방법:

- 녹음 환경: 기준 마이크는 맥북 프로 내장 마이크다([D-15](../../adr/d-15-microphone.md)). 평가에서 목표를 못 넘으면 VAD 앞에 RNNoise 같은 잡음 제거를 둔다.
- 내 어휘 프롬프트: 프로젝트명, 라이브러리, 팀원 이름, 사내 용어로 STT 프롬프트를 채운다. 이후 작업 중인 저장소의 파일명·함수명을 동적으로 넣는 것도 검토한다.
- 수정 로그: STT 원문과 최종 수정 텍스트를 쌍으로 저장하고, 반복되는 오류 패턴을 주기적으로 치환 사전에 추가한다.
- LLM few-shot: 수정 로그에서 "원문 → 원한 결과" 예시를 골라 LLM 프롬프트에 넣어 문체를 맞춘다.

## 구현 기반: 새 앱 + Handy 부품 재사용

앱은 새로 만들고, 검증에 오래 걸리는 음성 엔진·오디오·VAD·붙여넣기는 오픈소스 Handy(MIT, Tauri + Rust)에서 가져온다. 독립 크레이트는 의존성으로 쓰고, Handy 앱 안에만 있는 모듈은 저작권 고지와 함께 core로 복사한다([D-04](../../adr/d-04-handy-reuse.md)). ([Handy 저장소](https://github.com/cjpais/handy), 조사 기준 v0.9.8, 2026-10-09)

의존성으로 쓰는 크레이트:

| 부품 | 용도 | 사용 방식 |
| --- | --- | --- |
| `transcribe-cpp` 0.3.1 | Whisper·Qwen3-ASR 등 GGUF 로컬 STT | crates.io 버전 고정. macOS `metal`, Windows `vulkan` |
| `handy-keys` 0.3.4 | 전역 단축키 | crates.io |
| `vad-rs` (Silero) | VAD, 스트리밍 조각 분리 | Handy 포크를 커밋 고정 git 의존 |
| `earshot` 1.2.2 | 대체 VAD | crates.io, 평가 세트로 Silero와 비교 |
| `cpal` 0.16, `rubato` 0.16 | 오디오 입력, 16kHz 리샘플링 | 복사하는 코드에 맞춰 Handy와 같은 버전 |
| `enigo` 0.6 | 붙여넣기 키 입력 | crates.io |
| Tauri 2 | 데스크톱 셸·설정 UI | Handy와 같은 스택 |

Handy에서 복사하는 모듈:

| 모듈 | 하는 일 | 옮길 곳 |
| --- | --- | --- |
| `audio_toolkit` | 녹음(링 버퍼), 리샘플링, VAD 추상화(Silero·Earshot, 스무딩·프리롤) | core |
| `engine_supervisor` | transcribe.cpp를 자식 프로세스로 격리, GPU 충돌·멈춤 시 CPU 워커로 재시도 | core |
| `paste_tx` | macOS·Windows 붙여넣기와 클립보드 처리 | 데스크톱 셸 |

새로 만드는 것:

- 크레이트 구성과 의존 방향은 [저장소와 크레이트 구조](../design/workspace.md)(D-21)에 있다.
- `core` 크레이트(Tauri 비의존): 녹음 세션, VAD 조각 스트리밍, STT·LLM 제공자 추상화, 사전 치환, 프로필, 수정 로그, 이후 동기화 클라이언트. 데스크톱 셸은 이 크레이트를 호출만 하고, 2단계 모바일에서 UniFFI로 그대로 재사용한다.
- 데스크톱 셸: 단축키 설정, 녹음 표시, 포커스 앱 감지, 텍스트 입력(클립보드 붙여넣기·복원), 권한 안내, 모델 다운로드 UI, 코드 서명·자동 업데이트.

운영 원칙:

- Handy는 참고 구현: OS별 예외 처리(녹음 오버레이가 포커스를 가로채는 문제, macOS 권한, Windows 붙여넣기)는 Handy 코드를 참고한다. 가져온 코드는 MIT 저작권 고지를 유지한다.
- 복사한 모듈 추적: 가져온 Handy 커밋을 기록하고, 분기마다 해당 경로의 변경만 훑어 필요한 수정을 수동으로 반영한다.
- 브랜딩: Handy의 이름, 로고, 아이콘은 오픈소스가 아니므로 쓰지 않고 공식 관계를 암시하지 않는다.
- 기여: 크레이트 쪽에서 고친 버그나 범용 개선은 해당 크레이트와 Handy에 PR로 보낸다.
- 트레이드오프: 포크보다 첫 사용 가능 버전이 늦다. 단축키, 붙여넣기, 권한, 모델 관리, 패키징을 직접 구성해야 하기 때문이다. 대신 core 중심 구조라 2단계에서 코어를 떼어 내는 작업이 필요 없다.

## 기술 스택과 하드웨어

Handy와 같은 Rust(Tauri) 백엔드 + React·TypeScript 설정 UI 스택으로 새로 만들고, 엔진 부품은 Handy에서 가져온다(위 "구현 기반"). 지연 목표는 키를 뗀 뒤 1~2초다. 스트리밍으로 STT는 마지막 조각(0.2~0.4초 정도)만 남기고, 나머지는 LLM 정리 시간이다.

| 모듈 | 구현 | 출처 |
| --- | --- | --- |
| 앱 셸·설정 UI | Tauri 2, React + TypeScript | 새로 구현 (Handy와 같은 스택) |
| 단축키·오디오·VAD | `handy-keys`, `cpal`, `vad-rs`(Silero), `rubato` | 크레이트 의존 + Handy `audio_toolkit` 복사 |
| 로컬 STT | `transcribe-cpp`(Whisper·Qwen3-ASR GGUF), 자식 프로세스 격리 | 크레이트 의존 + Handy `engine_supervisor` 복사 |
| 스트리밍 전사 | `vad-rs` 쉼 감지로 조각 분리 + 백그라운드 전사 워커 | core에 새로 구현 |
| 사전 치환 | Rust `regex` 크레이트, 설정 DB의 사전(YAML로 가져오기·내보내기) | core에 새로 구현 |
| LLM 제공자 | `reqwest` 기반 OpenAI 호환·Anthropic 클라이언트, 로컬은 Ollama·llama.cpp 서버 | core에 새로 구현 |
| 포커스 앱 감지 | macOS `NSWorkspace`, Windows `GetForegroundWindow` ([설계](../design/text-insertion.md)) | 셸에 새로 구현 |
| 텍스트 입력 | 클립보드 붙여넣기 + 복원, `enigo` | 셸에 Handy `paste_tx` 복사 후 적응 |
| API 키 보관 | `keyring` 크레이트 (macOS Keychain, Windows 자격 증명 관리자) | 새로 구현 |
| 저장소 | SQLite(기록·수정 로그, 설정 DB: 기기 설정·사전·프로필, [D-27](../../adr/d-27-settings-store.md)), YAML(설정 가져오기·내보내기) | core에 새로 구현 |
| 권한 | macOS 마이크·접근성 | 셸에 새로 구현 (Handy 참고) |

모델 후보:

- STT: whisper-large-v3-turbo (기준선, 0.83GB), Qwen3-ASR-1.7B (한국어 단일어 벤치마크 최상위, transcribe-cpp 지원 확인). 한국어 전용 미세조정 모델은 영어 용어 인식에 불리해 제외한다. ([한국어 모델 비교](https://models.handy.computer/languages/ko))
- LLM: 로컬은 한국어에 강한 3~8B 인스트럭트 모델(Qwen, Gemma, EXAONE 계열, 개인용이라 비상업 라이선스도 가능), API는 각 사의 빠른 소형 등급 모델. 자세한 설정은 "LLM 제공자 설정" 참고.

하드웨어 기준([D-03](../../adr/d-03-hardware.md) 임시 확정): Apple Silicon 16GB 이상 또는 VRAM 8GB 이상 NVIDIA GPU. 메모리 사용량은 STT 1~2GB, 4B LLM(4비트 양자화) 약 3GB로 잡는다. GPU 백엔드는 macOS Metal, Windows Vulkan이 기본이고 Windows CUDA는 지연 비교 후 선택한다.

## 평가 방법

공개 벤치마크는 내 한영 혼용 발화를 대변하지 못하므로, 내 목소리로 만든 평가 세트를 기준으로 모든 선택을 한다. 세부 구성과 채점 도구는 [평가 세트와 채점 도구](../design/evaluation.md)에 있다.

- 평가 세트: 평소 개발하며 할 법한 발화 50개(dev 40, holdout 10)를 의도 카드를 보고 녹음하고, 말한 그대로와 원하는 결과 두 가지 정답을 적는다. 고정해 두고 같은 세트로 계속 비교한다.
- 지표: STT·최종 CER, 단계별 영어 용어 정확도, 과잉 복원율, 답변·요약 실패, 말투 유지율, 키를 뗀 뒤 입력까지의 지연. 목표값은 [D-14](../../adr/d-14-evaluation.md)에 있다.
- 비교 대상: STT 모델, STT 프롬프트, 사전, LLM과 프롬프트 조합을 바꿀 때마다 같은 세트로 측정한다.
- 보조 데이터: 공개 한영 혼용 벤치마크 [HiKE](https://github.com/ThetaOne-AI/HiKE)를 일반 성능 확인용으로 쓴다.

## 단계별 로드맵

수정 로그 수집은 1단계부터 넣어 둔다. 진행 순서는 [D-47](../../adr/d-47-feature-first-roadmap.md)이 정한다: 3단계의 기능 부분(앱에서 LLM 정리) → 4 → 5 → 6 → 8 → 9단계를 먼저 하고, 정확도 작업(2단계, 3단계의 프롬프트 튜닝, 7단계)은 그 뒤에 한다. 아래 번호는 범위를 가리키는 이름이고 진행 순서가 아니다. (D-47 이전 규칙: 「각 단계는 앞 단계가 평가 세트에서 개선을 보인 뒤 진행한다」)

4단계 뒤 남은 기능 작업은 [D-53](../../adr/d-53-two-track-roadmap.md)이 두 트랙으로 나눈다. 실제 앱 확인에 사용자 음성이 필요한 음성 트랙은 5단계 → 6단계, 시험·CLI·평가 오디오로 확인이 끝나는 무음 트랙은 이월 정리 → 원격 연결(원격 STT 제공자와 STT 체인, 원격 LLM 주소. [2단계](phase2.md)의 단계별 원격에서 앞당김) → 8단계 → 9단계다. 무음 트랙 기능의 실제 앱 확인 중 음성이 필요한 부분은 판단 기록의 「음성 확인 묶음」으로 음성 트랙에 넘긴다. 정확도 작업은 두 트랙이 모두 끝난 뒤다. 두 트랙 뒤에는 데스크톱 UI 재설계([D-68](../../adr/d-68-desktop-ui-redesign.md))를 먼저 하고, 정확도 작업은 그동안 보류다(다시 여는 때는 재설계 뒤 사용자가 정한다).

1~9단계는 macOS만 대상으로 한다. 완료 조건·수동 확인·평가에 Windows를 넣지 않는다. Windows 지원은 9단계 뒤 [2단계](phase2.md)의 모바일 앱과 함께 한다([D-40](../../adr/d-40-defer-windows-support.md)). 이미 있는 Windows 코드와 설계는 그대로 두고, CI가 Windows 컴파일만 확인한다.

1. 기본 앱: core 크레이트와 데스크톱 셸 골격, 첫 실행 안내([D-23](../design/onboarding.md))와 모델 받기([D-22](../design/models.md)), `talkloft` CLI(`eval`, 읽기 전용 `traces`), 트레이스 기록, Handy에서 가져온 모듈과 transcribe-cpp로 녹음·VAD·whisper-large-v3-turbo 전사, 단축키와 붙여넣기, 녹음 상태와 프로필을 보여 주는 플로팅 알약 UI, 수정 로그 저장, VAD 조각 스트리밍 전사 적용.
2. 용어 처리: LLM 복원 프롬프트와 정규식 치환 사전을 먼저 적용하고, `ko` 고정과 STT 용어 힌트는 평가 세트로 효과를 확인한 뒤 넣는다.
3. LLM 정리: 로컬 LLM과 프론티어 API 제공자 연결, 폴백 설정, 프롬프트 층 구조, 받아쓴 문장 50~100개로 프롬프트 튜닝, 짧은 발화 우회. `replay`는 8단계 플레이그라운드의 첫 작업(A)에서 만든다([D-56](../../adr/d-56-playground-scope.md)).
4. 앱별 프로필: 포커스 앱 감지와 세 가지 프로필.
5. 미리보기 편집: 플로팅 UI에서 정리 결과를 문장 단위로 보여 주고, 조각별 고치기·원문 되돌리기·다시 말하기 후 입력.
6. 선택 텍스트: 선택 텍스트를 맥락으로 넣는 받아쓰기, `edit_selection` 단축키로 선택 텍스트를 말로 고치는 명령 편집.
7. 개인화: 수정 로그(미리보기 편집 포함) 기반 사전·few-shot 자동 갱신.
8. 플레이그라운드: 에이전트(MCP·CLI·스킬)로 트레이스 확인, 변형 비교, 프롬프트 지침 제안·적용·롤백, 프롬프트 팩.
9. 통계 대시보드: 사용량, 절약한 시간, 품질·속도·비용 추이.

## 리스크와 미결 사항

| 리스크 | 대응 |
| --- | --- |
| LLM이 받아쓴 내용을 요청으로 착각해 답변함 | 입력을 태그로 감싸 "정리 대상"임을 명시, temperature 0, 출력 검사(길이 비율, 영어 용어 보존)에 걸리면 다음 제공자나 원문으로 ([설계](../design/cleanup-prompt.md)) |
| STT 무음 구간 환각 (유령 문장) | VAD로 앞뒤 무음 제거 |
| 프롬프트가 길어지면 오히려 환각 증가 | 자주 틀리는 용어 위주로 제한, 나머지는 사전으로 처리 |
| 클립보드 붙여넣기가 기존 클립보드를 덮어씀 | 대상 앱의 읽기 영수증을 받은 뒤 원래 내용 복원 ([설계](../design/text-insertion.md)) |
| 스트리밍 조각 경계에서 단어가 잘리거나 문맥이 끊김 | VAD 쉼 지점에서만 자르고, 앞 조각 텍스트를 다음 조각의 프롬프트로 전달 |

미결 사항은 [결정 로그](../../adr/readme.md)에서 관리한다.
