# 단축키와 프로필 (D-16)

- 상태: 확정 (2026-10-09)
- 관련 결정: [D-16](../../adr/d-16-hotkeys-profiles.md), [D-28](../../adr/d-28-profiles-dictionary-stt-timeout.md), [D-31](../../adr/d-31-hotkeys-paste-behavior.md), [D-36](../../adr/d-36-settings-recovery-export-typing-keys.md), [D-09 설정](config.md)
- 참고: VoiceInk `RecordingShortcutManager`, `ModeConfig` (2026-10-01 main)

VoiceInk 방식을 따른다. 녹음 단축키는 네 가지 동작 방식 중 하나를 고르고, 프로필(VoiceInk의 Mode)마다 자기 단축키와 대상 앱, STT·LLM 설정을 따로 가진다.

## 녹음 단축키 동작 방식

| 방식 | 누를 때 | 뗄 때 | 쓰임 |
| --- | --- | --- | --- |
| `hybrid` (기본값) | 녹음 시작. 핸즈프리 녹음 중이면 종료 | 0.5초 이상 눌렀으면 종료(누르는 동안 녹음). 짧게 눌렀으면 핸즈프리로 계속 녹음 | 짧은 말은 누른 채로, 긴 말은 탭해서 시작하고 다시 탭해서 끝냄 |
| `push_to_talk` | 녹음 시작 | 녹음 종료 | 항상 누른 채로 말할 때 |
| `toggle` | 녹음 시작, 녹음 중이면 종료 | 아무 일 없음 | 항상 탭으로 켜고 끌 때 |
| `double_tap` | 아무 일 없음 | 0.7초 안에 두 번 탭하면 시작/종료 | 수정 키 하나를 단축키로 쓸 때 실수로 눌리는 것 방지 |

- `hybrid`의 0.5초는 경계를 포함한다(정확히 0.5초 눌렀으면 뗄 때 종료).
- `double_tap`의 0.7초는 앞 탭을 뗀 때부터 다음 탭을 뗀 때까지다(경계 포함). 세 번째 탭은 앞 쌍에 이어지지 않고 새 쌍을 기다린다.
- 같은 단축키가 앞서 받아들인 누름에서 0.5초 안에 다시 눌리면 무시하고, 무시한 누름의 뗌도 무시한다(키 떨림 방지, `double_tap` 제외). 뗌을 남기면 `push_to_talk`이 떨림 뗌으로 녹음을 끝낸다.
- 단축키 종류는 세 가지다. 일반 조합(`ctrl+alt+space`), 수정 키 단독(`right_option`, `fn`처럼 좌우 구분 가능), 마우스 버튼. 모두 handy-keys가 지원한다. `fn`은 macOS만 된다. 수정 키 없는 F 키(`f13`)도 쓸 수 있다. 늘 등록되는 단축키가 받지 않는 키는 아래 「가로챈다」 항목에 있다.
- 설정 표기는 좌우를 앞에 쓴다(`right_option`). handy-keys 표기(`option_right`)로는 `talkloft-platform`이 옮겨 넘긴다. Windows에서 `right_cmd`는 오른쪽 Windows 키다. `+` 키 자체는 `shift+equal`로, 숫자패드 `+`는 `keypadplus`로 쓴다(`ctrl++`은 오류).
- 겹침 검사(설정 검증)는 표기를 정규화한 뒤 한 번의 누름에 함께 맞을 수 있는지로 판단한다. 대소문자와 `+` 순서를 무시하고, handy-keys 0.3.4가 같은 키로 읽는 별칭을 하나로 본다: `option`·`opt`=`alt`, `command`·`win`·`windows`·`super`·`meta`=`cmd`, `control`=`ctrl`, `function`=`fn`, `altgr`=`right_alt`, `esc`=`escape`, `return`=`enter`, `backspace`=`delete`(앞으로 지우기는 `del`=`forwarddelete`), `=`·`equals`=`equal`, `num1`=`1` 등. 좌우는 설정 표기의 접두(`right_option`)와 handy-keys 표기의 접미(`option_right`, `optionright`, `ropt`)를 모두 읽고 유지한다(`right_option`=`right_alt`). 한 표기에 왼쪽과 오른쪽이 함께 있으면 handy-keys처럼 좌우 없는 것으로 본다. 별칭 목록은 `talkloft_config::hotkey`가 정본이고 platform의 `config_aliases_agree_with_handy_keys` 시험이 handy-keys와 대조한다. 꺼진 프로필은 빼고 기기별 덮어쓰기(`hotkeys.profiles.<id>`)는 반영한다.
    - 함께 눌리면 오류다. 같은 조합 말고도 좌우를 쓰지 않은 수정 키는 왼쪽·오른쪽 키에 모두 맞으므로 `alt+space`와 `right_alt+space`도 겹친다. 왼쪽과 오른쪽을 동시에 누르는 것은 치지 않아 `left_alt+space`와 `right_alt+space`는 겹치지 않는다.
    - 수정 키만 쓴 단축키는 수정 키를 누르는 순간 눌리므로, 그 수정 키가 다른 단축키에 들어 있으면(`right_option`과 `right_option+1`, `ctrl`과 `ctrl+shift`) 다른 단축키를 누르는 도중에 먼저 눌린다. 이것은 경고다. 수정 키만 쓴 쪽이 좌우를 정했고 다른 쪽이 좌우를 쓰지 않았으면(macOS 기본 `right_option`과 `ctrl+alt+e`) 반대쪽 키로 누르면 되므로 알리지 않는다.
    - 등록(handy-keys)이 읽지 못할 것이 확실한 표기는 설정 검증이 오류로 거부한다: 수정 키 밖의 키가 둘 이상(`a+b`), 좌우를 붙인 `fn`(`right_fn`), `plus`(숫자 자판의 +는 `keypadplus`, 본 자판의 +는 `shift+equal`). 그 밖에 handy-keys가 모르는 이름은 등록이 알린다.
- 기본 단축키는 macOS `right_option` + `hybrid`, Windows `ctrl+alt+space` + `hybrid`다(D-31). macOS는 수정 키 단독이라 다른 앱 단축키와 잘 겹치지 않는다. Windows는 한국어 키보드에서 오른쪽 Alt·오른쪽 Ctrl이 한/영(VK_HANGUL)·한자(VK_HANJA)로 들어올 수 있고 handy-keys의 Windows 키 표에 두 키가 없어, 수정 키 단독이 아닌 일반 조합을 임시 기본으로 둔다. Ctrl+Windows 키처럼 수정 키끼리의 조합은 Windows 시스템 단축키(가상 데스크톱 전환 등)의 앞부분이라 기본으로 쓰지 않는다. AltGr를 쓰는 배열(독일어 등)에서는 Ctrl+Alt가 AltGr로 읽혀 이 키가 AltGr+Space가 될 수 있다. 한국어 배열은 AltGr를 쓰지 않는다. 한국어 키보드에서 `right_alt`가 눌리는지 확인하고, 막히면 handy-keys 상류에 두 키 지원을 제안한다. 지원이 들어오면 Windows 기본 키를 다시 정한다.
- 등록된 단축키는 모두 다른 앱으로 전달되지 않게 가로챈다(handy-keys 차단 모드). 그래서 `cancel` 밖의 늘 등록되는 단축키(녹음, `paste_last`·`retry_last`·`fix_last` 등)는 수정 키 없는 입력 키와 Shift만 붙인 입력 키를 받지 않는다(D-36). 글자·숫자·`space`·`enter`·`tab`·`backspace`와 그 Shift 조합을 쓰면 어느 앱에서도 그 글자·키를 칠 수 없기 때문이다.
    - 받는 것: 일반 조합(Shift 밖의 수정 키가 있는 것), 수정 키 단독, 수정 키 없는 F 키, 마우스 가운데·옆 단추. 마우스 왼쪽·오른쪽 단추는 Shift 밖의 수정 키 없이 쓰지 않는다.
    - `cancel`은 녹음·처리 중에만 등록되므로 예외다(`escape`·`end`).
    - 판정은 `talkloft_config::hotkey::typing_key_refusal` 한 곳이 한다. 설정 검증(가져오기·쓰기 경로·설정 DB 읽기)이 이것으로 `cancel` 밖의 늘 등록되는 단축키(`edit_selection` 포함)와 프로필 단축키(`profiles[].hotkey`, `hotkeys.profiles.<id>`)를 거부한다. 꺼진 프로필의 단축키도 거부한다(켜는 순간 등록된다). 겹침 검사와 따로 보므로 겹치면서 입력 키이면 오류가 둘이다. 설정 화면과 첫 실행 안내는 저장하기 전에 `talkloft_platform::hotkey::record_key_refusal`(누른 키를 설정 표기로 옮겨 같은 판정을 부른다)로 거부한다. 거부 이유는 칸과 상관없이 같은 문구(「늘 등록되는 단축키」)다.
    - 수정 키·마우스 단추 별칭은 handy-keys가 읽는 이름을 따르고, 모르는 이름은 입력 키로 본다(틀려도 거부 쪽이다). 표기가 틀린 것(빈 칸, 키가 둘)은 판정하지 않고 표기 검사와 등록이 알린다. handy-keys를 올리면 config의 별칭 목록과 platform의 대조 시험(`record_key_refusal_agrees_with_handy_keys_aliases`)을 새 판의 별칭에 맞춘다.
    - 설정 DB를 읽을 때도 같은 검증을 지나므로, 입력 키가 저장된 설정 DB는 시작할 때 「읽지 못함(내용 오류)」이다([설정](config.md) 「시작할 때 설정 DB를 읽지 못하면」). 앱이 그 값을 고치지 않는다(D-27).

설정을 다시 읽어 단축키 목록이 같으면 다시 등록하지 않는다. 녹음·처리 중에 바뀐 목록은 그 녹음·처리가 끝난 뒤 등록한다. 단축키 칸을 기록하는 동안(설정 화면·첫 실행 안내)에는 전역 단축키를 모두 풀어 두고 그동안 바뀐 목록은 등록하지 않는다. 기록이 끝나면 그때 설정의 목록 하나만 등록한다(그때 녹음·처리 중이면 그것이 끝난 뒤). 등록을 바꿀 때 동작·키·방식이 같은 단축키는 내리지 않고 누름 상태를 이어 간다.

단축키 명령은 눌림·뗌을 받은 순간의 시각을 가진다. `hybrid` 0.5초 판정과 키를 뗀 시각(LLM 예산·`latency_ms`)은 이 시각으로 잰다.

다른 앱이 키를 쥐고 있어 등록이 거절된 단축키는, 설정을 다시 읽거나 화면에서 『다시 시도』를 누르면 목록이 같아도 다시 등록을 시도한다. 이미 등록된 단축키는 내리지 않는다. 표기 오류는 다시 시도하지 않는다.

## 녹음 중 미디어

녹음하는 동안 재생 중인 미디어를 `audio.media_during_recording` 대로 다룬다([D-89](../../adr/d-89-media-during-recording.md), macOS 만). OS 호출은 `talkloft-platform` 의 `media`, 흐름은 데스크톱 앱의 `media` 모듈이다.

| 값 | 녹음이 시작되면 | 녹음이 끝나면 |
| --- | --- | --- |
| `keep` (기본값) | 아무것도 하지 않는다(OS 를 부르지 않는다) | 아무것도 하지 않는다 |
| `pause` | 현재 미디어가 재생 중이면 일시 정지하고, 정지로 바뀐 것을 확인한다 | 확인한 그 앱이 아직 현재 미디어이고 멈춰 있을 때만 다시 튼다 |
| `lower_volume` | 기본 출력 장치의 볼륨을 원래의 20% 로 낮춘다 | 그 장치의 지금 값이 낮춘 값이면 원래 값으로 되돌린다 |

- 대상은 마이크를 여는 녹음이다: 받아쓰기, 명령 방식, 다시 말하기, 플레이그라운드 녹음. 설정 화면·첫 실행 안내의 음량 막대와 마이크를 열지 않는 `retry_last` 는 아니다.
- 설정은 녹음을 시작할 때 읽는다. 녹음 중에 바꿔도 되돌리기는 시작할 때 한 일을 따른다.
- 마이크가 열린 뒤에 적용한다. 열지 못한 녹음은 미디어를 건드리지 않는다.
- 되돌리기는 녹음에 붙은 가드가 놓일 때 한 번 한다. 정지·취소·장치 끊김·명령 거절·다시 말하기의 끝과 패닉이 모두 여기를 지난다. 끝나는 자리마다 되돌리기를 부르지 않는다. STT·LLM·붙여넣기는 기다리지 않는다.
- OS 호출은 작업 스레드 하나가 보낸 차례대로 한다. 앞 녹음의 되돌리기가 끝난 뒤에 다음 녹음을 적용하므로, 곧바로 이어 녹음해도 다시 멈춘다. 녹음의 시작과 정지는 이 스레드를 기다리지 않는다.
- 일시 정지는 모르면 하지 않는다. 재생 상태를 읽지 못했거나(시간 제한 2초), 앱을 알 수 없거나, 읽는 사이 녹음이 끝났으면 명령을 보내지 않는다. 멈춘 것을 확인하지 못했으면 다시 틀지 않는다.
- 볼륨을 쓸 수 없는 장치, 음소거, 이미 0 이면 아무것도 하지 않는다. 다른 방식으로 바꾸지 않는다. 녹음 중 사용자가 볼륨을 바꿨으면(지금 값과 낮춘 값의 차이가 0.01 을 넘으면) 그대로 둔다.
- 볼륨을 낮추기 전에 데이터 폴더의 `lowered-volume.json` 에 장치 UID·원래 값·낮춘 값을 쓰고, 되돌리면 지운다. 쓰지 못하면 낮추지 않는다. 남아 있으면(앱이 죽음, 장치를 뽑음) 다음 시작과 다음 낮추기가 같은 규칙으로 되돌린다.
- 앱이 끝나거나 다시 시작할 때(`RunEvent::Exit`) 되돌리기를 3초까지 기다린다.
- 실패는 받아쓰기를 막지 않고 경고 로그만 남긴다. 로그에 앱 ID·장치 UID·재생 정보를 남기지 않는다.

## 전역 단축키 목록

| 동작 | 기본값 | 설명 |
| --- | --- | --- |
| `record` | macOS `right_option` / Windows `ctrl+alt+space`, `hybrid` | 포커스 앱으로 프로필을 자동 선택해 녹음 |
| `cancel` | `escape` | 녹음·처리 중이거나 미리보기 패널이 열려 있고 키를 잃었을 때만 가로챔. 대기 중인 작업을 버리고 아무것도 입력하지 않음(패널은 보기 모드의 `Esc`와 같게 닫음) |
| `paste_last` | 없음 | 마지막 결과를 다시 붙여넣기 |
| `retry_last` | 없음 | 마지막 발화를 현재 설정으로 다시 처리 (오디오는 메모리에 있는 동안만) |
| `fix_last` | 없음 | 마지막 발화의 결과 편집 창 열기. 저장하면 수정 로그(D-10)에 남음 |
| `edit_selection` | 없음 | 선택 텍스트를 말로 고치는 명령 방식으로 녹음 ([D-20](selection-context.md)) |
| 프로필별 단축키 | 없음 | 해당 프로필을 강제로 써서 녹음 (아래) |

`retry_last`를 위해 마지막 발화의 오디오 하나만 메모리에 두고, 다음 녹음이 시작되거나 앱이 끝나면 버린다. 디스크에는 쓰지 않는다.

녹음 중에 취소한 녹음은 남기지 않는다(취소는 녹음을 버리는 것이다). 처리 중에 취소한 발화의 오디오는 남아 다시 처리할 수 있다. 다시 처리할 오디오가 없으면(앱을 다시 켰거나 녹음 중에 취소했으면) 알약에 알린다. 녹음 중에 누르면 알리지 않고 무시한다. `retry_last`로 다시 처리하는 중에 또 누르면 무시한다(오디오 복사본도 만들지 않는다, D-31). 보통 받아쓰기를 처리하는 중에 누른 `retry_last`는 막지 않는다. 연달아 누르면 같은 텍스트가 여러 번 붙기 때문이다.

- 단축키 값은 `escape`처럼 키 표기만 쓰거나 `{ keys, mode }`로 쓴다. `null`이나 `keys: null`은 단축키 없음이다.
- `cancel`은 녹음·처리 중이거나 미리보기 패널이 열려 있고 패널이 키를 잃었을 때만 등록한다([D-59](../../adr/d-59-global-cancel-closes-the-preview-panel.md)). 늘 등록하면 모든 앱에서 Esc가 막힌다. 패널이 키를 가진 동안 등록하면 패널의 모드별 `Esc`와 한글 조합 `Esc`를 삼킨다. 녹음 중 `Tab`(이번만 미리보기)은 녹음·처리 중에만 등록하고 패널만 열렸을 때는 등록하지 않는다(platform `HotkeyBusy`).
- handy-keys는 막기 모드라 등록된 단축키는 다른 창·패널에 가지 않는다. 등록 범위를 넓힐 때는 그 키를 앱의 창이 다른 뜻으로 쓰는지 본다.
- 녹음이 아닌 동작(`paste_last`, `retry_last`, `fix_last`)은 누를 때 한 번 실행한다.
- 미리보기 패널이 열린 동안 `paste_last`·`retry_last`는 거절하고 알약에 알리고, 녹음 단축키(전용 단축키 포함)는 고른 조각의 다시 말하기가 된다([D-61](../../adr/d-61-preview-reclean-and-respeak.md), 패널이 키를 잃어도 같다). `cancel`은 패널을 취소하고 다른 녹음·처리는 끊지 않는다 — 패널 안의 다시 말하기·다시 정리 중이면 그 작업만 멈춘다(D-61)([플로팅 UI](floating-ui.md) 「포커스 처리」, [D-52](../../adr/d-52-preview-cancel-keeps-result.md)). 패널이 키를 잃어도 `cancel`로 닫을 수 있고, 패널이 키를 가진 동안은 패널의 `Esc`가 모드대로 동작한다([D-59](../../adr/d-59-global-cancel-closes-the-preview-panel.md)).
- `paste_last`·`fix_last`의 「마지막 결과」는 최근 발화 50개 중 `final_text`가 있는(입력했거나 클립보드에 남긴) 가장 최근 발화다. 취소·실패 발화는 고칠 결과가 없어 건너뛴다. 미리보기에서 `Esc`로 취소한 발화는 `final_text`에 패널의 결과가 있어 고른다([D-52](../../adr/d-52-preview-cancel-keeps-result.md)). 텍스트는 그 발화의 가장 최근 수정(`correction`), 없으면 `final_text`다.
- `paste_last`는 지금 앞에 있는 앱에 프로필 없는 기본 출력 설정(Cmd+V·Ctrl+V, Enter 안 누름)으로 붙여넣는다.
- `retry_last`는 오디오를 지금 설정(VAD·STT·사전·프로필 설정)으로 다시 처리해 **새 발화**로 기록하고 입력한다. 프로필은 원래 발화의 프로필 ID 를 지금 `profiles.yaml` 에서 다시 찾고, 없거나 꺼졌으면 누른 순간 앞에 있는 앱으로 다시 고른다. 붙여넣기는 보통 받아쓰기와 같은 규칙(규칙 7, 붙여넣기 직렬화, 취소)을 따르고, 규칙 7 의 「녹음을 시작한 앱」은 `retry_last` 를 누른 순간 앞에 있던 앱이다.

## 프로필

프로필 하나가 VoiceInk의 Mode 하나에 해당한다. 각 프로필은 다음을 가진다.

| 항목 | 설명 | 생략하면 |
| --- | --- | --- |
| `name` | 녹음 알약에 보일 이름 | `id` |
| `hotkey` | 이 프로필 전용 녹음 단축키와 동작 방식 | 전용 단축키 없음 |
| `match` | 자동 선택할 앱(macOS 번들 ID, Windows 실행 파일)과 창 제목 정규식 | 자동 선택 안 됨 |
| `stt` | STT 제공자 ID, 언어 | `config.yaml`의 기본값 |
| `llm` | LLM 체인(제공자 ID 순서), 사용 여부, 스타일, 추가 지시문 | 사용(켜짐), 체인은 `config.yaml`의 기본값, 스타일은 `minimal` |
| `skip_llm_max_words` | 이 단어 수 이하면 LLM을 건너뜀 | 기본값 4 |
| `output` | 입력 방식(`auto`/`preview`/`preview_on_change`, [D-19](floating-ui.md)), 붙여넣은 뒤 Enter 누르기, 포커스가 바뀌었을 때 동작, 붙여넣기 키, 클립보드 복원 방식([텍스트 입력](text-insertion.md)) | 바로 입력, Enter 안 누름, 포커스가 바뀌면 클립보드에만 남김 |
| `display` | 플로팅 UI에 보일 색과 아이콘([D-19](floating-ui.md)). 이름은 프로필 `name` | 기본 색, 아이콘 없음 |
| `context` | 선택 텍스트 맥락 사용 여부와 한도([D-20](selection-context.md)) | 사용, 4000자 |
| `enabled` | 끄면 자동 선택, 전용 단축키, `default` 모두에서 빠진다 | 켜짐 |

### 어떤 프로필을 쓰나

```mermaid
flowchart TD
    k{어떤 단축키?}
    k -- 프로필 전용 단축키 --> p[그 프로필]
    k -- record --> a{포커스 앱이<br/>어떤 프로필 match에 맞나?}
    a -- 맞음 (목록 순서상 처음) --> m[맞은 프로필]
    a -- 없음 --> d{default 프로필이<br/>있고 켜져 있나?}
    d -- 예 --> dp[default 프로필]
    d -- 아니오 --> np["프로필 없이<br/>config.yaml 기본값"]
```

- `default`가 없거나 꺼졌으면 프로필 없이 기본값(STT `stt.default`·`stt.language`, LLM `llm.chain`·스타일 `minimal`, 출력은 바로 입력·Enter 안 누름·포커스가 바뀌면 클립보드에만)으로 녹음한다. 목록의 다른 프로필을 대신 쓰지 않는다(D-28). 목록 순서를 바꿨다고 아무 앱에서의 출력 설정이 조용히 바뀌면 안 되기 때문이다.

- 프로필은 녹음을 시작할 때 정하고, 녹음 도중 포커스 앱이 바뀌어도 바꾸지 않는다. 결과는 녹음을 시작할 때의 앱에 붙여 넣는다.
- 녹음은 한 번에 하나다. 녹음 중에는 다른 녹음 단축키를 무시하고, 시작한 단축키나 `cancel`로만 끝낸다. 다른 단축키로 끝내게 하면 프로필이 섞인다.
- 녹음 표시 창에 선택된 프로필 이름을 보여 준다.
- Android 에는 전용 단축키 대신 키보드의 프로필 칩이 있고, 칩으로 고른 프로필은 그 입력 칸에서만 쓴다. 앱 매칭은 입력 대상 패키지(`EditorInfo.packageName`)를 `match.android_package` 와 비교한다([D-75](../../adr/d-75-android-ime-app.md)).

### 프로필마다 다른 STT 모델을 쓸 때

로컬 STT 엔진은 한 번에 모델 하나만 메모리에 둔다(`engine_supervisor`). 그래서 다음 정책을 쓴다.

- 기본 STT 모델은 앱이 켜져 있는 동안 계속 올려 둔다.
- 다른 모델을 쓰는 프로필로 녹음을 시작하면 그 순간 모델을 바꿔 올린다. 그동안 들어온 오디오는 버퍼에 쌓아 두므로 잃지 않지만, 첫 조각 전사가 모델 로딩 시간만큼 늦어진다.
- 그 프로필 녹음이 끝나고 `stt.idle_unload_s`(기본 120초) 동안 다시 쓰지 않으면 기본 모델로 되돌린다.
  - 「녹음이 끝나고」는 그 녹음의 전사까지 끝난 때다. 그 모델로 전사 중인 녹음이 있는 동안에는 되돌리지 않고, 그 전사가 끝난 때부터 잰다. 되돌리기는 데스크톱 앱이 한다(올라간 모델 상태를 앱이 가진다).
- 프로필끼리 STT 모델을 공유하는 것을 권장하고, 다른 모델이 필요한 프로필에는 설정 화면에서 로딩 지연을 안내한다.
- STT 방식([D-55](../../adr/d-55-remote-stt-and-stt-chain.md))은 기기 설정 `stt.mode`가 기본이고 프로필 `stt.mode`가 덮어쓴다. 프로필의 STT 모델과 방식은 따로 덮어쓰는 두 칸이다. 위 정책은 방식에 따라 이렇게 갈린다.
  - 「기본 STT 모델」을 늘 올려 두는 것은 기본 방식(기기 설정 `stt.mode`)이 `local`일 때다. 기본 방식이 원격이면 앱은 아무 모델도 미리 올리지 않는다.
  - 녹음을 시작한 프로필의 방식이 `local`이면 그 모델로 바꿔 올린다(위 교체 정책. 기본 방식이 원격이면 기본 모델이라도 올려 두지 않았으므로 첫 조각이 늦다). 방식이 원격 먼저면 원격이 실패해 이 기기 칸에 처음 올 때만 그 모델을 올린다. 원격만이면 올리지 않는다.
  - 「기본 모델로 되돌린다」는 기본 방식이 `local`일 때다. 기본 방식이 원격이면 같은 타이머(`stt.idle_unload_s`)로 올라간 모델을 내린다([모델 관리](models.md) 「올리기와 준비 운전」).
  - 원격 서버는 기기에 하나(`stt.remote`)이고 원격 칸에는 로딩 비용이 없다. 프로필마다 원격 먼저·원격만을 섞어도 원격 쪽은 서로 영향이 없다.
  - 받아쓰기 흐름은 프로필의 경로를 「STT 경로 이름」(`remote>local` 꼴) 하나로 받는다. 경로 이름의 이 기기 쪽이 이 기기 모델의 제공자 ID라 위의 올리기·교체·되돌리기가 그 이름으로 돈다([제공자 인터페이스](providers.md) 「STT 방식과 체인」).

LLM은 API면 로딩 비용이 없고, 로컬 서버(Ollama 등)는 서버가 자체적으로 모델을 관리하므로 프로필마다 자유롭게 다르게 둔다.

## 설정 예

전역 단축키는 기기 설정(`config.yaml` 몫), 프로필은 `profiles.yaml` 몫이다. 아래는 가져오기·내보내기 형식이고, 전체 형식은 [설정 스키마와 저장](config.md)에 있다.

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
    stt: { provider: local-whisper, language: en }  # 다른 모델: 시작할 때 모델 교체
    llm: { chain: [anthropic-fast, local], style: polished }

  - id: messenger
    name: 메신저
    llm: { style: casual }
```
