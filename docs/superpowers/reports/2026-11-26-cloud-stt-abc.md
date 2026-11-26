# D-73 작업 A·B·C: 클라우드 STT 설정과 제공자 (판단 기록)

- 날짜: 2026-11-26. 브랜치 `feat/cloud-stt-abc`(main `a419e7d` 위, D-72 A 병합 뒤로 rebase).
- 원본: [D-73](../../adr/d-73-cloud-stt-and-shared-routing.md) 「구현 나누기」 A·B·C, [제공자 인터페이스](../../guides/design/providers.md) 「클라우드 STT 제공자 (D-73)」, [설정](../../guides/design/config.md) 「config.yaml」.
- 무음 트랙이다. 실제 API 를 부르지 않았고 키를 쓰지 않았다. 시험은 가짜 HTTP 서버(wiremock)로만 했다.

## 한 것

| 작업 | 내용 |
| --- | --- |
| A | `talkloft-config`: `SttProviderType::{Deepgram, Elevenlabs}`, `is_remote()`·`is_cloud()`·`as_str()`·`ALL`. `SttProviderConfig` 에 `language`·`zero_retention`(둘 다 선택, 생략이면 직렬화하지 않음), `SttProviderConfig::cloud`·`zero_retention()`. 프로필 `stt.remote`(`ProfileStt::remote`). 검증: 클라우드 `api_key` 필수, 원격 종류에 `model_path`·`quant`·`device` 금지, `zero_retention` 은 `elevenlabs` 만, `language` 는 클라우드만, `stt.remote`·프로필 `stt.remote` 는 원격 종류, 원격 방식의 원격 ID 는 프로필 `stt.remote` 또는 기기 `stt.remote`, 경로 이름 겹침 검사도 프로필의 원격 ID 로. `SttConfig::route_name_with`(원격 ID 를 따로 받음) |
| A(허락받은 예외) | `crates/host/src/assembly.rs` 의 exhaustive match 두 곳(`stt_route` 이름 그대로 찾기, `stt_timeout` 생략값)을 `is_remote()` 로. 새 종류를 더하면 컴파일이 깨지는 자리라 코디네이터 허락을 받아 따로 커밋했다(처음엔 `crates/runtime`, rebase 때 git 이 옮겨진 파일에 적용했다) |
| B | `talkloft-llm` 의 `stt.rs` 를 `stt/{mod, openai, deepgram, elevenlabs, wav, terms}.rs` 로 나눔. `http.rs` 에 `KeyHeader`(`Bearer`·`Token`·`Named`)와 `with_key`(값은 늘 sensitive), `with_bytes_body`. `DeepgramStt` |
| C | `ElevenLabsStt`(multipart, `pcm_s16le_16` 머리 없는 PCM, `keyterms` 칸 반복, `zero_retention` → `enable_logging=false`) |
| 공통 | `check_connection` 이 세 원격 종류를 모두 받는다(종류별 요청 하나, 1초 무음, 용어 없음). `transcribe_cpp` 는 `InvalidAddress` |

## 판단

### 리뷰 뒤: 작업 D·H 를 이 브랜치로 당겼다

처음 판(A·B·C)은 「새 종류는 검증을 통과하고 조립이 `UnknownRemoteStt` 로 거절한다」, 「프로필 `stt.remote` 는 검증만, 경로 이름은 작업 H」로 두었다. 리뷰가 두 결과를 찾았다. 이 판단 기록의 처음 판은 두 결과를 놓쳤다.

- **막음:** 기기 `stt.remote` 가 클라우드면 검증은 통과하지만 시작 때 `Assembly::build` 가 실패한다. 설정 DB 읽기 실패가 아니라서 복구 화면도 뜨지 않는다. 그래서 가져오기 한 번으로 다음 실행부터 앱이 시작하지 못한다. main 에서는 검증이 `openai_compatible` 만 받아 이 상태에 닿을 수 없었으니, 이 브랜치가 새로 연 상태다.
- **고칠 것:** 기기 `stt.remote` 가 있으면 프로필이 고른 원격이 아니라 **기기의 원격으로 오디오가 나갔다**(예: 기기 원격 = OpenAI API, 「사적」 프로필은 집 서버). phase2 「무엇이 나가는지」에 어긋난다.

코디네이터는 검증에서 막는 임시책 대신 **작업 D·H 를 당겨 오기로** 판정했다. 까닭: host 경계가 비었고(D-72 A 병합, 다른 워커는 `crates/host` 를 고치지 않는다), 제공자 구현(`DeepgramStt`·`ElevenLabsStt`)이 이미 있어 조립 쪽은 몇 줄이다. 임시책은 작업 D 에서 다시 지워야 하고, 그동안 가져오기·동기화로 들어온 값이 「내용 오류」가 된다. 당겨 온 범위는 다음과 같다.

| 작업 | 한 것 |
| --- | --- |
| D | `build_remote_stt` 가 세 원격 종류를 만든다(`talkloft_llm::remote_stt_from_config`). 경로 해석의 `>` 앞이 `is_remote()`. 시간 제한 생략값은 원격 종류 10초(이미 A 때). 평가 캐시 키는 클라우드면 `<type>:<주소>`(생략이면 그 회사의 기본 주소)·`<type> keyterm-v1`·` no-vocab`·` lang=<값>`, 모델은 생략이면 기본 모델. `talkloft eval --stt <클라우드>` 가 원격으로 올려 가짜 서버로 돌고, 다시 돌리면 캐시를 읽는다. `system_info` 의 원격 줄이 클라우드도 적는다(`nova-3 (클라우드 deepgram)`, 주소는 기기 밖·루프백만). 설정 화면 백엔드: 원격 방식 저장 가능 판정과 연결 확인이 클라우드 `stt.remote` 도 받고(`remote_target`), API 키 절에 원격을 쓰는 경로의 원격 키가 나온다. 「내 서버」 칸(주소·모델·키 사용)은 `openai_compatible` 만 고친다(`remote_provider` 그대로). 클라우드 칸은 화면 몫(작업 F)이라 바인딩을 바꾸지 않았다 |
| H | 경로 이름이 프로필 `stt.remote`(없으면 기기 `stt.remote`)로 만들어진다(`route_name_with`). 만들어 둔 경로를 빌릴 때 프로필의 `stt.remote` 도 대 본다. 미리 만들고 키를 읽는 원격은 `ConfigSet::stt_remotes_in_use`(원격을 쓰는 경로가 가리키는 원격, 꺼진 프로필 포함)이다. 원격을 쓰지 않는 프로필의 `stt.remote` 와, 쓰는 경로가 없는 기기 `stt.remote` 는 키를 읽지 않는다. 동기화 보류 근거 시험(아래)도 넣었다 |

- **키 읽기 대상이 좁아졌다:** 예전에는 「어느 경로든 원격을 쓰면 기기 `stt.remote` 키」를 읽었다. 이제는 그 원격을 실제로 가리키는 경로가 있을 때만 읽는다. 원격을 쓰는 프로필이 모두 자기 `stt.remote` 를 두면 기기 원격의 키는 읽지 않는다(키체인 허락 창이 그만큼 준다).
- **동기화 보류 시험:** 실제 앱에는 설정 검증을 거치는 동기화 게이트(`ApplyGate`)가 아직 없다. 코드에는 시험용 `AcceptAll` 뿐이다. 그래서 D-71 메모리 서버로 끝까지 도는 시험은 쓸 수 없었다. 대신 `crates/config/tests/settings_values.rs` 의 `a_synced_profile_remote_missing_on_this_device_fails_validation_until_it_is_added` 를 썼다. 다른 기기의 프로필 몫을 이 기기 config 문서에 얹으면 `profiles[0].stt.remote` 오류로 거부되고, 이 기기에 제공자를 더하면 얹힌다. 게이트가 생기면 그 거부가 보류가 된다(게이트 거부 → 몫 보류는 `talkloft-sync` 의 `gate_refusal_rolls_back_the_scope_and_a_later_pass_applies_it` 가 이미 본다).
- **옛 판 기기(리뷰 사소 4):** 프로필은 동기화되므로, 이 판의 프로필 `stt.remote` 를 옛 판 기기가 받으면 모르는 키로 경고하고 무시한다. 그 기기는 자기 기기 원격으로 보낸다(위 「고칠 것」과 같은 꼴). D-71 판 맞춤 몫이다.
- **`check_connection` 은 아직 `talkloft-llm` 에 있다.** host 로 옮기는 것은 작업 E(`SttSlots`·`SttDisclosure` 와 함께)다.

### `language` 는 클라우드 둘에만

D-73 표는 `language` 를 두 클라우드 칸에만 적었고 `openai_compatible` 칸은 없다. 받지 않는 종류에 두면 아무 일도 하지 않으므로 「그 종류에 없는 키는 바로 거부한다」(D-73 「근거」 둘째)대로 `transcribe_cpp`·`openai_compatible` 에서 오류로 두었다. 지금 저장된 값 중 이 규칙에 걸리는 것은 없다(키가 새것이다). config.md 의 클라우드 규칙 줄에 한 구절을 더했다.

### 스키마 판은 그대로

설정 파일 `version`·설정 DB 스키마 판(`talkloft-store`) 모두 그대로다. 더한 키(`language`·`zero_retention`·프로필 `stt.remote`)는 모두 선택이고 생략하면 직렬화하지 않아, 옛 값은 그대로 읽히고 옛 판 앱은 새 키가 없는 값을 그대로 쓴다. config.md 「스키마 판이 낮으면 판을 올린다 … 판 올리기는 저장된 값의 모양만 바꾼다」에 해당하는 모양 바꿈이 없다. 다만 새 키가 든 값을 옛 판 앱이 읽으면 모르는 키로 거부될 수 있다(확인하지 않았다) — 동기화된 프로필의 `stt.remote` 가 옛 판 기기에 가는 경우다. 다른 키를 더할 때와 같은 일이고 D-71 의 판 맞춤이 다룬다.

### config.md 예시의 주석은 풀지 않았다 (브리프와 다름)

브리프는 「코드가 받게 되면 주석을 풀어 예시로 올린다」였지만 풀지 않았다. config.md 의 `config.yaml`·`profiles.yaml` 예시는 **기본 설정 파일과 같아야 한다**(`default_files_say_the_same_as_config_md`, 기본값 `crates/config/defaults/` 와 비교). 주석을 풀면 기본 설정에 Deepgram·ElevenLabs 제공자와 `stt.remote` 가 생겨야 하고, 그것은 「기본은 이 기기」라는 1단계 약속(D-73 6 「첫 실행 안내」)을 깬다. D-55 의 내 서버 예시(`remote:`)가 주석인 것도 같은 까닭이다.

대신 `crates/config/tests/doc_examples.rs` 에 `config_md_commented_remote_stt_examples_load_when_uncommented` 를 더했다. 시험 안에서 주석 처리된 원격 STT 예(내 서버·Deepgram·ElevenLabs 제공자, 기기 `stt.mode`·`stt.remote`, 프로필 `stt.mode`·`stt.remote`)를 풀고 `mode` 를 원격으로 바꿔, 스키마와 검증을 경고 없이 지나는지 본다. 문서 예시가 고쳐지면 이 시험이 깨진다.

### Deepgram `redact_usage` 는 보내지 않는다

D-73 「확인할 것」은 「`redact_usage=true` 를 늘 보낼지 작업 B 때 문서로 다시 보고 정한다(작성자 의견: 보낸다)」였다. 공개 문서 검색으로는 녹음 파일 API(`POST /v1/listen`)가 이 이름의 쿼리를 받는다는 것을 확인하지 못했다(스트리밍 참조에 「redact usage」 문서 링크만 보였다). 모르는 매개변수를 늘 보내면 모든 요청이 400 으로 거절될 위험이 있고, 그것을 키 없이 가짜 서버로는 확인할 수 없다. 그래서 보내지 않았다. 사람이 자기 키로 평가할 때(작업 G) Deepgram 문서의 녹음 파일 참조에서 이 매개변수를 확인하고, 있으면 `deepgram.rs` 의 고정 쿼리에 한 줄을 더한다.

### 그 밖의 작은 판단

- **용어 인코딩:** Deepgram `keyterm` 은 `Url::query_pairs_mut`(application/x-www-form-urlencoded)로 싣는다. 공백은 `+`, 그 밖은 퍼센트 인코딩이다. Deepgram 문서는 여러 낱말 용어를 `%20` 또는 `+` 로 잇는다고 적는다.
- **결과의 `language`:** `SttResult::language` 는 요청의 언어 그대로다(`OpenAiCompatibleStt` 와 같다). 제공자의 `language`(예: `multi`)로 보낸 경우에도 요청의 값이다.
- **ElevenLabs 파일 칸:** `file` 칸의 이름은 `audio.pcm`, 형식은 `application/octet-stream` 이다. 문서는 `file_format=pcm_s16le_16` 으로 형식을 알린다.
- **Deepgram 용어 합 400자:** 구분자 없이 용어 글자 수(`chars`)의 합이다.
- **`check_connection`:** D-73 은 연결 확인의 요청 만들기를 host 로 옮기라 한다(작업 E). 지금은 `talkloft-llm` 의 같은 함수가 세 원격 종류를 받게만 했다. 작업 E 가 host 에서 이것을 부르면 된다.
- **시험 도우미:** `tests/stt.rs` 의 multipart 읽기를 `tests/common/multipart.rs` 로 옮겨 두 시험 파일이 같이 쓴다.

## 검증

- `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 없음.
- `cargo test --workspace --no-fail-fast`(D·H 를 당긴 뒤): 시험 바이너리 77개, 통과 1975, 실패 0, 무시 57. 처음 판(A·B·C)은 통과 1967. 처음 판의 새 시험: `talkloft-llm` `tests/cloud_stt.rs` 24개, `stt::terms` 단위 3개, `stt::wav` 단위 1개(옮긴 것 1개 따로), `http` 단위 2개, `talkloft-config` `tests/validation.rs` 11개, `tests/doc_examples.rs` 1개.
- 구분력(수정을 커밋한 뒤 프로덕션 코드를 하나씩 되돌리고 `git checkout HEAD -- <파일>` 로 복구, 매번 `git status` 깨끗함):

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| Deepgram `mip_opt_out` 빼기 | `deepgram_sends_the_wav_…`, `connection_check_sends_…` |
| Deepgram 용어를 `keyterm` 하나로 잇기 | `deepgram_sends_the_wav_…`, `deepgram_cuts_the_terms_…` |
| ElevenLabs `enable_logging=false` 빼기 | `elevenlabs_zero_retention_…`, `elevenlabs_from_config_uses_zero_retention_…` |
| 용어 자르기가 넘는 용어를 건너뛰고 계속 | 단위 2개 + `deepgram_cuts_…`·`elevenlabs_cuts_…` |
| 키 헤더 sensitive 빼기 | `http::tests` 2개 |
| ElevenLabs 에 WAV(머리 있음) 보내기 | `elevenlabs_sends_headerless_pcm_…`, `connection_check_sends_…` |
| `zero_retention` 종류 검사 빼기 | `zero_retention_is_elevenlabs_only_…` |
| 클라우드 `api_key` 필수 빼기 | `cloud_stt_needs_an_api_key_reference` |
| `stt.remote` 를 `openai_compatible` 만으로 | 3개(`cloud_stt_providers_load_…` 등) |
| 프로필 `stt.remote` 를 원격 ID 로 안 씀 | `a_remote_profile_needs_its_own_…`, `a_profile_remote_route_name_…` |
| `language` 클라우드 한정 빼기 | `zero_retention_is_elevenlabs_only_and_language_…` |
| 원격 종류의 로컬 키 금지를 `openai_compatible` 만으로 | `cloud_stt_refuses_local_fields` |

D·H 의 새 시험(재현 시험을 먼저 쓰고 커밋한 뒤 고쳤다. 고치기 전에는 host 의 세 시험이 실패했다): host `a_cloud_device_remote_builds_and_resolves`·`a_profile_remote_names_the_route_and_its_key_is_read`·`a_profile_with_another_remote_does_not_borrow_the_built_route`, cli `the_cloud_cache_key_names_the_vendor_defaults_vocabulary_and_language`·`eval_runs_a_cloud_stt_provider_and_caches_its_transcript`, 데스크톱 `a_cloud_stt_remote_can_be_used_listed_and_checked`·`profile_remote_keys_are_listed_only_when_their_profile_uses_remote`, config `a_synced_profile_remote_missing_on_this_device_fails_validation_until_it_is_added`, runtime `system_info` 시험의 클라우드 줄. 되돌린 것과 실패한 시험:

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| `build_remote_stt` 를 `openai_compatible` 만으로 | host `a_cloud_device_remote_…`, `a_profile_remote_names_…` |
| 경로 이름이 프로필 `stt.remote` 를 무시 | host `a_profile_remote_names_…` |
| 만든 경로를 빌릴 때 `remote` 를 안 봄 | host `a_profile_with_another_remote_…` |
| 경로 해석 `>` 앞을 `openai_compatible` 만으로 | host `a_cloud_device_remote_…` |
| `stt_remotes_in_use` 가 기기 원격만 | host `a_profile_remote_names_…` |
| 평가가 클라우드를 원격으로 올리지 않음 | cli `eval_runs_a_cloud_…` |
| 캐시 키 엔진을 클라우드도 `prompt-v1` 로 | cli `the_cloud_cache_key_…` |
| `system_info` 원격 줄을 `openai_compatible` 만으로 | runtime `lists_system_settings_…` |
| 연결 확인이 「내 서버」만 봄 | 데스크톱 `a_cloud_stt_remote_can_be_used_…` |
| API 키 절이 기기 원격만 봄 | 데스크톱 `profile_remote_keys_are_listed_…` |
| 프로필 `stt.remote` 가 없는 제공자를 가리켜도 통과 | config `a_synced_profile_remote_…` |

## 사람이 확인할 것

- 없음(화면·실제 API 를 건드리지 않았다). 실제 API 와의 꼴 맞음(Deepgram 쿼리 이름, ElevenLabs multipart 칸 이름, 응답 꼴)은 작업 G 에서 사람이 자기 키로 연결 확인을 눌러 본다.

## 남은 것

- 작업 E(host `SttSlots`·`RemoteSttSource`·연결 확인 옮기기·`SttDisclosure`), F(화면의 종류 칸·클라우드 칸·전송 표시, 바인딩 재생성), G(사람이 자기 키로 평가).
- D-71 의 설정 검증 게이트(받은 몫을 이 기기 검증으로 보류)가 생기면 프로필 `stt.remote` 보류를 메모리 서버로 끝까지 도는 시험으로 바꾼다.
- Deepgram `redact_usage`(위).
- 연결 확인은 기기 `stt.remote` 만 본다(`remote_target`). 프로필만 가리키는 원격(프로필 `stt.remote`)은 확인할 길이 없다 — 작업 E(연결 확인을 host 로)·F(프로필 화면의 원격 서버 칸) 몫(재리뷰 사소).
- 옛 판 기기는 동기화로 받은 프로필 `stt.remote` 를 모르는 키로 무시하고 자기 기기 원격으로 보낸다 — D-71 작업 C(판 맞춤) 몫(재리뷰 사소).
