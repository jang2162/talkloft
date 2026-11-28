# D-73 작업 F 판단 기록: 데스크톱 음성 인식 화면(클라우드 STT)

- 원본: [D-73](../../adr/d-73-cloud-stt-and-shared-routing.md) 「설정 화면과 「데이터가 기기를 떠난다」 표시」·「구현 나누기」 F, [설정](../../guides/design/config.md) 「설정 화면: 음성 인식(STT) 방식」·「설정 화면: 프로필」, [제공자 인터페이스](../../guides/design/providers.md) 「클라우드 STT 제공자」, D-68(구현 용어는 「자세히」), D-70(한·영 사전, 칸 거절은 `FieldError.code`).
- 앞 작업이 넘긴 것: [A·B·C 판단 기록](2026-11-26-cloud-stt-abc.md) 「config.md 예시의 주석은 풀지 않았다」, [E 판단 기록](2026-11-28-stt-slots-e.md) 「남은 것」과 판단 6(연결 확인의 언어), E 리뷰 이월 셋.
- 무음 트랙이다. 실제 앱을 띄우지 않았고 실제 API 를 부르지 않았다(가짜 HTTP 서버만). `dictation/` 은 고치지 않았다.

## 한 것

```mermaid
flowchart LR
    subgraph host["talkloft-host"]
        disc["stt_disclosure<br/>vocabulary 에 기기 stt.use_vocabulary"]
        check["SttCheckRequest<br/>(그대로, 언어 시험 더함)"]
    end
    subgraph shell["데스크톱 셸 settings_screen"]
        view["SpeechView<br/>remote_kind · cloud · remotes · disclosure"]
        pview["ProfileSttView<br/>remote · disclosure"]
        edits["SpeechEdit<br/>set_remote_kind · set_cloud_model · set_zero_retention<br/>ProfileEdit::set_stt_remote"]
        cmd["check_remote_stt(remote)<br/>check_request → send_check"]
    end
    subgraph ui["설정 창"]
        tab["「음성 인식」 탭<br/>종류 칸 · 클라우드 칸 · 전송 표시"]
        prof["프로필 「받아쓰기」 탭<br/>원격 서버 칸 · 연결 확인 · 전송 표시"]
    end
    disc --> view
    disc --> pview
    check --> cmd
    view --> tab
    pview --> prof
    cmd --> tab
    cmd --> prof
```

- **종류 칸:** 「원격 음성 인식」 묶음 맨 위에 「내 서버」·「Deepgram」·「ElevenLabs」. 고르면 `set_remote_kind` 가 지금 원격이 그 종류면 그대로, 아니면 그 종류의 제공자(ID 순 첫 것)를 가리키고, 없으면 클라우드는 한 쓰기에서 `stt.providers.<deepgram|elevenlabs>`(`type`, `api_key: keychain:<회사>`)를 만들어 가리킨다(그 ID 가 다른 종류로 있으면 `-2` 부터). 앞의 제공자는 지우지 않는다.
- **클라우드 칸:** 모델(비우면 키를 지워 기본 모델), API 키 줄(키 화면과 같은 `KeyRow`, 참조는 「자세히」 안), ElevenLabs 무보존 모드(끄면 키를 지움, 꺼져 있으면 「ElevenLabs 정책대로 기록이 남아요」), 연결 확인. 종류 칸 아래에 「요금은 <회사> 계정에 청구돼요」.
- **전송 표시:** 탭과 프로필 화면 모두 host `SttDisclosure`(셸의 `SttDisclosureView`)로 고른다(`sttDisclosureText`). 클라우드면 「…이 Deepgram(api.deepgram.com, 클라우드)로 전송돼요. 학습에 쓰지 않도록 요청해요.」처럼 회사·호스트·보존을 보인다. 선택 텍스트 용어가 나가면 「선택한 글의 용어」를 더한다.
- **프로필 원격 서버 칸:** 「기본 따름」(프로필 `stt.remote` 지움) 또는 원격 종류 제공자 목록(「home (내 서버)」). 원격 종류가 아닌 ID 는 `FieldErrorCode::NotRemoteProvider`. 방식이 원격을 쓰지 않으면 흐림. 아래에 그 프로필 원격의 연결 확인 단추(`checkRemoteStt(profile.stt.remote)`, `null` 이면 기기 원격).
- **연결 확인 명령:** `check_remote_stt(remote: Option<String>)`. 몸을 `stt::check_request`(블로킹 키 읽기, `SttCheckRequest::resolving`)와 `stt::send_check`(없으면 `NotConfigured`)로 나눠 명령과 셸 시험이 같은 함수를 부른다.
- **E 리뷰 이월 셋:**
    - (a) host `the_request_carries_the_saved_language`: Deepgram 가짜 서버가 `language=ko` 쿼리만 받는다. 언어를 `None` 으로 바꾸면 `detect_language=true` 로 가 실패한다.
    - (b) 셸 `a_profile_remote_is_picked_from_remote_providers_and_checked`·`the_connection_check_uses_the_saved_settings_and_classifies_the_result`: 명령과 같은 `check_request`→`send_check` 길로 기기 원격·프로필 원격·원격 아닌 ID(`NotConfigured`)·키 없음(`MissingKey`)을 본다.
    - (c) host `stt_disclosure` 가 `vocabulary &= stt.use_vocabulary` 를 한다(판단 1). host 시험 `the_device_vocabulary_switch_turns_off_dictionary_terms_only`, 셸 시험 `the_disclosure_shows_where_audio_goes_and_follows_the_vocabulary_switch`, UI 시험(선택 용어만 나가는 문구).
- 바인딩(`ui/src/bindings.ts`) 다시 만듦. 칸 거절 셸 문장 목록(`fieldErrors.shell.json`)을 `TALKLOFT_WRITE_FIELD_ERRORS=1` 로 다시 씀. ko/en 사전에 같은 키를 더함(영어 키는 `tsc` 가 강제).
- config.md: 전송 표시 문장(`use_vocabulary`·선택한 글의 용어), 종류 칸의 「내 서버」 없을 때·청구 안내·무보존 안내 자리·키 이름, 프로필 원격 서버의 거절·연결 확인·언어.

## 브리프에 없던 판단

1. **`use_vocabulary` 는 화면이 아니라 host 에서 반영했다.** 브리프는 「화면에서 기기 설정까지 반영해 맞게 보이도록」이었다. 화면에서만 고치면 Android(ffi `sttDisclosure`)가 같은 과대 표시를 하므로, 판정을 한 곳에 두는 D-73 의 뜻대로 host `stt_disclosure` 에서 고쳤다(`crates/host` 의 stt_* 최소 범위 안, 한 줄). `SttDisclosure::of` 는 제공자 하나의 값이라 그대로 두었다. `selection_terms` 는 제공자 `vocabulary` 와 프로필 맥락만 본다 — `use_vocabulary: false` 여도 선택 텍스트 용어는 실린다(`ContextTerms::ahead_of`, D-65). D-73 표의 `vocabulary` 뜻(「그 제공자의 `vocabulary`」)보다 좁아졌다 — 확정 문서라 고치지 않고 config.md 문장에 적었다.
2. **클라우드 칸에 `language` 를 두지 않았다(브리프와 다름).** 브리프는 「클라우드 칸(키, language, zero_retention)」이었지만 D-73 6 과 config.md 는 클라우드 칸을 모델·API 키·무보존·연결 확인으로 정하고 「`language`·`timeout_ms`·`vocabulary`·`base_url` 은 가져오기로 고친다」고 적었다. 계약대로 문서를 따랐다. 기본값(Deepgram `ko` 냐 `multi` 냐)이 작업 G 평가로 정해지기 전이라 화면 칸을 두지 않는 편이 맞다고도 봤다.
3. **프로필 연결 확인의 언어는 기기 `stt.language` 다**(E 판단 6 이 F 에 넘긴 것). 연결 확인은 주소·키·모델을 보는 것이고 무음 1초라 언어가 결과를 바꾸는 일이 드물다. 프로필 언어로 보내려면 `SttCheckRequest::new` 에 프로필을 더해야 하는데(host·ffi 겉면이 바뀜) 얻는 것이 적다.
4. **「내 서버」를 골랐는데 그 제공자가 없으면 쓰지 않는다.** 백엔드는 `no_remote_server` 로 거절하고, 화면은 그 종류를 이 화면에서만 고른 것으로 두어 주소·모델 칸을 보인다(그 칸의 `set_server` 가 만든다). 비어 있는 `openai_compatible` 을 만들 수 없기 때문이다(주소·모델이 필수).
5. **종류를 다시 고르면 지금 원격이 그 종류일 때 그대로 둔다.** config.md 의 「그 종류의 제공자가 있으면(ID 순 첫 것)」을 글자대로 하면 가져오기로 `dg2` 를 가리키던 사람이 Deepgram 을 다시 누를 때 `dg` 로 바뀐다. 사람이 고르지 않은 변경이라 하지 않았다.
6. **새 칸 거절 코드 `not_remote_provider { id }`.** 화면 목록은 원격 종류만 보이므로 낡은 화면이나 가져온 값에서만 난다. 셸 문장 「원격 STT 제공자가 아니다: <id>」.
7. **`RemoteSttView` 의 `host`·`loopback`·`vocabulary` 는 남겼다.** 화면은 더 쓰지 않지만 셸 시험이 그 값을 지키고 있고, 지우면 시험만 바뀐다. 다음에 그 꼴을 고칠 때 지워도 된다.
8. **연결 확인 결과 문구를 종류에 맞췄다.** 「키가 없음」은 그 제공자의 키 이름(`deepgram` 등, 프로필 칸은 「이 서버의 키」), 「응답 모양이 다름」은 클라우드면 「그 회사의 API 주소인지」로 바꿨다. 「OpenAI 전사 API 형식의 서버인지」는 클라우드에 틀린 안내라서다.

### config.md 클라우드 YAML 예시의 주석은 그대로 둔다 (브리프 5)

A·B·C 판단 기록과 같은 결론이다. config.md 의 `config.yaml` 예시는 기본 설정 파일과 같아야 하고(`default_files_say_the_same_as_config_md`), 주석을 풀면 기본 설정에 Deepgram·ElevenLabs 제공자가 생겨 「기본은 이 기기」(D-73 6 「첫 실행 안내」)를 깬다. 주석 속 예시가 검증을 지나는 것은 `config_md_commented_remote_stt_examples_load_when_uncommented` 가 이미 지킨다. 이번 작업은 YAML 모양을 바꾸지 않았다.

## 검증

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: 통과.
- `cargo test --workspace --no-fail-fast`: 102 묶음, **통과 2346 · 실패 0 · 무시 59**(`test result` 줄 합). E 기록(2282·58)보다 늘어난 것은 이 작업의 새 시험 6개와 그 사이 병합된 다른 작업(D-76 C 등)의 시험이다.
- UI(CI `ui` 잡과 같은 명령): `pnpm --filter talkloft-ui typecheck`·`lint`·`test`(354 통과, 0 실패)·`build` 통과.
- 바인딩: `cargo run -p talkloft-app --example export_bindings` 로 다시 만들어 커밋했다(fmt 뒤 다시 만들어도 diff 없음).
- 새 시험: host 2(`the_request_carries_the_saved_language`, `the_device_vocabulary_switch_turns_off_dictionary_terms_only`), 셸 4(`the_remote_kind_points_at_or_creates_its_provider`, `cloud_fields_write_model_and_zero_retention`, `the_disclosure_shows_where_audio_goes_and_follows_the_vocabulary_switch`, `a_profile_remote_is_picked_from_remote_providers_and_checked`), UI 2(전송 표시, 종류 칸) + 연결 확인 문구 시험에 4줄.
- 구분력(코드 커밋 뒤 하나씩 되돌리고 `--no-fail-fast`, 복구는 `git checkout HEAD --`, 끝에 `git status` 깨끗):

    | 되돌린 것 | 실패한 시험 |
    | --- | --- |
    | host `stt_disclosure` 가 `use_vocabulary` 를 안 봄 | host `the_device_vocabulary_switch_…`, 셸 `the_disclosure_shows_…` |
    | host 연결 확인 언어를 `None` 으로 | host `the_request_carries_the_saved_language` |
    | 셸 `check_request` 가 넘긴 원격 대신 `None` | `a_profile_remote_is_picked_…` |
    | 셸 `send_check` 의 요청 없음을 `ConnectFailed` 로 | `a_profile_remote_is_picked_…`, `the_connection_check_uses_…` |
    | 종류 칸이 있는 제공자를 무시하고 늘 만듦 | `the_remote_kind_points_at_or_creates_its_provider` |
    | 프로필 전송 표시가 프로필 대신 기기로 판정 | `a_profile_remote_is_picked_…` |
    | 프로필 원격 서버 칸이 원격 아닌 ID 도 받음 | `a_profile_remote_is_picked_…`(코드 없는 검증 거절이 됨) |
    | UI 전송 표시가 `vocabulary` 를 안 봄 | UI 「STT 전송 표시는 host SttDisclosure 로 고른다…」 |
    | UI 보존 문구가 회사를 안 가림 | 같은 UI 시험 |

## 사람이 확인할 것

- 실제 앱 「음성 인식」 탭: 종류 칸 셋을 오가며 칸이 바뀌는지, Deepgram·ElevenLabs 를 처음 고를 때 API 키 줄이 「키 없음」으로 나오고 넣으면 「있음」이 되는지, ElevenLabs 무보존 켜기·끄기와 그 아래 안내, 청구 안내, 전송 표시 문구(한·영).
- 실제 키로 연결 확인 한 번(Deepgram·ElevenLabs·내 서버 각각) — 1초에도 요금이 매겨진다. 이것은 작업 G 와 함께 해도 된다.
- 프로필 「받아쓰기」 탭: 원격 서버 칸 목록·흐림, 그 칸 아래 연결 확인이 프로필 원격으로 가는지, 전송 표시가 프로필 원격으로 바뀌는지.
- 원격 방식에서 기기 `stt.use_vocabulary: false` 를 가져온 뒤 전송 표시에서 「사전 용어」가 빠지는지.

## 남은 것

- 작업 G(사람이 키로 평가)가 Deepgram `language`·`vocabulary` 기본값을 정하면 종류 칸이 만드는 제공자에 그 값을 넣을지 본다.
- `RemoteSttView` 의 쓰지 않는 칸 정리(판단 7).
- D-75 D: Android 가 같은 `SttDisclosure`(이번 `use_vocabulary` 반영 포함)를 화면에 잇기.

## 리뷰 후속과 main(7e78002) 위로 옮김

- 리뷰가 찾은 것: 판단 5(지금 `stt.remote` 가 그 종류면 그대로 둠)를 되돌려도 셸 시험 112개가 모두 통과했다. `picking_the_current_kind_again_keeps_the_current_remote_and_its_contents` 를 더했다 — `stt.remote: dg2` 이고 Deepgram 종류가 `dg`·`dg2` 둘일 때 Deepgram 을 다시 눌러도 `dg2` 이고, 「내 서버」로 갔다 오면 ID 순 첫 것(`dg`)이며, 그동안 `remote`·`dg2` 제공자 내용이 그대로인지 직접 단언한다. 판단 5 를 되돌리면 이 시험이 실패한다(커밋 뒤 되돌리고 `git checkout HEAD --` 로 복구, `git status` 깨끗).
- config.md 「설정 화면: 음성 인식(STT) 방식」의 종류 규칙에 「지금 `stt.remote` 가 그 종류면 그대로 둔다」를 더했다(「내 서버」 쪽도 같다).
- 영어 보존 문구를 고쳤다: 「The app asks Deepgram not to use it for model training.」, 「The app asks ElevenLabs not to keep any record (zero retention mode).」, 「Records are kept according to the ElevenLabs data policy.」.
- `main`(7e78002, D-75 C 병합) 위로 rebase 했다. 충돌은 없었다. 합친 트리에서: `cargo fmt --all --check`·`cargo clippy --workspace --all-targets -- -D warnings` 통과, `cargo test --workspace --no-fail-fast` 102 묶음 **통과 2355 · 실패 0 · 무시 59**, UI `typecheck`·`lint`·`test`(354 통과)·`build` 통과, 바인딩 다시 만들어도 diff 없음.
