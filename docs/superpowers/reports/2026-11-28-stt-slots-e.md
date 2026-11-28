# D-73 작업 E 판단 기록 — STT 칸 정리를 host 로

- 날짜: 2026-11-28
- 원본: [D-73](../../adr/d-73-cloud-stt-and-shared-routing.md) 「STT 라우팅·폴백을 공통 코어(`talkloft-host`)로」·「설정 화면과 「데이터가 기기를 떠난다」 표시」·「구현 나누기」 E 줄
- 앞 작업이 넘긴 것: [D-73 A·B·C 판단 기록](2026-11-26-cloud-stt-abc.md) 「남은 것」(연결 확인이 기기 `stt.remote` 만 봄), [D-72 C](2026-11-26-ffi-c.md)(`remote_stt_chain` 을 `RemoteSttSource` 로), [D-72 B](2026-11-26-ffi-b.md)·[B2](2026-11-26-ffi-b2.md)(API 키 상태 규칙이 두 곳), D-74 `PipelineDisclosure`
- 설계 문서: [providers.md](../../guides/design/providers.md) 「STT 방식과 체인」, [config.md](../../guides/design/config.md) 「설정 화면: 음성 인식(STT) 방식」, [ffi.md](../../guides/design/ffi.md) 「설정 읽기」·「받아쓰기 세션」, [workspace.md](../../guides/design/workspace.md) 「host 에 들어올 것」

## 한 것

```mermaid
flowchart LR
    subgraph host["talkloft-host"]
        slots["stt_slots.rs<br/>SttSlots · Assembly::stt_slots · stt_mode · stt_remote_id"]
        rsrc["remote_stt.rs<br/>RemoteSttSource(remote_stt_chain 은 이것을 부름)"]
        check["stt_check.rs<br/>SttCheckRequest · stt_check_target · stt_check_code"]
        disc["stt_disclosure.rs<br/>SttDisclosure · SttDestination · stt_disclosure"]
        keys["secrets.rs<br/>api_key_status · ApiKeyStatus · SecretError::is_missing"]
    end
    engine["데스크톱 EngineStt::chain"] --> slots
    screen["데스크톱 설정 화면<br/>check_remote · api_key_status"] --> check
    screen --> keys
    session["ffi DictationSession"] --> rsrc
    views["ffi 설정 읽기<br/>sttDisclosure(profileId) · apiKeys"] --> disc
    views --> keys
```

- **`SttSlots`:** `Assembly::stt_slots(경로 이름) → SttSlots { mode, remote: Option<Arc<dyn SttProvider>>, local: Option<String> }`. 경로 해석(`stt_route`)과 원격 제공자 만들기(`remote_stt`)를 한 번에 한다. 풀리지 않는 이름은 `SttSlotsError::UnknownRoute` 이고 문구는 셸의 예전 문구(「`stt.providers` 에 `x` 가 없다」) 그대로다.
- **데스크톱 `EngineStt::chain`(`shell/ports.rs`, `dictation/` 밖):** `stt_route` + `remote_stt` 를 `stt_slots` 한 번으로 바꿨다. 이 기기 칸 채우기, 「원격 먼저인데 이 기기 모델을 쓸 수 없으면 원격만」 판정, 플레이그라운드 보유, 시간 제한을 두지 않는 것은 그대로다. `dictation/` 는 고치지 않았다.
- **`RemoteSttSource`:** `remote_stt_chain` 의 몸을 옮겼다. `Assembly::remote_stt_chain(profile)` 은 `RemoteSttSource::new(self).chain(profile)` 한 줄로 남겼다(아래 판단 1).
- **연결 확인:** `SttCheckRequest::new(set, remote, key)`·`resolving(set, secrets, remote)`·`send()`. `remote` 로 프로필만 가리키는 원격도 확인할 수 있다(A·B·C 「남은 것」). 데스크톱 명령 `check_remote_stt` 는 `remote = None`(기기 `stt.remote`)으로 부르고, 키 읽기는 지금처럼 블로킹 스레드에서 한다. 로그(분류·상태 코드)는 host 가 남긴다. 데스크톱 `RemoteCheck::kind`·`status` 는 쓰는 곳이 없어져 지웠다(`stt_check_code`·`stt_check_status` 가 같은 값).
- **`SttDisclosure`:** D-73 표의 일곱 칸(`destination`·`host`·`audio`·`vocabulary`·`selection_terms`·`context`·`retention`)에 원격 제공자 ID `provider` 를 더했다. `retention` 은 relay-proto 의 `Retention` 을 그대로 쓰고(D-74 `PipelineDisclosure` 와 같은 값), `destination` 은 `this_device` 가 있어 relay-proto `Destination` 과 따로 `SttDestination` 을 두었다(serde 꼴은 같다: `kind` 태그, snake_case). 데스크톱 화면은 아직 이것을 쓰지 않는다 — 작업 F 몫이다.
- **API 키 상태:** host `api_key_status(&ConfigSet, &Secrets) → Vec<ApiKeyStatus { reference, providers, state: Result<(), SecretError> }>` 로 모았다(D-72 B 리뷰어가 제안한 꼴). 데스크톱은 `SecretError` 를 사유 문장으로, ffi 는 사유 없이 `Unreadable` 로 옮기기만 한다.
- **ffi:** `TalkloftCore::stt_disclosure(profileId?) → SttDisclosureView?`, 레코드 `SttDisclosureView`·`SttDestinationView`·`RetentionView`. 생성 Kotlin 다시 만듦, `check-ffi-sensitive.sh` 통과. `DeviceSettingsView` 에 칸을 더하지 않고 메서드를 따로 둔 까닭은 판단 2.
- runtime 은 새 타입을 다시 내보내기만 한다. `bindings.ts` 는 명령 주석 한 줄이 바뀌어 다시 만들었다.
- 설계 문서: ffi.md(세션의 원격 체인, 읽기 표의 `SttDisclosureView`, 키 상태·연결 확인 문장, 「다음 작업이 더할 자리」의 D-73 E 줄 지움), workspace.md(「host 에 들어올 것」 D-73 줄을 「들어왔다」로).

## 브리프에 없던 판단

1. **`RemoteSttSource` 는 경로 이름이 아니라 방식과 원격 ID 로 고른다.** 경로 이름으로 풀면 Android 에서 `remote_first` 가 풀리지 않는다 — Android 설정에는 `stt.default` 가 가리키는 이 기기 제공자가 없어 `remote>local` 이 `stt_route` 에서 `None` 이다. 그래서 `SttSlots` 를 거치지 않고 원격 칸 만들기(`remote_stt`)만 같이 쓴다. ADR 그림의 `slots --> rsrc` 간선은 「원격 제공자 만들기·키·시간 제한을 같이 쓴다」로 읽었다.
2. **`Assembly::remote_stt_chain` 이름을 남겼다.** ffi 세션(`session.rs`)은 이번 묶음에서 D-75 B 의 자리라, 그 파일을 고치지 않으려고 한 줄 위임으로 남겼다. 세션이 `RemoteSttSource` 를 직접 쓰게 바꾸는 것은 D-75 B 가 병합된 뒤 아무 작업이 해도 된다.
3. **ffi 전송 표시는 `DeviceSettingsView` 칸이 아니라 따로 메서드다.** 프로필 편집 화면도 그 프로필의 원격으로 보여야 해서(config.md 「프로필 편집」) 프로필 ID 를 받아야 하고, `DeviceSettingsView` 에 칸을 더하면 `apps/android` 의 `FakeTalkloft` 생성자가 깨진다(D-75 B 의 자리). 메서드는 Kotlin 의 손으로 쓴 `Talkloft` 인터페이스에 아직 없어 Android 코드를 건드리지 않는다 — 잇는 것은 D-75 작업 D.
4. **`audio` 만 `this_device` 에서 거짓이다.** D-73 표대로 했다. `vocabulary`·`context` 는 루프백이어도 제공자 설정대로 참일 수 있다(기기를 떠나지는 않는다). 화면은 `this_device` 면 「이 기기의 서버로 보낸다」만 보이므로(config.md) 문제가 없지만, Android 가 이 칸들을 「나간다」로 읽지 않게 D-75 D 가 `destination` 을 먼저 본다.
5. **`openai_compatible` 의 클라우드 호스트는 `api.openai.com`·`api.groq.com` 정확히 같을 때만이다.** 회사 이름(`vendor`)은 `openai`·`groq`, 보존은 `vendor_policy` 로 두었다(D-73 표에 그 줄의 보존이 없다 — 회사 서버라 「모름」보다 「정책대로」가 맞다고 봤다). 클라우드 둘의 `vendor` 는 종류 이름(`deepgram`·`elevenlabs`)이다.
6. **연결 확인의 언어는 기기 `stt.language` 다.** 프로필 원격을 확인할 때도 그렇다(지금 데스크톱과 같다). 프로필 언어로 확인할지는 F 가 프로필 화면에 단추를 둘 때 정한다.
7. **ffi 에 연결 확인을 내지 않았다.** 브리프의 ffi 몫은 `SttDisclosure` 레코드뿐이다. 요청은 host 에 있으니 D-75 D 가 겉면만 더하면 된다.

## 검증

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: 통과.
- `scripts/check-ffi-sensitive.sh`, `scripts/check-forbidden-deps.sh`: 통과. `scripts/gen-ffi-bindings.sh`·`cargo run -p talkloft-app --example export_bindings` 로 생성물을 다시 만들어 커밋했다.
- `cargo test --workspace --no-fail-fast`: 101 묶음, **통과 2282 · 실패 0 · 무시 58**(`test result` 줄 합). `... ok` 줄로 다시 세면 2281 — 출력이 섞인 줄 하나가 빠진 것으로 보인다. 셸 시험(`shell::ports` 의 `stt_route`, `settings_screen::stt` 의 `check_remote`)은 고치지 않은 채 통과했다.
- 새 시험 15개: host `stt_slots` 3·`stt_check` 3·`stt_disclosure` 4, ffi `stt_disclosure_follows_the_profile_remote` 1(나머지는 기존 `remote_stt` 4개가 옮긴 몸을 그대로 지킨다).
- 구분력(커밋 뒤 프로덕션 코드를 하나씩 되돌리고 `cargo test -p talkloft-host -p talkloft-ffi --lib --no-fail-fast`, 복구는 `git checkout HEAD --`, 끝에 `git status` 깨끗):

    | 되돌린 것 | 실패한 시험 |
    | --- | --- |
    | `openai_compatible` 의 클라우드 호스트 판정 없앰 | `destination_host_and_retention_follow_the_provider` |
    | `selection_terms` 가 프로필의 선택 텍스트 맥락을 안 봄 | `what_is_sent_…`·`the_disclosure_follows_…`·`it_serializes_…` |
    | 연결 확인 대상이 넘긴 원격보다 기기 원격 먼저 | `the_target_is_…`·`the_request_reads_only_the_target_key_…` |
    | `stt_slots` 가 원격 칸을 버림 | `route_names_resolve_…`·`mode_and_remote_follow_…` |
    | 전송 표시가 프로필 `stt.remote` 를 안 봄 | host `the_disclosure_follows_…`, ffi `stt_disclosure_follows_the_profile_remote` |
    | 키 상태가 프로필 원격을 뺌 | ffi `api_keys_include_remotes_routed_by_a_profile` |

## 사람이 확인할 것

- 없음(동작을 바꾸지 않는 이동이다). 데스크톱 연결 확인 단추의 결과 문구는 셸 시험(`settings_screen::stt::tests`)이 그대로 지킨다. 실제 앱에서 한 번 눌러 보는 것은 작업 F 의 화면 확인과 함께 한다.

## 남은 것

- 작업 F: 데스크톱 「음성 인식」 탭·프로필 편집의 전송 표시를 `SttDisclosure` 로(지금 화면은 `RemoteSttView` 의 `host`·`loopback`·`vocabulary` 로 고른다), 프로필 원격의 연결 확인 단추(`SttCheckRequest` 의 `remote`).
- D-75 D: Kotlin `Talkloft` 에 `sttDisclosure` 잇기, 연결 확인 ffi 겉면.
- ffi 세션이 `RemoteSttSource` 를 직접 쓰게 하기(판단 2).
