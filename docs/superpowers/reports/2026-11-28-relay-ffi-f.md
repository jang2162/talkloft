# D-74 작업 F(ffi 릴레이 연결) 판단 기록

[D-74](../../adr/d-74-model-relay-and-integrated-pipeline.md) 「구현 나누기」의 F 를 하며 내린 판단을 남긴다. 설계의 원본은 [Android FFI](../../guides/design/ffi.md)(「릴레이」·「받아쓰기 세션」)와 [모델 릴레이와 통합 처리](../../guides/design/relay.md)(「Android ffi(작업 F)」)다. 무음 트랙이고 에뮬레이터·실제 앱·실제 데이터 폴더·키체인을 쓰지 않았다. 릴레이는 시험 안에서 루프백 임의 포트(`127.0.0.1:0`)·임시 폴더로 띄우고 시험이 끝나면 끈다. 업스트림은 wiremock 이다.

## 범위

- `crates/ffi`: 새 모듈 `relay.rs` — `pipeline_settings`·`connect_relay`·`disconnect_relay`·`check_relay`·`pipeline_disclosure` 와 레코드(`PipelineSettingsView`·`RelayView`·`RelayCheckView`·`RelayUpstreamView`·`RelayDestinationView`·`RelayUpstreamRole`·`RelayUpstreamStatus`·`PipelineDisclosureView`·`PipelineSendsView`). `session.rs` — 통합 처리 길(`integrated_start`, `start_integrated`, 폴백 체인, `NotifyingPipeline`, `forward_warming`, `set_integrated_prompt`, `DictationOutcome.relay_outcome`). 시험 `relay_tests.rs`(6) 와 `session_tests.rs`(3, 그 가운데 하나는 뒤집은 `no_stt` 시험). dev 의존에 `talkloft-relay`.
- 바인딩 재생성(`crates/ffi/bindings/kotlin`).
- `apps/android/core-bridge`: `Talkloft` 에 다섯 메서드, `RealTalkloft`·`FakeTalkloft`, `DictationResult.relayOutcome`(기본 `null`), `FakeContractTest` 시나리오 넷.
- host·core·config 는 고치지 않았다(작업 D 가 만든 `integrated_pipeline`·`pipeline_disclosure`·`check`·`device_cleaner`·`set_integrated_prompt` 를 그대로 부른다). 데스크톱 `dictation/` 은 건드리지 않았다.
- 문서: ffi.md(상태 줄, 겉면 표, `no_stt` 줄, 통합 처리 줄, 결과 표의 `relayOutcome`, 읽기 레코드, 새 절 「릴레이」, 오류 표, 시험, 「다음 작업」의 D-74 줄), relay.md(「지금 코드에 있는 것」, 새 절 「Android ffi(작업 F)」), android.md(가짜 파사드 계약 줄).

## 브리프·결정에 없던 판단

| 자리 | 고른 것 | 까닭 |
| --- | --- | --- |
| 릴레이 ID 를 누가 정하나 | Kotlin 이 `connect_relay(relayId, uri)` 로 준다. 꼴은 영문 소문자·숫자·`-`·`_`, 1~32자(`Config { relay_id }`) | URI 에는 ID 가 없다(relay-proto). ID 는 설정 키 경로(점으로 나눔)와 보안 저장소 이름 `relay-<id>` 에 그대로 들어가 점·공백을 막아야 한다. 설정 검증에는 ID 꼴 규칙이 없어 ffi 가 본다 — 데스크톱 화면(작업 E)도 같은 규칙이 필요하면 config 로 옮긴다 |
| 연결이 `pipeline.relay` 도 쓰나 | 쓴다. `pipeline.mode` 는 쓰지 않는다 | D-74 7 은 Android 에서 「연결하면 같은 화면의 『통합 처리로 받아쓰기』를 사람이 확인해 `integrated` 를 쓴다」고 했다. `pipeline.relay` 가 없으면 그 확인이 `pipeline.mode` 만 써서는 통합 처리가 되지 않는다(검증 오류). `pipeline.relay` 만으로는 기기 방식이 `steps` 인 동안 `integrated` 를 고른 프로필만 릴레이로 간다 — 사람이 그 프로필을 그렇게 정했다 |
| 주소 사전 검사 | 토큰을 넣기 전에 `relay_url_problem`(설정 검증과 같은 함수)으로 보고, 쓰기 경로와 같은 오류 `Config { invalid, "pipeline.relays.<id>.base_url" }` 를 낸다 | 쓰기 경로에만 맡기면 토큰이 보안 저장소에 한 번 들어갔다가 지워진다. 「config 검증과 같게」를 같은 함수·같은 오류 칸으로 지켰다 |
| 다시 연결 | 이미 있는 ID 면 `base_url`·`token` 칸만 바꾼다 | 통째로 쓰면 사람이 둔 `timeout_ms`·`opus_kbps` 가 지워진다. 새 ID 는 통째로 쓴다(토큰 칸 없이 주소만 쓰면 그 사이 설정이 읽히지 않는다) |
| 설정 쓰기가 실패하면 | 새 릴레이였을 때만 넣은 토큰을 지운다 | 다시 연결이면 이미 새 토큰으로 덮였고, 지우면 남은 설정이 토큰 없는 릴레이가 된다 |
| 연결 끊기 | ffi 에 둔다(`disconnect_relay`). 쓰이던 릴레이면 `pipeline.mode` → `steps`, `pipeline.relay` 지움, 릴레이 지움, 토큰 지움 | D-74 7 데스크톱 「연결 끊기(토큰 지움, `pipeline.mode` 를 `steps` 로)」와 D-75 「릴레이 토큰 해제 안내」의 Android 몫이다. 쓰기마다 검증을 지나는 순서다(방식 `integrated` 인데 `relay` 가 없으면 오류) |
| 연결 확인 오류의 갈래 | `unknown_relay` 는 `Config`, 토큰 없음은 `Auth { keychain:relay-<id> }`, 그 밖은 `Network { kind }` | ffi.md 가 `Network` 를 「연결 확인이 쓴다」고 남겨 두었다. 코드는 host `RelayCheckFailure::code` 그대로다 |
| 연결 확인의 스레드 | `spawn_blocking` 안에서 `Handle::block_on(host relay::check)` | host 의 `check` 는 보안 저장소 읽기(Kotlin 콜백, Keystore 복호화)와 HTTP 를 한 함수에서 한다. ffi.md 「스레드와 비동기」의 「블로킹인 일은 `spawn_blocking`」을 지키려고 블로킹 스레드에서 돌렸다 |
| 전송 표시에 연결 확인 결과를 넘기는 길 | `pipeline_disclosure(profileId, check: RelayCheckView?)` — Kotlin 이 받은 레코드를 그대로 돌려준다 | host 는 `RelayInfo` 를 받는다. 코어가 마지막 확인 결과를 숨은 상태로 들고 있지 않게 했다. 레코드 → `RelayInfo` 는 값만 옮긴다 |
| 통합 처리에서 막지 않는 것 | 통합 처리면 `no_stt`·`no_local_stt` 를 모두 막지 않는다. 폴백 체인은 원격 STT, 없으면 빈 체인(`fallback_no_provider`) | relay-d 「`no_stt` 판단을 뒤집을지」의 권고 그대로다. `local` 방식 프로필이 통합 처리를 고르는 일은 드물지만, 그때도 릴레이가 처리하고 폴백만 없다 |
| 릴레이 클라이언트를 만들지 못하면 | `warn` 한 줄을 남기고 단계별로 시작한다(그때 원격 STT 가 없으면 `no_stt`) | `RelayError::Build`(주소를 URL 로 읽지 못함 등)는 검증을 지난 설정에서는 거의 나지 않는다. 녹음을 막기보다 D-74 의 「닿지 않으면 단계별」과 같은 쪽으로 둔다 |
| 기기 준비 운전 | 통합 처리면 기기는 `warm_llm` 을 부르지 않는다 | D-74 표: 준비 운전은 릴레이가 세션을 열 때 한다. 폴백한 발화는 준비 운전 없이 기기 체인으로 정리한다 |
| `onChunkTranscribed` | 조각 답의 `transcribed` 가 늘 때와 `finish` 결과의 조각 수로 알린다(`NotifyingPipeline`) | 릴레이 조각 답은 전사를 기다리지 않아 조각 하나짜리 발화는 답에서 수가 늘지 않는다(첫 시험이 이것으로 실패했다). 폴백하면 단계별 체인의 `Notifying` 이 1부터 다시 센다 |
| `WARMING` | `RecordingSession::warming()` 을 따라 켜지면 `WARMING`, 꺼지면 그때의 `LISTENING`·`TRANSCRIBING` 으로 되돌린다. 결과를 낸 뒤에는 알리지 않는다 | 녹음 화면은 상태 하나를 보인다. 되돌릴 상태를 알아야 해 세션에 단계(`Phase`)를 둔다. 결과 뒤 늦게 온 「꺼짐」이 화면을 되돌리지 않게 했다 |
| 기록의 프롬프트 | 프로필이 없으면 `profile_defaults()` 로 `prompt_source` 를 고른다 | 단계별 정리(`clean`)와 같은 출처 규칙이다 |
| 실패 알림의 까닭 | `DictationOutcome.relayOutcome`(`ok`·`fallback_<분류>`·`cancelled`, 단계별은 없음)을 더했다. Kotlin `DictationResult.relayOutcome` 은 기본 `null` | relay-d 「대가」: 릴레이만 있는 기기에서 닿지 않으면 녹음을 받은 뒤 실패하므로 「릴레이에 닿지 않는다」를 보여야 한다. 기록의 `stt_params_json.pipeline.outcome` 과 같은 값이다 |
| 가짜 파사드의 연결 확인 | 네트워크가 없어 `relayCheck` 대본을 돌려준다(없으면 `Network(connect)`). 계약 표에는 네트워크를 쓰지 않는 갈래(`unknown_relay`·`Auth`)만 넣었다 | `RealFfiTest` 는 「네트워크를 쓰지 않는다」. 실제 릴레이와의 확인은 Rust 시험이 본다 |

## 루프백 끝단 시험

`session_tests.rs` 의 `an_integrated_dictation_runs_end_to_end_through_a_loopback_relay`: wiremock 업스트림(STT·LLM·`/models`, 준비 운전은 800 ms 늦게 답함) 뒤에 실제 `talkloft-relay` 를 `127.0.0.1:0` 에 띄우고(토큰 SQLite 는 임시 폴더), ffi 코어에서 `connect_relay(토큰 URI)` → `set_setting(pipeline.mode, integrated)` → `start_dictation` → `feed`(Earshot, 합성 톤) → `finish`. 결과가 릴레이 정리본이고 `relayOutcome: ok`, 기록의 `llm_provider` 가 릴레이 업스트림(`gpu-llm`), `stt_params_json.pipeline` 이 `{ relay: home, outcome: ok, prompt_version_id }`, 기록의 `prompt_version_id` 열이 그 릴레이 판과 같고, `WARMING` 이 켜졌다 꺼지며 `CLEANING` 이 없는지, 결과 `Debug` 에 카나리아가 없는지 본다. 기기 설정에는 STT·LLM 제공자가 없다(Android 처음 값 위). 실행 약 0.85초, 다섯 번 돌려 다섯 번 통과했다.

## 검증

- `cargo fmt --all --check`: 통과.
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 없음.
- `cargo test --workspace --no-fail-fast`: 시험 묶음 102개, 통과 2356·실패 0·무시 59. ffi 는 통과 55·무시 1(새 시험 8: relay 6, 세션 2 + 뒤집은 1).
- `cargo test -p talkloft-config --test doc_examples`: 통과 10(문서에 YAML 블록을 더하지 않았다).
- `scripts/check-ffi-sensitive.sh`: 통과. 새 레코드의 `String` 칸 이름(`relay`·`relayHost`·`relayVersion`·`baseUrl`·`host`·`id`·`mode`·`vendor`·`relayOutcome`)은 목록 낱말과 겹치지 않는다. `selectedText` 는 `Boolean` 이라 보지 않는다.
- `scripts/check-forbidden-deps.sh`: 통과(`talkloft-relay` 는 dev 의존이다).
- 바인딩 재생성: `scripts/gen-ffi-bindings.sh` 뒤 diff 를 커밋했다(`talkloft_ffi.kt` +860·−17).
- `apps/android` 에서 `ANDROID_HOME=~/Library/Android/sdk ./gradlew testDebugUnitTest lintDebug --rerun-tasks -Ptalkloft.hostFfiDir=target/debug`: 성공. `:core-bridge` 36개(실패 0, 건너뜀 1 — `RealFfiTest` 12개는 모두 돎), `:app` 51개(실패 0). 끝난 뒤 `./gradlew --stop`.

### 구분력

코드를 커밋한 뒤 프로덕션 코드를 하나씩 되돌려 `cargo test -p talkloft-ffi --no-fail-fast` 로 돌리고 `git checkout HEAD -- <파일>` 로 복구했다(매번 `git status` 깨끗).

| 되돌린 것 | 실패한 새 시험 |
| --- | --- |
| M1 `set_integrated_prompt` 를 부르지 않음 | 끝단 시험(`prompt_version_id`) |
| M2 통합 처리여도 원격 STT 가 없으면 `no_stt` | 끝단 시험, 릴레이만 있는 기기 시험 |
| M3 통합 처리로 시작하지 않음 | 끝단, 릴레이만, 단계별 폴백 시험 |
| M4 주소 사전 검사를 끔 | 거절 시험(보안 저장소 `set` 기록) — 첫 판에서는 잡히지 않았다(아래 진단) |
| M5 `pipeline.relay` 를 쓰지 않음 | 연결·끊기·전송 표시 시험과 세션 시험 셋 |
| M6 끊기가 `pipeline.mode` 를 `steps` 로 되돌리지 않음 | 끊기 시험 |
| M7 `finish` 결과의 조각 수를 알리지 않음 | 끝단 시험 |
| M8 `WARMING` 옮기기를 띄우지 않음 | 끝단 시험 |
| M9 릴레이가 처리한 발화도 기기에서 정리 단계로 감 | 끝단 시험(`CLEANING`) |
| M10 `relay_outcome` 을 비움 | 세션 시험 셋 |
| Kotlin: `FakeTalkloft` 가 통합 처리 릴레이를 보지 않고 `no_stt` | `FakeContractTest.fakeMatchesEveryScenario`(「startDictation with only an integrated relay」) |
| Rust M2 를 넣은 호스트 라이브러리로 Gradle | `RealFfiTest.realMatchesEveryScenario`(같은 시나리오) |

진단(M4): 첫 판의 거절 시험은 「끝난 뒤 보안 저장소가 비었는가」만 보았다. 사전 검사를 끄면 토큰이 `relay-home` 에 들어간 뒤 쓰기 경로의 전체 검증이 같은 칸(`pipeline.relays.home.base_url`)·같은 코드(`invalid`)로 거절하고, 실패 처리가 새 릴레이의 토큰을 지워 끝 상태가 같았다. 가짜 `SecretStore` 에 `set` 호출 기록을 두고 「거절한 연결은 `set` 을 한 번도 부르지 않는다」를 단언하자 M4 가 실패한다(커밋 `f34c964`).

설정 쓰기가 실패했을 때의 되돌리기는 첫 판에 「저장소 오류를 넣을 자리가 없다」고 보고 시험하지 않았다 — 틀린 판단이었다. 설정 DB(`settings.db`)의 `settings_document` 에 `BEFORE INSERT/UPDATE` 트리거로 `RAISE(ABORT)` 를 넣으면 쓰기 경로가 그 트랜잭션을 버리고 `Storage { settings_db }` 를 낸다(아래 「리뷰 반영」).

## 사람이 확인할 것

- 실제 기기에서 QR 로 읽은 URI 로 연결 → 「통합 처리로 받아쓰기」 → 받아쓰기, 집 밖 망에서 릴레이에 닿지 않을 때 단계별 폴백(android.md 「릴리스 확인」의 기존 줄, D-75 작업 F). 화면은 D-75 몫이라 지금은 ffi 겉면만 있다.
- 실제 Keystore 에 `relay-<id>` 가 남고 `pipeline.relays` 에 참조만 남는지(시험은 가짜 `SecretStore` 다).

## 남은 것

- **D-75(화면):** 릴레이 화면(QR 연결, 같은 화면의 「통합 처리로 받아쓰기」 확인 → `setSetting("pipeline.mode", "integrated")`, 연결 확인·전송 표시, 연결 끊기), 녹음 화면의 `WARMING`, `relayOutcome` 이 `fallback_*` 인 `FAILED` 의 「릴레이에 닿지 않았다」 문구, 프로필의 「이 기기에 릴레이가 없어 단계별로 처리한다」.
- **작업 E(데스크톱):** 같은 연결 규칙(ID 꼴, 주소 사전 검사, 다시 연결의 칸 보존, 끊기 순서)을 쓰게 되면 ffi `relay.rs` 의 연결·끊기를 host 로 옮겨 둘이 같이 쓴다. 지금은 ffi 에만 있다(브리프의 「host 는 최소」).
- Android 기본 설정 파일(`config.android.yaml`)에 `pipeline.mode: steps` 를 적는 것은 ffi.md 「플랫폼과 Android 기본 설정」이 남긴 그대로다(기본값이 이미 `steps` 라 동작은 같다).
- D-76 B 와 맞물림(relay-d 「남은 것」)은 그대로다: 묶음의 언어 층은 이미 `ConfigSet::resolve_language` 를 쓰므로 ffi 쪽 할 일은 없다.

띄운 것: 시험 안의 루프백 릴레이·wiremock, Gradle 데몬 / 끈 것: 릴레이·wiremock(시험이 끝날 때), Gradle 데몬(`./gradlew --stop`).

## 리뷰 반영 (2026-11-28, 리뷰 판정 「고친 뒤 병합」)

main `b32d699` 위로 옮긴 뒤 다섯 가지를 넣었다(충돌 없음).

| 지적 | 반영 |
| --- | --- |
| 1. 두 번째 쓰기(`pipeline.relay`) 실패 때 `pipeline.relays.<id>` 가 남아 토큰 없는 릴레이가 뜬다 | 새 릴레이였으면 실패 갈래에서 먼저 쓴 칸을 `RemoveKey` 로 걷고 토큰을 지운다. 시험 `a_failed_connect_leaves_neither_a_token_nor_a_relay_entry` 가 설정 DB 의 `settings_document` 에 `BEFORE INSERT/UPDATE` 트리거(`RAISE(ABORT)`)를 넣어 첫 쓰기(`"relays"` 가 든 본문)와 두 번째 쓰기(`"relay":` 가 든 본문)를 각각 실패시키고, 둘 다 `Storage { settings_db }`·토큰 없음·`pipeline` 이 처음 그대로인지 본다. 위 「구분력」의 「시험할 수 없다」 문장을 고쳤다 |
| 2. 실패 길의 로그에 토큰이 없는지 | `connect_and_check_failures_keep_the_token_out_of_the_log`: tracing 구독자에 `Captured` 로그 출구를 걸고(이 스레드에서 `relay::connect`·`relay::check` 를 직접 부름) URI 꼴 넷·ID 꼴·연결 뒤 확인 실패(`connect`)·설정 쓰기 실패를 지나 카나리아 토큰이 어느 줄에도 없는지 본다. `warming_is_forwarded_and_stops_after_the_result`: `forward_warming` 에 watch 를 직접 물려 켜짐·꺼짐이 `LISTENING`·`TRANSCRIBING` 으로 돌아가고 `Done` 뒤의 꺼짐은 알리지 않는지 본다 |
| 3. 비밀 낱말 | `check-ffi-sensitive.sh` 의 `WORDS` 에 `token`·`secret`·`uri`·`password`·`credential` 을 더하고 ffi.md 「검사」를 고쳤다. 지금 바인딩은 오탐 없이 통과한다. `key` 는 넣지 않았다 — `keyPath`·`keyProblemProviders`(내용이 아닌 `String`)가 늘 걸린다. 생성물 사본에 `relayToken: String?`·`connectUri: String`·`secretValue: List<String>` 을 넣어 셋 모두 걸리는 것을 보았다 |
| 4. 릴레이 ID 꼴을 config 로 | config `pipeline::relay_id_problem`(영문 소문자·숫자·`-`·`_`, 1~32자)을 두고 검증이 `pipeline.relays.<id>` 키에 **경고**로 낸다. ffi 연결이 같은 함수로 새 ID 를 거절한다. 끊기는 설정에 있는 릴레이면 꼴을 보지 않고, 키 경로를 점 경로로 다시 읽지 않고 칸으로 만들어(`KeyPath::root().key(..)`) 점·대문자 ID 도 지운다. 시험: config `a_relay_id_outside_the_shape_is_a_warning_and_still_loads`, ffi `an_imported_relay_id_outside_the_shape_can_still_be_disconnected` |
| 5. 부작용 둘 | ffi.md 「릴레이」에 「부작용 두 가지(D-75 화면이 알려야 한다)」와 「다음 작업」의 D-75 줄에 적었다 |

판단(4, 오류가 아니라 경고로 둔 까닭): 검증 오류로 두면 이 규칙 전에 YAML 가져오기로 `Home`·`my.relay` 같은 ID 를 저장한 설정 DB 는 시작할 때 `settings_invalid` 로 열리지 않는다 — 「기존 값을 읽지 못하게 만들지 않는다」와 맞지 않는다. 쓰기 경로에는 「새로 들어온 오류만 거절」하는 장치가 없고(쓰기마다 전체를 검증한다), 그것을 더하면 host 쓰기 경로를 고쳐야 한다. 그래서 (a) 검증은 경고로 가져오기·화면에 알리고, (b) 새 ID 를 만드는 연결은 같은 함수로 거절하고, (c) 「Android 에서 지울 수 없게 되는 길」은 끊기가 어떤 ID 든 지우게 해서 막았다. 가져오기로 새 꼴 밖 ID 가 들어오는 것 자체는 경고만 나고 막히지 않는다 — 막으려면 쓰기 경로의 변경 비교가 필요하다(남은 것).

구분력(수정을 커밋 `38544ca` 한 뒤 되돌리고 `git checkout HEAD --` 로 복구, 매번 `git status` 깨끗):

| 되돌림 | 실패한 시험 |
| --- | --- |
| 실패 갈래에서 릴레이 칸을 걷지 않음 | `a_failed_connect_leaves_neither_a_token_nor_a_relay_entry` |
| 실패 갈래에서 토큰을 지우지 않음 | 같은 시험 |
| `connect` 첫머리에 `tracing::info!(uri = ..)` | `connect_and_check_failures_keep_the_token_out_of_the_log` |
| `forward_warming` 의 `Done` 가드를 끔 | `warming_is_forwarded_and_stops_after_the_result` |
| 끊기가 설정에 있는 ID 도 꼴을 봄 | `an_imported_relay_id_outside_the_shape_can_still_be_disconnected` |
| 검증의 ID 꼴 경고를 끔 | `a_relay_id_outside_the_shape_is_a_warning_and_still_loads` |

검증(합친 트리): `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 없음, `cargo test --workspace --no-fail-fast` 시험 묶음 104개 통과 2394·실패 0·무시 60(ffi 통과 59·무시 1), `doc_examples` 10, `check-ffi-sensitive`·`check-forbidden-deps` 통과, 바인딩 재생성 diff 없음(내보낸 겉면은 그대로), `ANDROID_HOME=~/Library/Android/sdk ./gradlew testDebugUnitTest lintDebug --rerun-tasks -Ptalkloft.hostFfiDir=target/debug` 성공(`:core-bridge` 36·건너뜀 1·`RealFfiTest` 12 실행, `:app` 51, 실패 0), 끝에 `./gradlew --stop`. 띄운 것: 시험 안 릴레이·wiremock, Gradle 데몬 / 끈 것: 모두.

남은 것(더함): 가져오기·동기화로 꼴 밖 릴레이 ID 가 새로 들어오는 것을 막으려면 host 쓰기 경로에 「이전에 없던 오류만 거절」이 필요하다. D-75 화면은 위 부작용 둘을 연결 화면에서 알린다.
