# D-66 명령 방식에서 다시 쓴 글이 없거나 시작할 수 없거나 바꿀 수 없는 선택일 때

- 상태: 확정 (2026-11-17). 사용자 결정. [D-20](d-20-selection-context.md) 보완. 구현 안내 규칙 10([D-08](d-08-provider-interface.md))에 명령 방식의 예외를 둔다. [D-68](d-68-desktop-ui-redesign.md)에서 보완(명령 방식 키 안내도 키캡 원칙, 문구는 이 결정 그대로).
- 설계: [docs/guides/design/selection-context.md](../guides/design/selection-context.md) 「명령 방식」

명령 방식(`edit_selection`)은 말을 지시로 보고 선택 텍스트를 다시 써서 선택 영역을 대체한다. 규칙 10은 「LLM 체인 끝에는 늘 `raw` 가 있고, 어떤 실패에도 무언가는 입력되거나 클립보드에 남는다(취소 제외)」다. 명령 방식의 `raw` 는 사전 치환까지 한 **지시**(「더 정중하게」)라서 그대로 미리보기에 띄워 `Enter` 를 받으면 선택 영역이 지시문으로 바뀐다. 또 명령 방식은 다시 쓸 선택이 있어야 시작할 수 있어, 녹음을 연 뒤에 선택이 없다는 것을 알게 되는 경우가 있다. 설계는 프로필이 LLM 을 껐을 때(`llm.enabled: false`)와 선택이 편집할 수 없는 곳(웹 본문, 메신저 대화 기록)에 있을 때 명령 방식을 어떻게 할지 정하지 않았다. 편집할 수 없는 곳의 선택을 바꾸려 붙여넣기 키를 보내면 아무 일이 없고 결과는 기록에만 남는다(「받은 메시지를 선택해 번역」이 흔한 쓰임새다).

## 결정

### 1. 체인이 모두 실패하면 넣지도 클립보드에 남기지도 않는다

- 명령 방식에서 체인이 모두 실패해 `raw` 로 끝나면(출력 검사 탈락, 시간 초과, 키 없음, 예산 초과) 미리보기 패널을 띄우지 않는다. 선택 영역과 클립보드는 건드리지 않는다.
- 알약에 「선택 텍스트를 다시 쓰지 못했어요. 선택은 그대로예요」를 보인다(`Notice::Command { reason: RewriteFailed }`).
- 기록은 남긴다: `mode = command`, `status = failed`, `llm_skipped_reason = fallback_*`, `llm_attempts_json`·`guard_json`·`llm_raw_output` 은 정리 방식과 같다. `final_text` 는 없다. 지시는 `raw_text`·`replaced_text` 에 남는다.
- 자리: 앱 `dictation::command::on_chain_failure`.

### 2. 다시 쓸 선택이 없으면 녹음을 기록 없이 버린다

- 다음 경우 명령을 시작하지 않는다. 녹음은 마이크를 연 뒤 선택을 읽으므로(말의 앞부분을 잃지 않게, A 판단 2) 이미 열린 녹음을 버리고, 발화 행을 쓰지 않는다. 알약에 까닭을 알린다(`Notice::Command`).
    - 선택이 없다(접근성이 `Nothing`, 복사 키로 아무것도 복사되지 않음, VS Code 빈 선택, 복사 키 대체가 꺼져 있고 접근성으로 판단할 수 없음): 「고칠 텍스트를 먼저 선택해 주세요」
    - 제외 앱(`context.exclude_apps`): 「이 앱에서는 선택 텍스트를 읽지 않아요」
    - 비밀번호 칸·Secure Event Input: 「비밀번호 칸에서는 선택 텍스트를 읽지 않아요」
    - `context.max_chars` 초과(selection-context.md 「선택 텍스트 읽기」): 「선택 텍스트가 너무 길어요(N자, 최대 M자)」
    - 프로필이 `llm.enabled: false`(아래 3): 「이 프로필은 LLM 이 꺼져 있어요」. 선택 텍스트를 읽기 전에 거른다.
- 접근성으로 읽으면 녹음 알약을 띄우기 전에 버린다. 복사 키로 읽으면 결과가 온 때 녹음이 아직 진행 중이면 그때 버리고, 키를 이미 뗐으면 처리가 그 까닭을 보고 버린다(복사 키 결과를 1초까지 기다리는 것은 맥락 방식과 같다).
- 자리: 앱 `dictation::command::{policy, judge_read, judge}`, `Dictation::{read_command_selection, abort_command}`.

### 3. LLM 을 끈 프로필에서는 명령 방식을 시작하지 않는다

- 녹음을 시작할 때 고른 프로필이 `llm.enabled: false` 면 2와 같이 녹음을 기록 없이 버리고 「이 프로필은 LLM 이 꺼져 있어요」로 알린다. 선택 텍스트는 읽지 않는다. 프로필 없음(기본값, 정리 켬)은 시작한다.
- 명령 방식의 준비 운전(D-54)도 그 프로필에서는 하지 않는다(runtime `Assembly::command_warm_up_target`).
- 프로필의 다른 정리 설정(스타일·지시문·`skip_llm_max_words`)은 명령 방식에 쓰지 않는다. 지시가 짧아도 LLM 을 건너뛰지 않는다(D-20).
- 자리: 앱 `dictation::command::llm_allowed`.

### 4. 편집할 수 없는 곳의 선택은 다시 써서 클립보드에만 남긴다

- 접근성이 선택이 있던 요소를 편집할 수 없다고 읽었으면(`editable == Some(false)`: 맥락 방식에서 미리보기를 강제하는 곳과 같다) 명령은 그대로 시작하고 미리보기도 띄운다.
- 패널은 이 사실을 미리 보인다: 「편집할 수 없는 곳이라 바꾸지 않고 클립보드에만 남겨요」 한 줄, 키 안내 「Enter 클립보드에 남기기 …」(`PreviewCommand::replaceable = false`).
- `Enter`·`⌘Enter` 는 대체하지 않는다. 선택을 다시 읽지 않고 붙여넣기 키도 보내지 않으며, 결과(패널에서 고친 것 포함)를 클립보드에만 남기고 「편집할 수 없는 곳이라 바꾸지 않고 클립보드에만 남겼어요」로 알린다(`ClipboardReason::NotEditable`). `⌘Enter` 의 Enter 도 보내지 않는다. 기록은 `clipboard_only` 이고 `final_text` 는 결과다.
- 복사 키로 읽어 편집 가능 여부를 모르면(`editable == None`) 지금처럼 넣기 직전에 선택이 그대로인지 다시 보고 대체한다. 접근성으로 읽었지만 편집 가능 여부를 판단하지 못한 것(`None`)도 같다.
- 패널이 화면에서 내려가지 않아 키를 붙잡을 때(D-63)는 그쪽 알림(「붙여넣지 못해 클립보드에만 남겼어요」)이 앞선다.
- 자리: 앱 `dictation::command::replaceable`, `Dictation::deliver_command`.

## 근거

- **지시는 대체할 글이 아니다.** 정리 방식의 `raw` 는 받아쓴 말 그대로라 넣어도 사용자가 한 말이다. 명령 방식의 `raw` 는 선택 영역을 덮을 글이 아니라 그 글을 어떻게 고칠지의 말이다. 대체하면 원문을 잃고(규칙 8의 정신), 클립보드에 남겨도 쓸 곳이 없다.
- **말은 잃지 않는다.** 규칙 10의 목적은 말한 것이 사라지지 않게 하는 것이다. 지시는 기록(`raw_text`)에 남고, 선택 영역은 그대로라 다시 명령하면 된다.
- **시작하지 않은 녹음은 발화가 아니다.** 선택이 없는 명령은 처리할 것이 없다. 녹음을 연 것은 말의 앞부분을 잃지 않으려는 구현 순서일 뿐이라, 기록에 `cancelled` 행을 남기면 사용자가 하지 않은 발화가 기록·통계에 섞인다.
- **LLM 을 끈 프로필.** 사용자가 그 프로필(예: 사내 메신저)에서 글을 LLM 에 보내지 않으려고 껐을 수 있다. 명령 방식은 받아쓴 지시에 더해 선택 텍스트까지 보낸다. `llm.enabled` 를 정리만의 스위치로 읽으면 사용자가 막으려던 전송이 일어난다.
- **편집할 수 없는 곳.** 거기서 바꿀 수는 없지만 다시 쓴 글은 쓸모가 있다(받은 메시지를 번역해 답장 칸에 붙인다). 붙여넣기 키를 보내면 결과가 어디에도 들어가지 않고 사용자는 기록에서 찾아야 한다. 클립보드에 두면 사용자가 원하는 칸에 붙일 수 있다. 미리 보이므로 `Enter` 를 누르기 전에 안다.
- **편집 가능 여부를 모르는 복사 키 경로를 막지 않는 까닭.** VS Code 같은 Electron 편집기가 이 길이다. 막으면 그 앱들에서 명령 방식을 쓸 수 없다. 대신 넣기 직전 다시 복사로 선택이 그대로인지 본다. 편집할 수 없는 곳(Slack 지난 메시지 등)이 이 길로 오면 붙여넣기는 아무 일이 없다(대가).

## 검토한 대안

- 체인이 모두 실패해도 패널은 띄우되 새 텍스트 자리에 실패를 보이고, `Enter` 는 지시문을 클립보드에만 남기고 닫는다(규칙 10 그대로). 쓸 곳 없는 지시문이 사용자의 클립보드를 덮는다.
- 선택이 없을 때 `cancelled` 행으로 남긴다. 하지 않은 발화가 기록에 쌓인다.
- LLM 을 끈 프로필에서도 명령 방식은 LLM 을 부른다(`llm.enabled` 는 정리 스위치로 읽음). 위 「LLM 을 끈 프로필」 근거로 고르지 않았다.
- 편집할 수 없는 곳의 선택이면 명령을 시작하지 않고 알린다. 번역처럼 쓸모 있는 결과를 얻을 길이 없어진다.
- 편집할 수 없는 곳에도 지금처럼 붙여넣기 키를 보낸다. 결과가 기록과 `paste_last` 에만 남는다.

## 대가

- 명령 방식에서 체인이 모두 실패하면 화면에 남는 결과가 없다. 같은 지시를 다시 말해야 한다(지시는 기록 화면에 있다).
- 선택 없이 `edit_selection` 을 누르고 길게 말하면 그 말은 어디에도 남지 않는다(알림만 뜬다).
- LLM 을 끈 프로필의 앱에서 명령 방식을 쓰려면 그 프로필의 LLM 을 켜야 한다. 명령 방식만 켜는 설정은 없다(`command_chain` 을 적어도 시작하지 않는다).
- 편집할 수 없는 곳의 명령은 클립보드를 결과로 덮는다(사용자가 그 결과를 붙이려고 한 것으로 본다).
- 복사 키로 읽은 편집할 수 없는 곳(Slack 의 지난 메시지 등)은 가리지 못해, 대체를 시도하고 아무 일이 없을 수 있다. 결과는 기록과 `paste_last` 에 남는다.

## 확인할 것

- [manual-check.md](../guides/manual-check.md) 「선택 텍스트 (명령: 시작하지 않음)」·「선택 텍스트 (명령: 편집할 수 없는 곳)」·「선택 텍스트 (명령: 다시 쓰지 못함과 기록)」.
- 시험이 보증하는 것(앱 `dictation::tests`): 체인이 모두 실패하면 패널·붙여넣기·클립보드 없이 `failed`(`a_failed_rewrite_leaves_the_selection_alone`), 선택 없음·초과·비밀번호 칸·제외 앱은 기록 없이 버림(`a_selection_that_cannot_start_a_command_is_dropped_without_a_record`), 복사 키 결과가 녹음 중·키를 뗀 뒤에 와도 같음(`nothing_copied_drops_the_command_while_recording`, `a_late_copy_that_cannot_start_the_command_is_dropped_after_release`), LLM 을 끈 프로필(`a_profile_with_llm_off_does_not_start_a_command`), 편집할 수 없는 곳은 다시 읽지 않고 클립보드에만·복사 키 경로는 바꿀 수 있음(`a_selection_that_cannot_be_edited_is_rewritten_to_the_clipboard`, `command::tests::only_a_selection_read_as_not_editable_is_not_replaceable`), LLM 기록이 없어도 실패로 봄(`command::tests::no_rewrite_is_a_failure_even_without_an_llm_record`).
