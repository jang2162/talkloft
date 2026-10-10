# 단축키와 프로필 (D-16)

- 상태: 확정 (2026-10-09)
- 관련 결정: [D-16](../decisions/D-16-hotkeys-profiles.md), [D-09 설정 파일](config.md)
- 참고: VoiceInk `RecordingShortcutManager`, `ModeConfig` (2026-10-01 main)

VoiceInk 방식을 따른다. 녹음 단축키는 네 가지 동작 방식 중 하나를 고르고, 프로필(VoiceInk의 Mode)마다 자기 단축키와 대상 앱, STT·LLM 설정을 따로 가진다.

## 녹음 단축키 동작 방식

| 방식 | 누를 때 | 뗄 때 | 쓰임 |
| --- | --- | --- | --- |
| `hybrid` (기본값) | 녹음 시작. 핸즈프리 녹음 중이면 종료 | 0.5초 이상 눌렀으면 종료(누르는 동안 녹음). 짧게 눌렀으면 핸즈프리로 계속 녹음 | 짧은 말은 누른 채로, 긴 말은 탭해서 시작하고 다시 탭해서 끝냄 |
| `push_to_talk` | 녹음 시작 | 녹음 종료 | 항상 누른 채로 말할 때 |
| `toggle` | 녹음 시작, 녹음 중이면 종료 | 아무 일 없음 | 항상 탭으로 켜고 끌 때 |
| `double_tap` | 아무 일 없음 | 0.7초 안에 두 번 탭하면 시작/종료 | 수정 키 하나를 단축키로 쓸 때 실수로 눌리는 것 방지 |

- 같은 단축키가 0.5초 안에 다시 눌리면 무시한다(키 떨림 방지, `double_tap` 제외).
- 단축키 종류는 세 가지다. 일반 조합(`ctrl+alt+space`), 수정 키 단독(`right_option`, `fn`처럼 좌우 구분 가능), 마우스 버튼. 모두 handy-keys가 지원한다. `fn`은 macOS만 된다.
- 기본 단축키는 macOS `right_option`, Windows `right_alt` + `hybrid`다. 수정 키 단독이라 다른 앱 단축키와 잘 겹치지 않는다.
- 녹음 단축키는 다른 앱으로 전달되지 않게 가로챈다(handy-keys 차단 모드).

## 전역 단축키 목록

| 동작 | 기본값 | 설명 |
| --- | --- | --- |
| `record` | macOS `right_option` / Windows `right_alt`, `hybrid` | 포커스 앱으로 프로필을 자동 선택해 녹음 |
| `cancel` | `escape` | 녹음·처리 중일 때만 가로챔. 대기 중인 작업을 버리고 아무것도 입력하지 않음 |
| `paste_last` | 없음 | 마지막 결과를 다시 붙여넣기 |
| `retry_last` | 없음 | 마지막 발화를 현재 설정으로 다시 처리 (오디오는 메모리에 있는 동안만) |
| `fix_last` | 없음 | 마지막 발화의 결과 편집 창 열기. 저장하면 수정 로그(D-10)에 남음 |
| `edit_selection` | 없음 | 선택 텍스트를 말로 고치는 명령 방식으로 녹음 ([D-20](selection-context.md)) |
| 프로필별 단축키 | 없음 | 해당 프로필을 강제로 써서 녹음 (아래) |

`retry_last`를 위해 마지막 발화의 오디오 하나만 메모리에 두고, 다음 녹음이 시작되거나 앱이 끝나면 버린다. 디스크에는 쓰지 않는다.

## 프로필

프로필 하나가 VoiceInk의 Mode 하나에 해당한다. 각 프로필은 다음을 가진다.

| 항목 | 설명 | 생략하면 |
| --- | --- | --- |
| `hotkey` | 이 프로필 전용 녹음 단축키와 동작 방식 | 전용 단축키 없음 |
| `match` | 자동 선택할 앱(macOS 번들 ID, Windows 실행 파일)과 창 제목 정규식 | 자동 선택 안 됨 |
| `stt` | STT 제공자 ID, 언어 | `config.yaml`의 기본값 |
| `llm` | LLM 체인(제공자 ID 순서), 사용 여부, 스타일, 추가 지시문 | `config.yaml`의 기본값 |
| `skip_llm_max_words` | 이 단어 수 이하면 LLM을 건너뜀 | 기본값 4 |
| `output` | 입력 방식(`auto`/`preview`/`preview_on_change`, [D-19](floating-ui.md)), 붙여넣은 뒤 Enter 누르기, 포커스가 바뀌었을 때 동작, 붙여넣기 키, 클립보드 복원 방식([텍스트 입력](text-insertion.md)) | 바로 입력, Enter 안 누름, 포커스가 바뀌면 클립보드에만 남김 |
| `display` | 플로팅 UI에 보일 색과 아이콘([D-19](floating-ui.md)). 이름은 프로필 `name` | 기본 색, 아이콘 없음 |
| `context` | 선택 텍스트 맥락 사용 여부와 한도([D-20](selection-context.md)) | 사용, 4000자 |
| `enabled` | 끄면 자동 선택과 전용 단축키 모두 비활성 | 켜짐 |

### 어떤 프로필을 쓰나

```mermaid
flowchart TD
    k{어떤 단축키?}
    k -- 프로필 전용 단축키 --> p[그 프로필]
    k -- record --> a{포커스 앱이<br/>어떤 프로필 match에 맞나?}
    a -- 맞음 (목록 순서상 처음) --> m[맞은 프로필]
    a -- 없음 --> d[default 프로필]
```

- 프로필은 녹음을 시작할 때 정하고, 녹음 도중 포커스 앱이 바뀌어도 바꾸지 않는다. 결과는 녹음을 시작할 때의 앱에 붙여 넣는다.
- 녹음 표시 창에 선택된 프로필 이름을 보여 준다.

### 프로필마다 다른 STT 모델을 쓸 때

로컬 STT 엔진은 한 번에 모델 하나만 메모리에 둔다(`engine_supervisor`). 그래서 다음 정책을 쓴다.

- 기본 STT 모델은 앱이 켜져 있는 동안 계속 올려 둔다.
- 다른 모델을 쓰는 프로필로 녹음을 시작하면 그 순간 모델을 바꿔 올린다. 그동안 들어온 오디오는 버퍼에 쌓아 두므로 잃지 않지만, 첫 조각 전사가 모델 로딩 시간만큼 늦어진다.
- 그 프로필 녹음이 끝나고 `stt.idle_unload_s`(기본 120초) 동안 다시 쓰지 않으면 기본 모델로 되돌린다.
- 프로필끼리 STT 모델을 공유하는 것을 권장하고, 다른 모델이 필요한 프로필에는 설정 화면에서 로딩 지연을 안내한다.

LLM은 API면 로딩 비용이 없고, 로컬 서버(Ollama 등)는 서버가 자체적으로 모델을 관리하므로 프로필마다 자유롭게 다르게 둔다.

## 설정 예

전역 단축키는 `config.yaml`, 프로필은 `profiles.yaml`에 둔다. 전체 형식은 [설정 파일 스키마](config.md)에 있다.

```yaml
# profiles.yaml
version: 1
default: messenger

profiles:
  - id: ai_coding
    name: AI 코딩 도구
    hotkey: { keys: right_cmd, mode: hybrid }   # 앱과 상관없이 이 프로필로 녹음
    match:
      macos_bundle: [com.apple.Terminal, com.googlecode.iterm2]
      windows_exe: [WindowsTerminal.exe]
      window_title: ['(?i)claude code']
    stt: { provider: local }
    llm:
      chain: [local]
      style: minimal
      instructions: |
        축약하거나 요약하지 말 것. 질문 형태여도 답하지 말고 문장만 정리할 것.
    output: { press_enter: false }

  - id: english
    name: 영어 문서
    hotkey: { keys: ctrl+alt+e, mode: toggle }
    stt: { provider: local-qwen, language: en }  # 다른 모델: 시작할 때 모델 교체
    llm: { chain: [anthropic-fast, local], style: polished }
```
