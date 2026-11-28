# D-76 작업 F 판단 기록: 언어 팩과 동기화의 연결

- 날짜: 2026-11-28. 브랜치 `feat/packs-sync-f`(시작 커밋 `b32d699`). 무음 트랙.
- 원본: [D-76](../../adr/d-76-language-packs.md) 「동기화 (D-71 이 넘긴 것)」·「사용자 결정」·「구현 나누기」 F 줄. 설계: [언어 팩](../../guides/design/language-packs.md) 「기존 사용자와 새 사용자」·「가져온 팩」, [동기화](../../guides/design/sync.md) 「몫과 컬렉션」·「보류」.
- 앞 작업이 넘긴 것: [작업 B 판단 기록](2026-11-26-language-packs-b.md)·[작업 C 판단 기록](2026-11-28-language-packs-c.md) 「남은 것」의 F 몫, [D-71 작업 F 판단 기록](2026-11-28-sync-keys-f.md)(첫 동기화 「바꾸기」의 `language` 남기기와 `language_hide_at_risk` 는 거기서 끝남).

## 시작할 때 이미 있던 것

앞 작업들이 F 몫의 상당 부분을 이미 했다. 겹치지 않게 남은 것만 했다.

| F 의 할 일 | 시작할 때 | 이 작업 |
| --- | --- | --- |
| 사전 몫에 `language` 행이 실림 | `Scope::of` 가 `language` 를 사전 몫에 넣음(B), host 시험 `the_language_row_travels_with_the_dictionary_scope`(한 방향, `hide` 포함) | 두 기기 왕복 시험에 고르기·`hide`·프로필 `language` 를 함께 |
| 3판 → 2판의 `newer_schema` | sync 시험이 프로필 행으로만 봄 | `language` 문서 행으로 시험, 몫 셋이 보류됨을 확인 |
| 없는 가져온 팩을 고른 받은 값의 보류 | 사전 `language` 쪽 시험 둘(보류, 가져오면 풀림). 사유는 일반 `rejected` 의 진단 줄(한국어) | 프로필 `language` 쪽 시험, 사유 코드 `missing_language_packs` |
| 「동기화」 화면 문구 | 없음(일반 「맞지 않아 얹지 않았어요」 + 진단 줄) | 한·영 문구 |
| 「확인할 것」 | language-packs.md 의 작업 C 줄이 「코드로 재현하지 않았다」 | 재현 시험으로 고정 |

## 한 것

- **보류 사유 코드(`talkloft-sync`):** `HoldReason::Rejected` 에 `missing_language_packs: Vec<String>`(비면 저장하지 않음, `serde(default)` — 이미 `sync_scope.held_reason` 에 적힌 옛 사유도 읽힌다). `ApplyGate::check` 의 오류 꼴을 `String` 에서 `Refusal { message, missing_language_packs }` 로 바꿨다(`From<String>`·`From<&str>` 이 있어 기존 구현은 `.into()` 만).
- **host 게이트(`SettingsGate`):** 합친 값의 사전 `language.primary` 와 프로필마다의 `language.primary` 중 이 기기에 없는 팩(`packs::find` 가 못 찾음)을 모은다(`missing_language_packs`). 검증이 실패하면 그 팩을 가리킨 진단 줄(`….language.primary` 에서 그 `id` 를 든 오류)을 `message` 에서 빼고 `id` 로 옮긴다(`refusal`). 다른 문제는 진단 줄로 그대로 남는다.
- **데스크톱 셸:** `HeldView::Rejected` 에 `missing_language_packs`, 바인딩 재생성.
- **UI:** `syncLogic.ts` `heldText` — 팩이 있으면 「이 기기에 없는 언어 팩 ja를 가리키는 설정을 받았어요. 그 팩을 가져오면 적용돼요.」, 다른 진단 줄이 있으면 일반 문구와 그 줄이 뒤따름. 한·영 사전 `sync.held.missingLanguagePacks`(한국어는 `objectParticle` 로 을/를). `Sync.tsx` 는 이미 `scopeNote` 의 문구·진단 줄을 보이므로 고치지 않았다.
- **시험:**
  - host `language_choice_hide_and_profile_language_round_trip_between_two_devices`: A 가 고른 주 언어 팩·혼용 언어·프로필 `language` 가 B 의 실행 중 설정에 오고, B 에서 끈 팩 항목(`hide`)이 A 로 돌아온다.
  - host `a_received_profile_language_missing_here_is_held_until_the_pack_is_imported`: 프로필 몫째 보류, 사유에 `["ja"]` 만, 상태(`status`)에도 남음, 팩을 가져오면 다음 동기화가 얹고 그 프로필이 `ja` 로 받아쓴다.
  - host `a_missing_pack_and_another_problem_keep_both_in_the_hold_reason`: 없는 팩 + 없는 제공자 → 팩은 `id`, 제공자는 진단 줄.
  - host `a_received_language_pack_missing_here_holds_the_dictionary_scope`(고침): 사유가 `missing_language_packs == ["ja"]`, 진단 줄은 빔.
  - host `a_language_choice_made_before_receiving_the_upgrade_hide_wins_and_revives_the_item`: language-packs.md 「확인할 것(작업 C)」의 재현.
  - sync `newer_schema_language_row_holds_every_scope_of_the_document_collection`.
  - 셸 `hold_reasons_become_screen_values_without_losing_the_messages`(고침), UI `a received value that picks a language pack missing here names only the pack id`(한·영, 다른 문제와 함께).
- **문서:** sync.md(「몫과 컬렉션」의 `language` 줄, 「보류」 표의 `rejected` 와 문서 행 보류·화면 문구 줄, 「시험」 host 줄), language-packs.md(상태, 「확인할 것(작업 C)」, 「판이 다른 기기 사이의 동기화」, 「가져온 팩」의 동기화 줄).

## 브리프에 없던 판단

1. **사유 코드를 새 변형이 아니라 `rejected` 의 칸으로 두었다.** 없는 팩과 없는 제공자가 한 몫에 함께 올 수 있다(같은 프로필 몫). 새 변형(`missing_language_pack`)으로 두면 한쪽 문제를 잃거나 변형을 둘 겹쳐야 한다. 칸이면 화면이 팩 문구 + 나머지 진단 줄을 함께 보인다. sync 크레이트는 config 를 모르므로 팩을 찾는 일은 host 게이트가 하고, sync 는 `id` 목록을 옮기기만 한다.
2. **팩 `id` 는 진단 문자열을 읽지 않고 합친 값에서 직접 찾는다.** 진단 줄을 `message` 에서 뺄 때만 경로(`….language.primary`)와 `` `id` `` 를 맞춰 본다. 빈 `id`(「주 언어 팩이 비었다」)는 없는 팩이 아니라 틀린 값이라 넣지 않고 진단 줄로 남긴다.
3. **3판 → 2판 시험은 「지금 판 + 1 → 지금 판」으로 흉내 냈다.** 옛 판 실행 파일을 시험에서 돌릴 수 없다. 봉투의 `schema` 는 쓴 앱의 판이라 두 경우가 같은 길을 탄다. 시험을 쓰다 확인한 것: 더 새 판 행은 평문을 읽지 않아 자연 키를 모르므로 `language` 행 하나로 **프로필·사전·프롬프트 몫 셋이 모두** 보류된다(처음엔 사전 몫만 보류된다고 짐작한 시험이 실패했다). 설계(sync.md 「읽지 못한 행은 … 문서 행이면 프로필·사전·프롬프트 셋」, language-packs.md 「모든 행」)와 맞고, 그 결과를 문서 두 곳에 한 줄씩 더했다.
4. **영어 내장 팩이 아직 없어(D-76 D 진행 중) 왕복 시험은 두 기기 모두에 가져온 `ja`(내장 `ko` 의 `id` 만 바꾼 것)를 둔다.** 처음 `en` 으로 쓴 시험이 「언어 팩 `en` 이 이 기기에 없다」로 실패했다. D 가 병합된 뒤 `en` 으로 바꿀 수 있지만 지금 꼴도 같은 길을 본다.
5. **「확인할 것(작업 C)」는 막지 않고 시험으로 고정했다.** 받기 전 첫 고르기가 판 올림 `hide` 를 이기는 것은 D-76 C 가 정한 「막지 않고 보이게」이고, D-71 F 가 첫 동기화 미리보기의 `language_hide_at_risk` 로 알림을 더했다. 이 작업은 그 대가가 실제로 재현됨(지운 1단계 항목 `talkloft` 가 A 의 STT 용어로 돌아옴)을 host 시험으로 보이고 문단 머리를 「재현해 동작으로 고정」으로 바꿨다.
6. **D-76 「확인할 것」 끝 줄(내장 팩 `revision` 이 기기마다 다를 때 정리 결과가 달라지는 것이 문제인가)은 풀지 않았다.** 실제 두 기기에서 앱 판을 달리 쓰는 사용으로만 볼 수 있다. 확정 결정 문서는 고치지 않으므로 language-packs.md 「가져온 팩」 동기화 줄에 「남는다」와 지금 동작(설정 DB 판이 같으면 모두 오감, 다르면 `newer_schema`)을 적었다.

## 구분력

수정을 먼저 커밋(`28693a0`)한 뒤 프로덕션 코드를 되돌려 보고 `git checkout HEAD -- <파일>` 로 복구했다. 매번 `git status` 가 깨끗했다.

| 되돌린 것 | 실패한 새 시험 |
| --- | --- |
| host `missing_language_packs` 가 늘 빈 목록 | `a_received_profile_language_missing_here_…`, `a_missing_pack_and_another_problem_…`, `a_received_language_pack_missing_here_…` (3개) |
| UI `heldText` 가 팩 칸을 보지 않음 | `a received value that picks a language pack missing here names only the pack id` |
| 셸 `HeldView` 가 팩 칸을 버림 | `hold_reasons_become_screen_values_without_losing_the_messages` |
| sync `Scope::of("language")` 를 `None`(동기화 안 함) | `language_choice_hide_and_profile_language_round_trip_between_two_devices` |
| sync 봉투 열기의 판 비교를 `schema > supported + 1` | `newer_schema_language_row_holds_every_scope_of_the_document_collection` |

- 덮지 못한 것: `Scope::of("language")` 를 `Prompts` 로 바꾸면 왕복 시험은 **통과한다**(프롬프트 몫도 켜져 있어 오간다). 몫 이름은 기존 시험 `the_language_row_travels_with_the_dictionary_scope`(변경 기록 `kinds == ["dictionary"]`)와 sync `scope` 시험이 본다.
- `a_language_choice_made_before_receiving_the_upgrade_hide_wins_and_revives_the_item` 은 새 코드가 아니라 기존 동작의 재현이라 되돌릴 프로덕션 코드가 없다.

## 검증

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: 통과.
- `cargo test --workspace --no-fail-fast`: 통과 2,386 · 실패 0 · 무시 60(결과 줄 104개).
- UI(`pnpm --filter talkloft-ui typecheck`·`lint`·`test`·`build`): 통과, 시험 359개(새 시험 하나 포함).
- 바인딩 재생성(`cargo run -p talkloft-app --example export_bindings`): `HeldView` 의 `missing_language_packs` 만 바뀜, 커밋함.

## 사람이 확인할 것

- 실제 앱의 「동기화」 화면에서 보류된 몫 아래 문구가 한·영으로 읽히는지(두 기기, 한쪽에만 가져온 팩). 무음 트랙이라 앱을 띄우지 않았다.

## 남은 것

- D-76 「확인할 것」 끝 줄(내장 팩 `revision` 차이의 실제 영향) — 실제 사용 뒤.
- D-76 D 병합 뒤 왕복 시험의 `ja` 를 내장 `en` 으로 바꿀지(선택).
