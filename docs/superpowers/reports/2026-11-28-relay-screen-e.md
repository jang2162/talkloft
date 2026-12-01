# D-74 작업 E(무음 부분: 데스크톱 「릴레이」 화면) 판단 기록

[D-74](../../adr/d-74-model-relay-and-integrated-pipeline.md) 「구현 나누기」의 E 가운데 무음 트랙 몫을 하며 내린 판단을 남긴다. 설계의 원본은 [모델 릴레이와 통합 처리](../../guides/design/relay.md)(「연결과 끊기」·「데스크톱 화면(작업 E)」)와 [설정](../../guides/design/config.md)(「설정 창의 틀」·「설정 화면: 정리 방식(LLM)」·「음성 인식(STT) 방식」·「프로필」)이다. 실제 앱·실제 데이터 폴더·키체인을 쓰지 않았다. 릴레이는 시험 안에서 루프백 임의 포트(`127.0.0.1:0`)·임시 폴더로 띄우고 시험이 끝나면 끈다. 업스트림은 wiremock 이다.

## 범위

- `crates/host`: 새 모듈 `relay/link.rs` — `connect`·`disconnect`·`RelaySettings`(저장된 설정 읽기·쓰기 경로·보안 저장소)·`RelayLinkError`(`code()`·`key_path()`)·`gateway_users`·`token_name`·`token_reference`·`uri_code`. `relay.rs` 에 `relay_disclosure`(방식 고르기 없이 릴레이 ID 로 전송 표시, `pipeline_disclosure` 가 이것을 부른다). 시험 `relay/link/tests.rs`(8).
- `crates/ffi`: `relay.rs` 의 `connect`·`disconnect` 가 host 흐름을 부른다(겉면·오류 갈래는 그대로, 바인딩 diff 없음). 트리거 시험(`a_failed_connect_leaves_neither_a_token_nor_a_relay_entry`)은 그대로 두고 설명만 「한 번의 쓰기」로 고쳤다.
- `apps/desktop/src-tauri`: 새 모듈 `relay.rs`(명령 `relay_screen`·`relay_connect`·`relay_check`·`relay_disconnect`, 화면 값, 칸 쓰기의 바꿀 것, 흐름 `connect_flow`·`check_flow`·`disconnect_flow`), 시험 `relay/tests.rs`(6). 경로 `/relay`(`events::route`). 칸 쓰기: `ScreenEdit::SetIntegrated`·`UseRelayForLlm`, `SpeechEdit::UseRelay`, `ProfileEdit::SetPipelineMode`. 화면 값: `SpeechView.gateway`·`LlmView.gateway`, `ProfileView.pipeline`·`pipeline_steps_here`. 칸 거절 코드 8개(`no_relay`·`relay_id`·`relay_uri_scheme`·`relay_uri_version`·`relay_uri_newer`·`relay_uri_token`·`relay_uri_address`·`relay_address`)와 `fieldErrors.shell.json` 재생성. dev 의존에 `talkloft-relay`.
- `apps/desktop/ui`: `settings/Relay.tsx`·`relayLogic.ts`(+시험 7), 내비 「관리」의 「릴레이」(동기화 다음, 아이콘 `relay`), 「음성 인식」 「내 서버」 칸과 「정리」 자체 서버 칸의 「릴레이 주소 쓰기」, 프로필 「받아쓰기」 탭의 「처리 방식」, 「동기화」 기기 목록의 릴레이 해제 안내, ko/en 문구(`settings/relay.ts`, `fieldErrors`, `prefs`, `profiles`, `sync`, `frame`). 바인딩(`bindings.ts`) 재생성.
- 문서: relay.md(「지금 코드에 있는 것」, host 표, 새 절 「연결과 끊기」·「데스크톱 화면(작업 E)」), config.md(내비 표, 정리·음성 인식 표의 「릴레이 주소 쓰기」, 프로필 받아쓰기 탭의 처리 방식), ffi.md(「릴레이」의 연결·끊기를 host 흐름·한 번의 쓰기로).
- 건드리지 않은 것: `apps/desktop/src-tauri/src/dictation/`(받아쓰기 흐름이 통합 처리로 녹음을 시작하는 자리), 녹음 알약의 `warming` 표시 — 음성 트랙 몫이다. ffi 는 relay 쪽만 고쳤다(D-75 E 가 ffi sync 를 고치는 중).

## 브리프·결정에 없던 판단

| 자리 | 고른 것 | 까닭 |
| --- | --- | --- |
| host 로 옮길 때 쓰기 경로를 어떻게 받나 | trait `RelaySettings`(`stored_settings`·`write_settings`·`secrets`). `Host` 가 구현하고, 데스크톱은 앱의 `Services::write_settings`(단축키·STT·로그 뒤처리)를 감싼 `AppSettings` 로 구현한다 | 데스크톱이 `Host::write_settings` 를 바로 부르면 실행 중 구성은 바뀌어도 앱 뒤처리(`after_settings_change`)가 빠진다. host 가 Tauri 를 모르게 하면서 두 길이 같은 흐름을 쓰는 가장 작은 꼴이다 |
| 연결·끊기의 설정 쓰기 | **한 번의 쓰기**(`Change::Batch`)로 바꿨다. 앞(ffi)은 칸마다 쓰기 두세 번이었다 | 쓰기 경로는 끝 상태 하나만 검증하고 실패하면 아무것도 쓰지 않는다. 그래서 「`pipeline.relays.<id>` 는 썼는데 `pipeline.relay` 에서 실패」 같은 반쯤 쓴 상태와 그것을 걷는 되돌리기(`RemoveKey`)가 필요 없어졌고, 남는 되돌리기는 새 릴레이의 토큰뿐이다. 끊기도 「쓰기마다 검증을 지나는 순서」 제약이 사라진다. ffi 의 트리거 시험(`"relays"`·`"relay":` 두 조건)은 그대로 통과한다 — 두 조건 모두 그 한 번의 쓰기를 실패시킨다 |
| 다시 연결이 실패했을 때 | 토큰을 지우지 않는다(앞과 같다). host 시험 `a_failed_reconnect_keeps_the_relay_usable` 을 더했다 | 이미 새 토큰으로 덮였고 앞 토큰은 없다. 지우면 남은 설정이 토큰 없는 릴레이가 된다. 새 토큰이 남아 설정 주소와 어긋날 수 있지만, 같은 링크로 다시 붙이면 맞는다 |
| 데스크톱이 연결하는 릴레이 ID | 화면은 릴레이 하나를 다룬다: `pipeline.relay`(있는 릴레이일 때), 없으면 `pipeline.relays` 의 첫 것. 그 ID 로 다시 연결하고, 없으면 `home`(`DESKTOP_RELAY_ID`) | URI 에 ID 가 없다. 데스크톱 화면은 붙여넣기 칸 하나라 ID 를 묻지 않았다. 그 결과 데스크톱에서는 부작용 ②가 「쓰는 릴레이가 다른 릴레이로 바뀐다」가 아니라 「지금 릴레이의 주소·토큰이 바뀐다」가 된다 — 「다른 링크로 다시 연결」 카드가 그것을 알린다. `home` 은 설계 문서 예시와 같은 이름이다. 가져오기로 꼴 밖 ID(`Home`)가 들어온 설정이면 다시 연결은 `relay_id` 로 거절되고, 끊은 뒤 연결하면 된다 |
| 주소 + 토큰 따로 넣는 칸 | 첫 판에 두지 않았다(링크 붙여넣기만, 브리프대로) | D-74 7 은 「연결 URI 붙여넣기, 또는 주소 + 토큰」이라 했지만 `token create` 가 늘 링크를 보이고, 칸을 둘 더 두면 토큰 글칸이 하나 더 생긴다. 필요하면 host `connect` 앞에 URI 를 만드는 함수 하나로 붙는다 |
| 연결 링크 칸 | `type="password"`, 연결하면 비운다 | 링크에 토큰이 있다(동기화 연결 코드 칸은 글칸이지만 그 화면은 코드를 보이는 곳이기도 하다) |
| 「통합 처리로 받아쓰기」 끄기 | `pipeline.mode` 키를 지운다(기본 `steps`) | 앱 기본값과 같은 값을 사용자 값으로 굳히지 않는다(config.md 「기본 설정」과 같은 규칙). 끊기는 D-74 대로 `steps` 를 값으로 쓴다(ffi 와 같은 흐름) |
| 통합 처리 거절 코드 | `no_relay` 하나를 기기 칸(`config`/`pipeline.mode`)·프로필 칸(`profiles`/`pipeline.mode`)·「릴레이 주소 쓰기」 둘이 같이 쓴다. 문장 「릴레이를 먼저 연결한다」 | 원격 STT 의 `no_remote_server`·`profile_no_remote_server` 처럼 둘로 나눌 만큼 안내가 다르지 않다(어디서든 「릴레이」 화면에서 연결한다) |
| 쓰는 릴레이의 기준 | `pipeline.relay` 가 있는 릴레이를 가리킬 때만(「쓰는 릴레이」). `pipeline.relays` 에 있어도 `pipeline.relay` 가 없으면 통합 처리·게이트웨이를 거절한다 | 기기 `mode: integrated` 는 `pipeline.relay` 없이 검증이 거절하고, 프로필 통합 처리도 `pipeline.relay` 가 있어야 실제로 릴레이로 간다(`integrated_relay`). 화면이 거절해야 「저장했는데 단계별」이 없다 |
| 「릴레이 주소 쓰기」의 모델 | 이미 있는 「내 서버」·`local` 은 모델을 그대로 두고 주소·키만 바꾼다. 새로 만들 때만 모델 `relay` | 게이트웨이는 요청의 `model` 을 보지 않는다(relay.md 「게이트웨이」). 모델을 덮으면 릴레이를 떼고 원래 서버로 돌아갈 때 사람이 다시 적어야 한다 |
| LLM 게이트웨이를 어느 제공자에 | `llm.providers.local`(정리 탭의 자체 서버 칸). 체인은 바꾸지 않는다 | D-74 「LLM 화면이 『릴레이 주소 쓰기』 단추로 `openai_compatible` 제공자를」. 화면의 자체 서버 칸이 그 제공자 하나다. 쓰는 동안 칸 아래에 「준비 운전을 보내지 않는다」(D-74 「대가」)를 보인다 |
| 끊을 때 게이트웨이 제공자 | 지우지 않는다. 끊기 카드에 「릴레이 주소를 쓰는 제공자(…)는 끊으면 키가 없어진다」 | 제공자는 사람이 「릴레이 주소 쓰기」로 쓴 값이다. 앱이 함께 지우면 사람이 모르게 값이 바뀐다(규칙 6). 키 없음은 API 키 화면과 기존 키 문제 알림이 보인다 |
| 전송 표시를 통합 처리를 켜기 전에도 | host `relay_disclosure(config, id, profile, info)` 를 더해 「릴레이」 화면은 방식과 상관없이 기기 설정(프로필 없음)으로 보인다 | `pipeline_disclosure` 는 통합 처리일 때만 값이 있다. 켜기 전에 무엇이 나가는지 보여야 사람이 고른다 |
| 연결 확인을 언제 | 「연결 확인」을 누를 때와 화면을 연 때 한 번(연결돼 있을 때) | D-74 7 「업스트림 상태(그 화면을 연 때의 `/v1/info` 한 번)」. 규칙 11 의 「주기적으로 묻지 않는다」 안이다 |
| 해제 안내(D-74 「대가」) | 「연결 끊기」 카드: 이 기기 토큰을 지운다 / 릴레이 서버 토큰은 남는다 — `talkloft-relay token revoke <기기 이름>` / 동기화에 연결했으면 동기화 기기 목록에서도. 「동기화」 기기 목록: 릴레이도 쓰면 릴레이 서버에서 토큰도 해제 | 기기 목록 대신이다 — 릴레이에는 기기 목록 API 가 없다(관리 하위 명령뿐). 「동기화」 쪽은 릴레이 연결 여부를 모르는 화면이라 「릴레이도 쓰고 있으면」 조건문으로 늘 보인다 |
| 프로필 「처리 방식」 자리 | 「받아쓰기」 탭(「음성 인식」 묶음) 맨 위, 분할 단추 셋 | D-74 「프로필 편집 『받아쓰기』 탭에 『처리 방식』」. 처리 방식이 STT 방식보다 먼저 갈린다(통합 처리면 STT 방식은 폴백이다) |

## 루프백 끝단 시험

`apps/desktop/src-tauri/src/relay/tests.rs` 의 `a_desktop_connect_is_checked_against_a_loopback_relay`: wiremock 업스트림(`GET` 은 404 — 상태 확인에서 살아 있음) 뒤에 실제 `talkloft-relay` 를 `127.0.0.1:0` 에 띄우고(토큰 SQLite 는 임시 폴더), 임시 데이터 폴더의 `Runtime`(메모리 보안 저장소)에서 명령과 같은 흐름으로 `connect_flow(토큰 URI)` → 화면 값(릴레이 `home`, 쓰는 중, 통합 처리 꺼짐, 전송 표시는 업스트림 없이, `Debug` 에 토큰 없음) → `check_flow`(묶음 읽음, 업스트림 `gpu`(STT)·`gpu-llm`(LLM), 클라우드 없음) → 틀린 토큰 링크로 다시 연결(`reconnected`) → `unauthorized` → `disconnect_flow` → 화면에 릴레이 없음, 연결 확인 `unknown_relay`. 명령 자체(Tauri `State`)는 그 흐름을 앱의 쓰기 경로로 부를 뿐이라 시험하지 않았다.

## 검증

- `cargo fmt --all --check`: 통과.
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 없음.
- `cargo test --workspace --no-fail-fast`(보강 시험을 넣은 뒤): 시험 묶음 106개, 통과 2433·실패 0·무시 65. 새 시험: host `relay::link` 8, 데스크톱 `relay::tests` 6(루프백 릴레이 끝단 1 포함), ffi 는 그대로(옮긴 흐름을 지난다).
- `scripts/check-ffi-sensitive.sh`: 통과. ffi 바인딩 재생성(`scripts/gen-ffi-bindings.sh`) diff 없음(겉면 그대로).
- 데스크톱 바인딩: `cargo run -p talkloft-app --example export_bindings` 뒤 diff 를 커밋했다(`bindings.ts` +141·−3). 다시 돌려도 diff 없음.
- UI(CI 와 같은 명령): `pnpm --filter talkloft-ui typecheck` 통과, `lint`(oxlint `--deny-warnings`) 통과, `test` 366개 통과·실패 0, `build` 성공(청크 크기 경고는 앞부터 있던 것).

### 구분력

수정을 커밋(`c402291`·`4ae7894`)한 뒤 프로덕션 코드를 하나씩 되돌려 해당 시험을 `--no-fail-fast` 로 돌리고 `git checkout HEAD -- <파일>` 로 복구했다(매번 `git status` 깨끗).

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| M1 연결 실패 때 새 릴레이 토큰을 걷지 않음 | host `a_failed_write_leaves_neither_a_token_nor_a_relay_entry`, ffi `a_failed_connect_leaves_neither_a_token_nor_a_relay_entry` |
| M2 주소 사전 검사를 끔 | host `bad_ids_links_and_addresses_are_refused_before_the_token_is_stored`, ffi `bad_links_ids_and_addresses_are_refused_before_anything_is_written`·로그 시험 둘 |
| M3 끊기가 `pipeline.mode` 를 `steps` 로 되돌리지 않음 | host `disconnect_turns_integrated_off…`, ffi 끊기 시험 둘 |
| M4 다시 연결이 릴레이 칸을 통째로 덮음 | host `reconnecting_keeps_the_other_fields…`, ffi `reconnecting_keeps_the_other_relay_fields` |
| D1 「통합 처리로 받아쓰기」가 릴레이 없이 켜짐 | `integrated_needs_a_relay_and_turning_it_off_removes_the_key` |
| D2 프로필 통합 처리가 릴레이 없이 저장됨 | `a_profile_picks_integrated_only_with_a_relay_and_a_synced_one_is_steps_here` |
| D3 「단계별로 처리」 표시가 늘 꺼짐 | 같은 시험 |
| D4 STT 게이트웨이가 키를 쓰지 않음 | `use_relay_writes_the_gateway_into_the_own_server_slots` — **첫 판에서는 잡히지 않았다**(아래 진단) |
| D5 STT 게이트웨이가 모델을 덮음 | 같은 시험 |
| D6 연결 확인 결과가 업스트림을 버림 | `a_desktop_connect_is_checked_against_a_loopback_relay` |
| D7 연결이 늘 `home` ID 로 감 | `a_paste_reconnects_the_relay_on_screen_instead_of_adding_one` — **첫 판에서는 잡히지 않았다**(아래 진단) |
| D8 통합 처리 프로필 목록(부작용 ①)이 비음 | `a_profile_picks_integrated_only…` |
| D9 `http` 주소 거절의 코드가 다름 | `bad_links_are_field_errors_with_codes` |
| D10 LLM 게이트웨이가 키를 쓰지 않음 | `use_relay_writes_the_gateway_into_the_own_server_slots` |
| U1 해제 안내가 동기화 기기 목록을 빼먹음 | `relayLogic.test.ts` 「해제 안내」·「영어 문구」 |
| U2 전송 표시가 자체 서버 수를 빼먹음 | `relayLogic.test.ts` 「연결 확인 뒤 자체 서버 수와 클라우드 회사 이름」 |

진단(D4·D7): D4 — 첫 판 시험은 「내 서버」가 없을 때(새로 만드는 갈래, 키가 정의에 들어 있다)만 키를 보고, 이미 있는 서버 갈래는 주소·키가 이미 게이트웨이 값인 상태에서 모델만 보았다. 그래서 그 갈래의 키 쓰기를 지워도 끝 상태가 같았다. 이미 있는 서버의 주소를 다른 값으로, 키를 없애 둔 뒤 다시 쓰고 주소·키·모델을 모두 단언하게 고쳤다. D7 — 끝단 시험이 빈 설정에서 시작해 화면의 릴레이 ID 와 기본 ID 가 같았다(`home`). 다른 ID(`office`)의 릴레이가 이미 있을 때 붙여넣기가 그 릴레이에 다시 연결하는지(릴레이가 늘지 않는지) 보는 시험을 더했다. 둘 다 보강을 커밋(`edb35b6`)한 뒤 다시 되돌려 실패를 보았다.

## 사람이 확인할 것

- 실제 앱에서: 내비 「릴레이」 → 실제 릴레이의 `token create` 링크 붙여넣기 → 화면을 연 때의 연결 확인·업스트림 줄 → 「통합 처리로 받아쓰기」 켜기·끄기 → 「연결 끊기」 뒤 키체인에 `relay-home` 이 남지 않는지, `pipeline.relays` 에 참조만 있었는지(시험은 메모리 보안 저장소다).
- 「음성 인식」 「내 서버」·「정리」 자체 서버 칸의 「릴레이 주소 쓰기」 단추가 연결 뒤에만 보이고, 누른 뒤 연결 확인이 게이트웨이로 되는지.
- 프로필 「받아쓰기」 탭 「처리 방식」: 릴레이 없이 「통합 처리」를 누르면 칸 옆 「릴레이를 먼저 연결해요」, 동기화로 온 통합 처리 프로필은 「이 기기에 릴레이가 없어 단계별로 처리해요」.
- 영어 화면에서 위 문구들(D-70).

## 남은 것

- **작업 E 음성 트랙:** 데스크톱 받아쓰기 흐름(`dictation/`)이 `Assembly::integrated_pipeline` 으로 `start_integrated` 를 부르는 자리, `set_integrated_prompt`, 녹음 알약의 `warming` 표시, 실제 녹음 확인. 지금은 통합 처리를 켜도 데스크톱 발화는 단계별이다 — 화면만 먼저 들어갔다는 것을 사람이 알아야 한다(「통합 처리로 받아쓰기」를 켠 설정은 음성 트랙 작업이 들어오는 때부터 쓰인다). → 2026-12-01 음성 트랙 작업이 이었다([판단 기록](2026-12-01-relay-desktop-voice.md)). 아래 「리뷰 반영」의 「아직 단계별」 경고·`DESKTOP_USES_INTEGRATED`·`steps_disclosure` 도 그 작업이 걷었다.
- 주소 + 토큰을 따로 넣는 연결 칸(위 판단).
- 가져오기·동기화로 꼴 밖 릴레이 ID 가 새로 들어오는 것을 막는 쓰기 경로의 「이전에 없던 오류만 거절」(relay-ffi-f 「남은 것」 그대로).

띄운 것: 시험 안의 루프백 릴레이·wiremock / 끈 것: 릴레이·wiremock(시험이 끝날 때). 앱·데몬은 띄우지 않았다.

## 리뷰 반영 (2026-11-28, 리뷰 판정 「고친 뒤 병합」)

main `3a065e8` 위 그대로라 rebase 하지 않았다. 고친 것은 커밋 `efad7e0`.

| 지적 | 반영 |
| --- | --- |
| 1. 데스크톱 dictation 이 아직 `start_integrated` 를 부르지 않는데 화면이 통합 처리를 현재형 사실로 말한다 | 숨기지 않고(프로필은 동기화돼 Android 가 쓴다) 경고 「이 판의 데스크톱은 아직 단계별로 처리해요. 켠 값은 저장돼 Android 와 다음 판에서 쓰여요」(ko/en)를 화면 머리·통합 처리 카드·프로필 「처리 방식」 칸에 둔다. intro·통합 처리 hint·부작용 ① 두 문장·프로필 `pipelineHint` 를 「통합 처리를 쓰는 기기(판)에서」 조건형으로 고쳤다. 전송 표시는 지금 실제로 가는 곳을 먼저 말한다 — 「지금 이 기기는 단계별로 처리해요 — 릴레이로는 아무것도 가지 않아요」, 음성 인식은 기기 설정의 `SttDisclosure`(새 칸 `RelayScreenView.steps_disclosure`, 없으면 「이 기기에서」), 정리는 「정리」 탭을 가리킨다. 릴레이 쪽은 「통합 처리를 쓰면 …이 릴레이(host)로 전송돼요」. 스위치는 `relayLogic.ts` 의 `DESKTOP_USES_INTEGRATED = false` 하나다. **음성 트랙 작업(데스크톱 dictation 에 통합 처리를 잇는 작업)이 이 값을 켜고 경고·「지금은 단계별」 줄과 그 시험 단언을 걷는다**(relay.md 「데스크톱 화면(작업 E)」에도 적었다) |
| 2. 「릴레이 주소 쓰기」가 기존 STT 내 서버·`llm.providers.local` 주소를 확인 없이 덮는다 | 이미 다른 주소가 있으면 누른 뒤 「지금 주소(X)를 릴레이 게이트웨이(Y)로 바꾸고 키도 릴레이 토큰으로 바꿔요. 앞 주소는 되돌릴 수 없어요」와 「바꾸기」·「그대로 두기」를 보인다(`GatewayButton`, 문장은 `gatewayReplaceText`). 주소가 없거나 이미 게이트웨이면 바로 쓴다. 리뷰의 nit(`local` 이 `anthropic` 종류여도 주소·키만 씀)도 고쳤다: `openai_compatible` 이 아니면 제공자를 게이트웨이로 통째로 쓴다 |

시험: `render.test.ts`(릴레이 화면 부품을 두 언어로 그려 경고가 두 자리에 있고 무조건 「…릴레이로 전송돼요」 줄이 없는지, 프로필 칸의 경고, 단추의 처음 그림), `relayLogic.test.ts`(경고 문장과 스위치 값, 전송 표시 줄 순서, 덮기 확인 문장), Rust `use_relay_for_llm_rewrites_a_local_of_another_kind`, 끝단 시험에 `steps_disclosure` 단언. 단추를 누른 뒤의 확인 단계는 정적 그림 시험이라 그리지 못한다 — 확인할지는 `gatewayReplaceText` 가 정하고 그 함수를 시험한다.

구분력(커밋 `efad7e0` 뒤 되돌리고 `git checkout HEAD --` 로 복구, 매번 `git status` 깨끗):

| 되돌림 | 실패한 시험 |
| --- | --- |
| `DESKTOP_USES_INTEGRATED = true` | 렌더 시험 둘(릴레이 화면·프로필 칸), `relayLogic` 넷(경고·전송 표시 둘·영어) |
| 통합 처리 카드에서 경고를 뺌 | 「릴레이 화면: 데스크톱은 아직 단계별이라는 경고…」(두 자리 수) |
| 프로필 칸에서 경고를 뺌 | 「프로필 「처리 방식」 칸도 같은 경고를 보인다」 |
| 전송 표시에서 「지금은 단계별」 줄을 뺌 | 렌더 시험, `relayLogic` 셋 |
| 덮기 확인을 늘 건너뜀 | 「릴레이 주소 쓰기: 다른 주소를 덮을 때만 묻는다」 |
| `local` 종류를 보지 않음 | `use_relay_for_llm_rewrites_a_local_of_another_kind` |

검증(고친 트리): `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 없음, `cargo test --workspace --no-fail-fast` 시험 묶음 106개 통과 2434·실패 0·무시 65, `check-ffi-sensitive` 통과, 데스크톱 바인딩 재생성 diff 를 커밋했고(`steps_disclosure`) 다시 돌려도 diff 없음, ffi 바인딩 diff 없음. UI: `pnpm --filter talkloft-ui typecheck`·`lint` 통과, `test` 371개 통과·실패 0, `build` 성공. 띄운 것: 시험 안 루프백 릴레이·wiremock / 끈 것: 모두.
