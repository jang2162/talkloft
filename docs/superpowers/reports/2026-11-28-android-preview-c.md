# 2026-11-28 D-75 작업 C: Android 미리보기 띠와 선택 텍스트 맥락

- 원본: [D-75](../../adr/d-75-android-ime-app.md) 「구현 나누기」 C 줄, 사용자 결정 3(미리보기는 `output.mode` 를 따르고 넣기·버리기·조각별 원문 되돌리기)·4(선택 텍스트는 맥락 방식만), 「입력」·「개인정보」. [D-78](../../adr/d-78-insert-failed-status.md) 결정 6(넣지 못하면 `FAILED`, 「넣기」 뒤 `INSERTED`).
- 앞 작업이 넘긴 것: [D-75 작업 B](2026-11-28-android-keyboard-b.md) 「남은 것」(미리보기 띠: `insertMode`·`preview_on_change` 판정·기록의 `output_mode`, 선택 텍스트: `getSelectedText` → `DictationRequest.selection`·선택 끝으로 옮기기·비밀번호 칸에서는 읽지 않음, 시험 `previewModesAreInsertedDirectlyUntilTheStripExists` 뒤집기).
- 설계: [Android 앱](../../guides/design/android.md) 「키보드」, [FFI](../../guides/design/ffi.md) 「받아쓰기 세션」, [텍스트 입력](../../guides/design/text-insertion.md) 「Android」, [선택 텍스트](../../guides/design/selection-context.md), [플로팅 UI](../../guides/design/floating-ui.md)(데스크톱 미리보기 패널).
- 트랙: 무음. 에뮬레이터를 띄우지 않았다. 기기 확인은 아래 「사람이 확인할 것」.

## 한 것

```mermaid
flowchart TB
    subgraph rust["Rust (커밋 7fa4572)"]
        store["store: update_utterance_preview<br/>status + preview_ms + preview_edit_count"]
        core["core preview (그대로 씀)<br/>output_mode · PreviewDraft · ops_json"]
        ffi["ffi: PreviewDraft 객체 · PreviewSegment · PreviewResult<br/>결과의 preview · report_preview · 기록의 output_mode"]
    end
    subgraph kt["Kotlin (커밋 45b0828)"]
        bridge[":core-bridge 파사드<br/>PreviewDraft · reportPreview · previewDraft<br/>가짜 · 실제 · 계약 표"]
        ime[":app 키보드<br/>띠 상태 · 띠 화면 · 선택 읽기 · 선택 끝으로 접기"]
    end
    core --> ffi
    store --> ffi
    ffi --> bridge --> ime
```

| 커밋 | 내용 |
| --- | --- |
| `7fa4572` | ffi 미리보기 겉면, store 메서드, ffi·store 시험, 생성 Kotlin 재생성 |
| `45b0828` | 키보드 띠·선택 텍스트, 파사드, 문자열(ko/en), 키보드·계약 표 시험 |
| (이 기록의 커밋) | 설계 문서(android.md·ffi.md·text-insertion.md·selection-context.md·storage.md)와 이 기록 |

## 브리프에 없던 판단

1. **「버리기」는 `cancelled` 다.** 브리프는 「버리기는 D-78 이 정한 상태대로」라고 적었는데, **D-78 은 버리기를 다루지 않는다**(결정의 상태 그림은 `insert_unconfirmed → inserted / insert_failed`, `insert_failed → inserted` 셋뿐). 그래서 D-75 「입력」의 「띠에서 버리면 데스크톱 D-52 처럼 결과는 기록에 남는다」를 따랐다: 데스크톱 미리보기의 `Esc` 는 `cancelled` + `final_text` 를 남긴다(core `trace.rs` 의 `kept_by_preview`). Android 기록은 처리 끝에 이미 `final_text` 가 든 `insert_unconfirmed` 이므로 `insert_unconfirmed → cancelled` 로 바꾸기만 하면 같은 행이 된다. 통계에서 `cancelled` 는 「입력 성공」이 아니다(D-57). D-78 의 상태 그림에 없는 길이 하나 는 것이므로 다르다는 것을 보고한다 — 보완 결정이 필요하면 코디네이터가 정한다. storage.md `status` 줄과 ffi.md 에 적었다.
2. **띠를 열지는 Rust 가 정한다.** `DictationOutcome.preview: PreviewDraft?` 가 있으면 연다. 판정은 데스크톱과 같은 `talkloft_core::preview::output_mode`(`preview` 늘, `preview_on_change` 는 말투 바뀜 또는 정리 폴백, 빈 체인의 `raw` 는 폴백이 아님)이고 Kotlin 은 `insertMode` 로 다시 판정하지 않는다(D-75 「iOS 를 막지 않는 선」). 기록의 `output_mode` 도 그 판정값이다(작업 B 의 늘 `auto` 를 고침).
3. **기록은 처리 끝에 그대로 쓰고, 띠를 닫을 때 고친다.** 띠를 닫을 때까지 기록을 미루는 길도 있었지만, 그러면 띠가 열린 채 프로세스가 죽으면 기록이 사라지고 D-72 「처리가 끝난 때 기록」과 갈린다. 그래서 `report_preview(id, draft, result, preview_ms)` 하나를 더했다 — `insert_unconfirmed` 만 `INSERTED`·`FAILED`·`DISCARDED` 에 따라 바꾸고 같은 문장에서 `preview_ms`·`preview_edit_count` 를 쓴다(store 에 `update_utterance_preview` 하나, `update_utterance_status` 와 같은 고르기·고친 시각 규칙). 바꿨고 조각을 되돌렸으면 데스크톱과 같은 수정 로그(`preview_edit`, 조각별 `edit_ops_json`)를 남긴다(버린 때도 — 데스크톱과 같다). 바꾼 행이 없으면(시크릿 칸, 이미 알린 발화) 수정 로그도 없다(D-75 「시크릿 모드 칸」 「수정 로그도 없음」).
4. **`latency_ms` 는 띠가 뜬 때까지다.** 데스크톱 미리보기의 `latency_ms` 도 패널이 뜰 때까지이고 편집 시간은 `preview_ms` 다(storage.md). 그래서 처리 끝의 지연 계산을 바꾸지 않았다.
5. **ffi `PreviewDraft` 는 띠가 쓰는 조작만 내보낸다.** `segments()`·`toggle(index)`·`text()`·`edit_count()`. 「오가기」는 core 에 없는 조작이라(core 는 `revert` 만) 처음 정리본을 들고 있다가 되돌린 조각을 그 글로 `edit` 한다 — core `set` 이 처음 글과 같으면 조작 표시를 지우므로 수정 로그에 남지 않는다. 원문이 비었거나 정리본과 같은 조각은 `revertible: false` 이고 누르면 `false` 다(core `revert` 는 원문이 빈 조각을 지우는데 띠에는 지우기가 없다).
6. **ffi 에 `PreviewDraft(output, input)` 생성자를 뒀다.** 세션 밖에서 띠를 만들 길이 없으면 `RealFfiTest` 가 실제 ffi 의 조각 나누기·오가기를 계약 표로 돌릴 수 없다(실제 세션 한 바퀴는 여전히 원격 STT 제공자를 Kotlin 에서 못 만들어 막혀 있다 — B 「남은 것」). 파사드에는 `previewDraft(output, input)` 로 둔다. 가짜의 조각 나누기는 문장 끝(`. ! ?` 와 전각) 뒤 공백에서만 자르는 줄인 사본이고, 계약 표는 둘이 같게 나누는 글만 쓴다(`FakeTalkloft` KDoc).
7. **띠가 열린 채 키보드가 내려가면 작업 B 의 규칙 그대로다**(브리프): 자동으로 넣지 않고 `reportPreview(FAILED)`, 띠에서 오간 결과(`draft.text()`)를 「입력하지 못한 받아쓰기」로 든다. 「넣기」는 `reportInsert(INSERTED)`(`insert_failed → inserted`, D-78). 내려간다는 알림 없이 다른 칸·연결이 와도(`onStartInputView` 만 옴) 같이 다룬다. 같은 칸·같은 연결의 재시작은 띠를 그대로 둔다. 처리 중에 내려간 발화는 결과에 띠가 있어도 띠를 열지 않고 B 의 `reportInsert(FAILED)` 길로 간다(띠를 띄울 칸이 없다).
8. **띠가 열린 동안 마이크는 받아쓰지 않는다.** 띠가 마이크 자리를 쓰고(D-75 「키보드 모양」) 마이크 단추가 보이지 않는다. 컨트롤러도 `micDown` 을 무시한다.
9. **선택은 넣기 전에 늘 접는다 — 맥락으로 쓰지 않은 선택도.** D-75 「선택이 있으면 선택을 지우지 않도록 넣기 전에 커서를 선택 끝으로 옮긴다」. 제외 앱·`selected_text: false` 라 맥락에 쓰지 않았어도 `commitText` 는 선택을 대체하므로 같다. 끝은 `getExtractedText` 로 읽고, 주지 않는 앱은 서비스가 따라간 선택 끝(`initialSelEnd`·`onUpdateSelection`, 위치만)을 쓴다. 둘 다 없어 **접지 못하면 넣지 않는다** — `commitText` 실패와 같이 `FAILED` + 「입력하지 못한 받아쓰기」. D-75 는 이 경우를 정하지 않았다. 사람이 고른 글을 지우는 것보다 넣지 않는 쪽이 되돌리기 쉽다고 봤다(데스크톱 규칙 8 「맥락으로 쓴 선택 텍스트는 덮어쓰지 않는다」와 같은 쪽).
10. **선택 텍스트는 컨트롤러가 들고 있지 않는다.** `getSelectedText(0)` 을 시작할 때 한 번 읽어 `DictationRequest.selection` 에만 담고, 실제 파사드가 `SensitiveText` 로 감싸 Rust 에 넘긴 뒤 바로 닫는다(B 그대로). 화면 상태(`KeyboardUi`)·`Run`·로그에 없다. 빈 선택은 넘기지 않는다. 비밀번호 칸은 받아쓰기부터 막혀 읽지 않는다(시험이 읽은 횟수 0 을 본다). 선택 글자 수 표시(데스크톱 알약의 「128자」 칩)는 두지 않았다 — 제외 앱 판정이 Rust 에 있어 Kotlin 이 「맥락에 들었다」를 미리 알 수 없다.
11. **띠의 조각 글은 `DictatedText` 로 든다.** `KeyboardUi` 는 data class 라 `toString` 이 모든 칸을 찍는다. 그래서 띠 상태 `PreviewUi` 는 `PreviewSegment`(파사드 클래스, `toString` 에 글자 수만) 목록이고 Compose 가 그리는 자리에서만 `expose()` 한다(시험이 `ui.toString()` 에 글이 없음을 본다).
12. **화면.** 띠는 조각마다 한 줄(누를 수 있는 조각만 누름·접근성 설명), 되돌린 조각은 바탕색 + 「원문」 글자, 크게 바뀐 조각은 「바뀜」 글자(색만으로 뜻을 전하지 않는다, D-68 원칙), 길면 세로 스크롤, 아래에 「버리기」·「넣기」. 문자열 5개(ko/en).
13. **ffi `set_profile_key` 는 여전히 `output` 을 데스크톱 칸으로 거절한다.** Android 는 `output.mode`·`press_enter` 를 읽지만 Android 화면에서 고치는 길은 없다(동기화로 받은 값만). Rust 시험은 쓰기 경로로 바로 정했다. 설정 화면이 이 칸을 고치게 할지는 D-76 C(설정 화면) 몫이라 건드리지 않았다.

## 검증

마지막 트리(`45b0828` + 문서)에서:

- `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 통과, `scripts/check-ffi-sensitive.sh`·`scripts/check-forbidden-deps.sh` 통과.
- `scripts/gen-ffi-bindings.sh` 재생성 diff: 겉면을 더한 생성 Kotlin(+668 −2 줄)을 `7fa4572` 에 넣었고, 그 뒤 다시 돌려 diff 없음. 데스크톱 `bindings.ts` 는 건드린 겉면이 없다.
- `cargo test --workspace --no-fail-fast`: 아래 「검증 수」.
- Gradle(`ANDROID_HOME=~/Library/Android/sdk`, `-Pandroid.builder.sdkDownload=false`) `assembleDebug testDebugUnitTest lintDebug :lint-rules:test --rerun-tasks -Ptalkloft.hostFfiDir=target/debug`: 아래 「검증 수」.

### 검증 수

- `cargo test --workspace --no-fail-fast`: `test result:` 줄 101개(0개 실행 줄 포함) 합계 **통과 2326·실패 0·무시 59**. 시험 줄 `ok` 는 2325(병렬 출력이 한 줄에 섞인 것 하나, B 와 같음). 그 가운데 `talkloft-ffi` 47 통과·1 무시(B 의 40 에 새 7), store 새 1.
- 생성기를 다시 돌린 뒤 `git status` 에 생성 Kotlin 의 변경이 없다.
- Gradle `--rerun-tasks` 성공: `:app` **49 통과**·0 실패(B 의 38 에서 띠·선택 시험 12 를 더하고 임시 시험 하나를 뒤집어 지움), `:core-bridge` **36 가운데 1 건너뜀**(`openWithoutNativeLibraryIsUnavailable` — 호스트 ffi 가 있으면 건너뛴다)·0 실패(`FakeContractTest`·`RealFfiTest.realMatchesEveryScenario` 가 새 시나리오 둘까지 가짜와 실제 ffi 에 돌았다), `:lint-rules` **15 통과**. `TalkloftSensitiveLog` 지적 0, 바꾼 파일에 새 lint 경고 없음.

띄운 것: Gradle 데몬, `cargo test` 한 번(끝까지 돌고 끝남) / 끈 것: `./gradlew --stop`.

## 구분력

수정을 커밋한 뒤 프로덕션 코드를 되돌려 보고 `git checkout HEAD --` 로 복구했다. 매번 끝에 `git status` 가 깨끗했다.

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| ffi 결과에 띠를 싣지 않음 | `a_preview_profile_opens_the_strip_and_records_what_the_strip_did`, `discarding_the_strip_keeps_the_result_as_cancelled`, `a_strip_that_could_not_insert_is_insert_failed_until_inserted_later`, `preview_on_change_opens_the_strip_only_when_cleaning_falls_back`, `a_strip_in_an_incognito_field_leaves_nothing_behind` |
| 버리기 → `insert_failed` | `discarding_the_strip_keeps_the_result_as_cancelled` |
| 수정 로그를 바꾼 행이 없어도 남김 | `a_strip_in_an_incognito_field_leaves_nothing_behind` |
| 오가기의 「정리본으로 돌리기」 갈래를 뺌 | `a_preview_profile_opens_the_strip_and_records_what_the_strip_did` |
| 원문이 정리본과 같아도 오갈 수 있음 | `a_draft_built_outside_a_session_splits_and_toggles_like_the_strip`, `preview_on_change_opens_the_strip_only_when_cleaning_falls_back` |
| store 가 `preview_ms` 를 쓰지 않음 | store `preview_result_changes_status_and_preview_columns_from_the_expected_status`, ffi 띠 시험 둘 |
| 기록의 `output_mode` 를 늘 `auto` | `a_preview_profile_opens_the_strip_and_records_what_the_strip_did` |
| 선택 맥락에 `max_chars` 대신 무한 | `a_long_selection_is_cut_to_the_profile_limit` |
| 띠가 열린 채 내려갈 때의 `failStrip` 을 뺌 | `theKeyboardGoingDownWithTheStripOpenFailsAndOffersTheStripResultLater` |
| 넣기 전 선택 접기를 뺌 | `theSelectionIsReadOnceAtStartAndGoesToTheSessionAsContext`, `aSelectionThatCannotBeCollapsedIsNotReplaced` |
| 시작할 때 선택을 읽지 않음 | `theSelectionIsReadOnceAtStartAndGoesToTheSessionAsContext` |
| 결과의 띠를 무시하고 바로 넣음 | 띠 시험 여섯(`aPreviewResultOpensTheStripInsteadOfInserting` 등) |
| 다른 칸이 올 때의 띠 판정을 뺌 | `anotherFieldStartingWhileTheStripIsOpenFailsTheStrip` |
| 띠가 열린 동안의 마이크 막기를 뺌 | `aPreviewResultOpensTheStripInsteadOfInserting` |
| 키보드 코드의 띠 넣기에 `log("strip ${text.expose()}")` | `:app:lintDebug` 가 `TalkloftSensitiveLog` 오류 1개로 실패 — 규칙이 새 코드에 걸린다 |

처음 시험을 돌렸을 때 `:app` 하나가 실패했다: `previewMs` 기대값 2000 이 실제 2100 — 시험의 `tap` 이 띠가 열린 뒤 뗌까지 시계를 100 ms 더 민다. 코드가 아니라 기대값이 틀렸다(주석과 함께 고쳐 커밋).

## 사람이 확인할 것 (기기, 음성 트랙 — D-75 작업 F)

android.md 「릴리스 확인」의 띠·선택 두 줄에 적었다. 특히:

- `output.mode: preview` 프로필에서 띠가 마이크 자리에 뜨는지, 260 dp 안에서 긴 결과의 스크롤, 조각 누르기의 손맛, 「넣기」·「버리기」, 띠가 열린 채 앱 바꾸기·키보드 내리기 → 다음에 「넣기」, 띠가 열린 채 채팅 앱이 `restartInput` 을 하는 경우(같은 칸·같은 연결이면 띠가 남아야 한다).
- 메모·Gmail 본문·Chrome 본문에서 글을 고르고 받아쓰면 선택이 지워지지 않고 그 뒤에 들어가는지(선택 표시는 풀린다), `getExtractedText` 를 주지 않는 앱에서도 접히는지, 접지 못해 「입력 칸에 넣지 못했어요」가 뜨는 앱이 있는지, 비밀번호 관리자 앱(제외 앱)의 선택이 맥락에 들지 않는지, 기록의 「맥락으로 받아쓰기」.
- `preview_on_change` 프로필에서 말투가 바뀐 결과에만 띠가 뜨는지(말투 판정은 core 그대로라 JVM 시험은 폴백 갈래만 봤다).

## 남은 것

- ~~D-78 보완 여부~~: 코디네이터 판정으로 닫힘(아래 「리뷰 반영」).
- 띠의 「바뀜」 표시를 낱말 차이로 보이기(데스크톱의 취소선·밑줄)는 하지 않았다 — 키보드 높이 안에서 원문 줄까지 두기 어렵다. 조각 누르기로 원문을 본다.
- 선택 글자 수 표시, 명령 방식(D-66), 띠의 글자 고치기·다시 정리·다시 말하기는 D-75 대로 첫 판에 없다.
- `RealFfiTest` 의 실제 세션 한 바퀴는 B 와 같이 여전히 없다(원격 STT 제공자를 Kotlin 에서 만들 수 없음). 이번에는 `PreviewDraft` 생성자와 `reportPreview` 를 계약 표로 실제 ffi 에 돌렸다.

## 리뷰 반영 (2026-11-28, 판정 「병합」)

| 지적 | 반영 |
| --- | --- |
| 띠 조각 누르기가 `pointerInput` 이라 TalkBack 두 번 탭으로 오갈 수 없음 | `PreviewSegmentRow` 로 떼어 `Modifier.clickable(onClickLabel = kb_preview_toggle, role = Button)` 으로 바꿨다. 되돌릴 수 없는 조각은 클릭 동작을 두지 않는다(`enabled = false` 는 꺼진 단추로 읽힌다). `contentDescription` 을 두지 않아 조각 글이 그대로 읽힌다. Compose semantics 시험 `PreviewSegmentRowTest`(Robolectric, `ui-test-junit4`·`ui-test-manifest` 를 BOM 판으로 더함): 조각 글로 찾히고 이름 붙은 클릭 동작이 있으며 그 동작으로 오감, 되돌릴 수 없는 조각은 클릭 동작 없음 |
| `check-ffi-sensitive.sh` 의 낱말에 `original` 이 없음 | `WORDS` 에 `original` 을 더하고 ffi.md 「check-ffi-sensitive.sh 가 보는 것」의 목록도 고쳤다. 지금 바인딩은 통과(`PreviewSegment.original` 은 `SensitiveText`). 사본에서 그 칸을 `kotlin.String` 으로 바꾸면 새 목록은 실패, 옛 목록은 통과 |
| 버리기 상태 | 데스크톱 D-52 와 같아 보완 결정이 필요 없다(코디네이터 판정). 위 「남은 것」의 D-78 보완 줄은 닫혔다 |

- **남은 것(리뷰 지적, 고치지 않음):** `failStrip` 직후(띠가 열린 채 내려가 `reportPreview(FAILED)` 를 `launch` 한 직후) 같은 칸이 돌아와 곧바로 「넣기」를 누르면 `reportInsert(INSERTED)` 도 `launch` 로 나간다. 두 코루틴은 같은 `scope`(메인 스레드)에 띄운 순서대로 시작하지만, 둘 다 Rust 의 `spawn_blocking` 으로 넘어가므로 끝나는 순서는 보장되지 않는다. `INSERTED` 가 먼저 닿으면 `insert_unconfirmed → inserted` 가 되고, 뒤에 온 `FAILED` 의 `report_preview` 는 `false`(이미 알린 발화)라 최종 상태는 `inserted` 로 맞다. 다만 그때는 `preview_ms`·`preview_edit_count`·수정 로그가 남지 않는다. 사람이 그 사이에 누르기는 어렵다고 보고 순서를 묶지 않았다 — 묶으려면 컨트롤러가 발화마다 알림을 한 줄로 세워 보내야 한다.
- **rebase:** main(`e35645c`, D-76 C 병합) 위로 옮겼다. 충돌은 없었고, 옮긴 뒤 바인딩 생성기를 다시 돌려 diff 가 없었다.
- **구분력(리뷰 반영분, 커밋 뒤 되돌림, 복구는 `git checkout HEAD --`, 끝에 `git status` 깨끗):** 조각을 옛 `pointerInput` + `detectTapGestures` 로 되돌리면 `aRevertibleSegmentHasANamedClickActionAndKeepsItsText` 가 실패하고, 되돌릴 수 없는 조각에도 `clickable` 을 붙이면 `aSegmentThatCannotRevertHasNoClickAction` 이 실패한다. 낱말 목록은 위 표대로 사본으로 봤다. 그 사이 한 번, 사본 검사 뒤 낱말 목록을 커밋 전에 `git checkout HEAD --` 로 되돌려 수정이 지워졌다(계약이 경고한 사고) — 바로 다시 넣고 커밋했다.
- **합친 트리의 검증(`e35645c` 위, 리뷰 반영 커밋까지):** `cargo fmt --all --check`·`cargo clippy --workspace --all-targets -- -D warnings` 통과, `check-ffi-sensitive.sh`·`check-forbidden-deps.sh` 통과, 바인딩 재생성 diff 없음. `cargo test --workspace --no-fail-fast`: `test result:` 줄 102개 합계 **통과 2348·실패 0·무시 59**(시험 줄 `ok` 2347, 병렬 출력 섞임 하나). Gradle `--rerun-tasks assembleDebug testDebugUnitTest lintDebug :lint-rules:test -Ptalkloft.hostFfiDir=target/debug` 성공: `:app` **51 통과**(새 `PreviewSegmentRowTest` 2), `:core-bridge` **36 가운데 1 건너뜀**·0 실패, `:lint-rules` **15 통과**, `TalkloftSensitiveLog` 지적 0. 띄운 것: Gradle 데몬, `cargo test` / 끈 것: `./gradlew --stop`.

## 지침 보고

- **무엇이 비었나:** 브리프의 「버리기는 D-78 이 정한 상태대로」 — D-78 은 버리기를 정하지 않는다. 다음 브리프에서 D-75 「입력」의 D-52 문장을 원본으로 적으면 된다. 저장소 지침에 넣을 문장은 없다.
- B 와 같이 셸에 `ANDROID_HOME` 이 없어 Gradle 마다 붙였다(개인 환경).
