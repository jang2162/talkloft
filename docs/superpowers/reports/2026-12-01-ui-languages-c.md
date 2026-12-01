# D-70 작업 C: 녹음 알약·미리보기 패널 문구 다국어

[D-70](../../adr/d-70-desktop-ui-languages.md) 「구현 나누기」의 C(음성 트랙)를 구현하며 내린 판단과 실제 앱 확인 결과를 남긴다. 설계는 [workspace.md](../../guides/design/workspace.md) 「화면 언어」. 앞 작업은 [A](2026-11-26-ui-languages-a.md)·[B](2026-11-26-ui-languages-b.md)·[D](2026-11-26-ui-languages-d.md).

## 한 것

- **사전 셋을 더했다.** `i18n/ko|en/notice.ts`(알림·준비 상태·클립보드 사유·모델 문제·선택 텍스트 명령 사유, 알약과 설정 창이 함께 씀), `pill.ts`(알약), `preview.ts`(미리보기 패널). 두 `index.ts` 묶음에 넣었다.
- **`format.ts`** 의 `notReadyText`·`modelProblemText`·`noticeText`·`commandReasonText`·`pillNoticeText` 를 사전으로 옮겼다. B 가 남긴 38줄이 0줄이 됐다. `commandReasonText` 의 `toLocaleString("ko-KR")` 은 사전 함수 안으로 들어갔다(한국어 사전은 `ko-KR`, 영어는 `en/plural.ts` 의 `count`).
- **알약(`pill/`)·미리보기(`preview/`)** 의 문구를 모두 사전으로 옮겼다. 두 창의 뿌리(`Pill`·`Preview`)가 `useT()` 를 불러 언어가 바뀌면 다시 그린다. `pill/view.ts` 의 숫자(`toLocaleString("ko-KR")`)도 사전 함수로 옮겼다.
- **기본 프로필 이름.** 셸이 세 자리에 `name_is_default` 를 싣는다: 알약 `PillProfile`, 미리보기 번호 칩 `PreviewProfile`, 「다시 정리 중 · <프로필>」의 `PreviewBusy::Recleaning`(`profile_id` 도 더함 — 화면이 사전에서 이름을 찾으려면 `id` 가 있어야 한다). 값은 B 가 만든 `default_profile_name::is_default_name` 이다. UI 는 `i18n/profileName.ts` 의 `profileName` 으로 보인다.
- **Rust 가 알약·패널에 넘기는 문장은 없었다.** 넘기는 값은 모두 코드(`Notice`·`ClipboardReason`·`PreviewNote`·`llm_note`)이거나 이름(제공자·모델·앱)이라 코드화할 자리가 없다(작업 2).
- 바인딩을 다시 만들었다(`bindings.ts`: 위 세 타입의 필드).
- `workspace.md` 「화면 언어」에 알약·미리보기 사전 자리, 굵은 글자를 낀 문장의 앞 조각, 「화면에 남겨 두는 오류는 코드로 쥔다」를 더했다.

## 브리프에 없던 판단

- **미리보기 머리 줄에 앞 조각(`before`)을 더했다.** 한국어 「**Slack** 에 넣어요」는 앱 이름이 앞이고, 영어는 「Into **Slack**」 처럼 앞에 말이 온다. `headLine` 이 `{ before, target, rest, warning }` 을 돌려주고, 한국어 사전의 `…Before` 는 빈 글자다.
- **영어 머리 줄 앞 조각은 「Into」.** 처음엔 「Inserts into」로 썼는데 실제 앱에서 칩 셋·경고 칩과 함께 「Inserts i…」로 잘려 앱 이름이 보이지 않았다(아래 실제 앱 확인). 명령 방식은 「Replace selection in **Slack**」.
- **미리보기의 오류는 문장 대신 `CommandError` 를 쥔다.** 전에는 `commandErrorText` 결과 문장을 상태로 쥐어 언어를 바꿔도 옛 언어로 남았다. 그릴 때 문장으로 바꾼다.
- **`COMMAND_COLUMNS` 상수 → `commandColumns()` 함수.** 순수 모듈의 문구를 모듈 상수로 두지 않는 A 의 규칙을 따랐다.
- **영어 알림 길이.** 알약 알림 글은 두 줄에서 잘린다(`styles.css` `.pill-notice-text` 의 `line-clamp: 2`, 한 줄 약 35자). 두 줄을 넘을 만한 영어 사유 둘을 줄였다: `focus_unknown` 「No app to paste into, so it's on the clipboard only」, `input_blocked` 「Admin app, so it's on the clipboard only」. 지금 가장 긴 영어 알림은 58자(`accessibility_denied`)다. 앞 발화 알림(「Previous dictation: 」, 20자)이 붙으면 78자라 끝이 잘릴 수 있다 — 한국어도 같은 꼴이라 그대로 두었다. D-70 「확인할 것」의 「녹음 알약에 가장 긴 영어 알림이 들어가는지」의 답이다: 두 줄 잘림 규칙이 이미 있고, 실제로 본 영어 클립보드 알림(48자)은 두 줄에 들었다.
- **키캡의 키 이름**(「↵」「⌘E」「Delete」)은 문구가 아니라 두 언어가 같다. 「Space 길게」만 사전(`holdSpace`, 영어 「Hold Space」)이다.

## 구분력

수정을 커밋한 뒤 되돌려 봤다. 복구는 `git checkout HEAD -- <파일>`, 끝에 작업 트리가 깨끗했다.

- `pill/view.ts` 의 `profileName(profile)` → `profile?.name`, `preview/view.ts` 칩의 `profileName(p)` → `p.name`: 새 UI 시험 2개가 실패했다(373 통과 / 2 실패).
- `dictation/mod.rs` 번호 칩의 `is_default_name(…)` → `false`: 새 Rust 시험 `preview_profiles_carry_whether_the_name_is_the_default` 가 실패했다.

## 검증 (실행 개수)

- `cargo fmt --all --check` 통과.
- `cargo clippy --workspace --all-targets -- -D warnings` 통과(경고 0).
- `cargo test --workspace --no-fail-fast`: 2440 통과, 실패 0, 무시 66(첫 커밋에서. 둘째 커밋은 UI 문구·시험·문서만 바꿨다).
- UI: `typecheck` 통과, `lint`(oxlint `--deny-warnings`) 통과, `test` 375 통과 / 0 실패, `build` 통과.
- 바인딩: 둘째 커밋 뒤 `cargo run -p talkloft-app --example export_bindings` 를 다시 돌려 diff 없음.
- 남은 한국어(D-70 「세는 방법」): `pill/` 0 / 0, `preview/` 1 / 0(JSX 주석 한 줄), `format.ts` 0 / 0.

## 실제 앱 확인 (음성)

이 워크트리에서 `scripts/macos-dev-build.sh` 로 번들을 빌드해(Developer ID 서명) 띄우고, `say -v Yuna` 를 스피커로 틀어 내장 마이크로 받았다. 붙여넣기 대상은 워커가 연 TextEdit 의 빈 `.txt`(scratchpad)였다.

**실제 데이터 폴더를 쓰지 않았다.** 실제 설정 DB 가 스키마 판 1 이고 이 빌드는 3 을 기대해, 이 빌드를 실제 폴더로 띄우면 사용자의 설정 DB 를 판 올리기 한다. 그래서 실제 `settings.db`·`talkloft.db` 를 `VACUUM INTO` 로 scratchpad 에 복사하고, 가짜 `HOME`(`<scratchpad>/home/Library/Application Support/talkloft/data`)에 그 사본·`onboarding.json`·`device_id` 를 두고 모델 폴더만 실제 폴더로 링크했다. 앱은 `HOME=<가짜> …/talkloft-app` 으로 띄웠다(데이터 폴더가 `HOME` 에서 정해진다, `runtime::paths::data_dir`). 시험 설정은 그 사본에만 가져오기로 넣었다: 녹음 키 `ctrl+option+shift+r`(토글 — 실제 설정의 `fn` 은 합성 키로 눌리지 않는다), `ui.language` `en`→`ko`, 미리보기 회차에만 `messenger` 출력 `preview`.

스크린샷(알약·패널 둘레만 잘라 남김, 사람의 다른 창은 잘라 냄)은 `/private/tmp/claude-501/-Users-jang2162-Projects-Personal--worktrees-talkloft-ui-i18n-c/4dc6cd7a-c547-4b89-aa05-cf0dc177f56c/scratchpad/shots/` 에 있다. 본 것:

| 언어 | 상태 | 본 것 | 파일 |
| --- | --- | --- | --- |
| 영어 | 녹음 | 「Messenger」(기본 프로필 이름이 영어로)·「Listening」·시간 | `en1-recording-crop.png` |
| 영어 | 처리 | 「Messenger · Cleaning up」·진행선 | `en1-processing-crop.png` |
| 영어 | 넣기 | TextEdit 에 받아쓴 글(로그 `status="inserted"`) | `en1-done-crop.png` |
| 영어 | 실패(무음) | 「Didn't hear anything」 | `en2-processing-crop.png` |
| 영어 | 클립보드 사유 | 녹음 중 계산기로 옮김: 「You switched apps, so it's on the clipboard only」 두 줄 + 「⌘V to paste」 | `en3-notice-crop.png` |
| 영어 | 미리보기 | 조각 둘, 칩 「1 AI Coding …」「2 Messenger」「3 Documents」, 키캡 「↵ Insert · ⌘↵ Insert+Send · E Edit · Esc Cancel · ? All keys」 | `en4-panel-crop.png` |
| 영어 | 모든 키 | 「All keys」 겹침(「Hold Space · Say it again」 등) | `en4-allkeys-crop.png` |
| 영어 | 정보·다시 정리 실패 | 요약 넷(「Cleanup:」「STT:」「Dictionary replacements: None」「Prompt:」), `1` 로 다시 정리 → 「Couldn't clean up again」 | `en4-reclean-after-crop.png` |
| 영어 | 머리 줄(고친 뒤) | 「Into **TextEdit** · no changes」 | `en5-panel-crop.png` |
| 한국어 | 미리보기 | 「**TextEdit** 에 넣어요 · 바뀐 곳 없음」, 칩 「AI 코딩 도구」「메신저」「문서」, 「모든 키」, 요약, 「다시 정리하지 못했어요」 | `ko1-allkeys-crop.png`, `ko1-reclean-after-crop.png` |
| 한국어 | 녹음·처리 | 「메신저」·「듣고 있어요」, 「메신저 · 정리 중」 | `ko2-recording-crop.png`, `ko2-processing-crop.png` |
| 한국어 | 실패(무음) | 「들린 말이 없어요」 | `ko3-nothing-crop.png` |
| 한국어 | 클립보드 사유 | 「다른 앱으로 옮겨 가서 클립보드에만 남겼어요」 + 「⌘V 로 넣기」 | `ko4-notice-crop.png` |

미리보기의 넣기(Enter → `inserted`)와 버리기(Esc → `cancelled`)는 두 언어에서 로그로 확인했다. 화면 언어를 `en`→`ko` 로 가져오기 한 뒤 앱을 다시 띄우지 않고 다음 알약·패널이 한국어로 나왔다(다시 시작 없이 바뀜).

- **찾아 고친 것:** 영어 머리 줄이 「Inserts i…」로 잘려 앱 이름이 안 보였다 → 「Into」로 줄여 다시 빌드해 확인(`en5`).
- **보지 못한 것:** 「다시 정리 중 · <프로필>」 표시. 다시 정리할 프로필(`ai_coding`)의 체인이 로컬 LLM 서버라 꺼져 있어 2 ms 만에 실패했다. 이 문구와 기본 이름 번역은 UI 시험(`busyText`)과 Rust 시험이 본다. 선택 텍스트 칩, 준비 안 됨 알림(트레이 힌트)도 실제로 띄우지 않았다(시험만).
- **관찰:** 체인이 빈 `messenger` 로 두 문장을 받아쓰면 미리보기 머리에 「Cleanup failed · original」/「정리 실패 · 원문」 칩이 보였다(`llm_note` 가 `fallback_no_provider`). 한 문장 회차는 `short_utterance` 라 LLM 을 건너뛰어 보이지 않았다. 리뷰가 main 부터 있던 결함으로 판정해 아래 「리뷰 반영」에서 고쳤다.

### 띄운 것 / 끈 것, 바꾼 것 / 되돌린 것

- 띄운 것: 이 워크트리 번들의 `talkloft-app`(가짜 `HOME`, 두 번), TextEdit(시험 `.txt` 하나), 계산기(앱 바꾸기용, 원래 꺼져 있었음). 모두 껐다. 포트·서버는 띄우지 않았다.
- 실제 데이터 폴더: 쓰지 않았다. 끝에 실제 `settings.db`·`talkloft.db` 의 `.dump` 해시가 시작 때 백업과 같았다(발화 수 421 그대로, 설정 DB 판 1 그대로). 실제 폴더에 남은 흔적은 판이 달라 실패한 첫 `settings export` 의 CLI 로그 줄(`logs/cli-20261201.log`)과 `sqlite3` 가 연 WAL 파일의 수정 시각이다.
- 클립보드: 시작 전에 형식 다섯 개(HTML·텍스트 등)를 저장했다가 끝에 되돌렸다(형식·크기 같음).
- 가짜 데이터 폴더·DB 사본·클립보드 사본은 지웠다(사용자 설정·기록이 들어 있다). 시험 `.txt` 도 지웠다.
- 시스템 설정·음량·권한은 바꾸지 않았다(음량 38, 음소거 아님 그대로).

## 리뷰 반영

리뷰 판정은 「고친 뒤 병합」이었다(리뷰 보고는 코디네이터 scratchpad 의 `review-ui-i18n-c.md`). 커밋 `bcdf6c8` 하나를 앞 커밋 위에 쌓았다(이 브랜치 위에 D-74 E 음성 브랜치가 있어 rebase·squash·amend 하지 않았다). 다른 음성 트랙 워커가 실제 앱·스피커를 쓰고 있어 이번에는 실제 앱을 띄우지 않았다 — 폭은 글꼴 폭 계산으로 쟀다.

- **영어 미리보기 머리 줄.** 경고 칩 「Cleanup failed · original」(123.7px)과 칩 셋(약 266px)이 함께 있으면 앱 이름 자리가 약 56px 라 「Into Te…」였다. 영어 경고를 「Cleanup failed」(75.1px)로 줄이고, `styles.css` `.preview-head-text` 에 `min-width: 8em`(13px 글자에서 104px)을 두어 모자라면 프로필 칩이 먼저 줄어들게 했다. 계산: 영어 머리 글자 자리 약 105px, 「Into **TextEdit**」 약 84px 라 앱 이름이 다 보인다. 한국어는 약 187px 그대로(최소 폭보다 넓어 바뀌지 않는다).
- **영어 알약 선택 칩.** 「Edit 12 chars」(67.3px)·「Edit 1,234 chars」(84.5px)이면 프로필 이름 자리가 약 39·21px 라 「Messenger」(71.3px)가 「Me…」였다. 영어 칩 글자를 숫자만(「12」 12.0px, 「1,234」 29.2px)으로 했다 — 아이콘(연필·복사)이 뜻을 나누고, 풀어 쓴 말은 마우스·화면 읽기용 `…Label` 에 남는다(「characters」로 `notice` 의 `too_long` 과 낱말을 맞췄다). 계산: 영어 이름 자리 약 94·77px(「App」 칩이 있을 때), 「Messenger」가 다 보인다. 한국어 칩(「고칠 12자」 42.1px)은 그대로라 한국어 이름 자리도 약 76·59px 그대로다.
- **빈 정리 체인.** `fallback_no_provider`(체인이 비어 원문)는 core `fell_back`·evaluation.md 「폴백으로 세지 않는다」대로 실패가 아니다. `preview/view.ts` 의 `cleanupFailed` 가 그것을 빼고, 정보 요약은 「정리: 정리 체인 없음」(영어 「Cleanup: No cleanup chain」)이다. 같은 판정을 하는 `crates/core/src/stats/mod.rs` 의 `starts_with("fallback_")` 는 이 작업 범위 밖이라 보지 않았다.
- 폭 계산 방법: `osascript -l JavaScript` 로 `NSFont.systemFontOfSizeWeight`(경고·칩 10.5px 굵기 0.3, 이름 13px 0.35)의 글자 폭을 재고, 리뷰 보고와 같은 flex 규칙(머리 줄 안쪽 536px 에서 셰브런·정보 단추·간격 약 76px, 알약 안쪽 292px 에서 이름 밖 고정 몫)으로 뺐다. 렌더링은 하지 않았다. 리뷰어 측정과 같은 값이 나왔다(「Cleanup failed · original」 123.7px, 「Edit 12 chars」 67.3px).
- 검증(main `ac5396b` 를 `--no-ff` 로 합친 임시 트리, 끝나고 지움): `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 통과, `cargo test --workspace --no-fail-fast` 106 묶음 2444 통과 / 0 실패 / 66 무시, UI `typecheck`·`lint`·`build` 통과, `test` 378 통과 / 0 실패, 바인딩 재생성 diff 없음. 이 브랜치 자체(합치기 전)의 UI 시험은 376 통과.
- 구분력(커밋 뒤 되돌림, `git checkout HEAD --` 로 복구, 작업 트리 깨끗): `cleanupFailed` 에서 `fallback_no_provider` 빼기를 되돌리면 새 시험 「머리·요약: 정리 체인이 비어 …」가, 영어 명령 칩을 「Edit 12 chars」 꼴로 되돌리면 「영어 화면: 단계·고른 방식·선택 칩…」이 실패했다(각 375 통과 / 1 실패). CSS `min-width` 는 시험이 보지 않는다.

## 사람이 확인할 것

- 실제 앱(영어 화면)에서 미리보기 패널을 정리 체인이 실패한 발화(예: 끈 로컬 LLM 서버 체인)와 칩 셋으로 띄워 「Into **<앱>**」 이 다 보이는지, 칩이 줄어든 모양이 괜찮은지. 선택 텍스트를 고른 채 녹음해 알약 칩 「12」(복사·연필 아이콘)와 프로필 이름이 함께 보이는지. 이번 반영은 계산으로만 봤다.

- 영어 문구(D-70 「대가」: 작성자가 썼고 사용자가 병합 때 훑는다). 특히 미리보기 머리 줄 「Into **App** · 2 changes」, 키캡 「Insert+Send」, 알약 클립보드 사유 일곱 개.
- 「다시 정리 중 · <프로필>」을 실제 LLM 이 켜진 상태로 영어 화면에서(기본 프로필 이름이 영어로 보이는지).

## 남은 것

- D-70 의 A·B·C·D 가 모두 끝났다. README 영어 스크린샷(D-70 「README 영어 스크린샷이 기다리는 것」)을 찍을 수 있다.
- 이어서 도는 D-74 E 음성 부분에 넘길 것은 없다.
