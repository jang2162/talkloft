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

### 새 종류는 설정 검증을 통과하고 조립에서 거절된다

작업 D(`build_remote_stt` 를 세 종류로) 전까지는 `stt.remote: deepgram` 을 둔 설정이 **검증은 통과하고 조립(`Assembly::new`)이 `UnknownRemoteStt` 로 거절**한다. `build_remote_stt` 의 `openai_compatible` 필터와 경로 해석의 `>` 갈래(`remote>local` 의 앞이 `openai_compatible` 인가)는 작업 D 몫이라 그대로 두었다. 그래서 `deepgram>local` 경로 이름은 아직 풀리지 않는다(`stt_route` 가 `None`).

- 까닭: 설정 모양이 D-73 그대로여야 작업 D 가 설정 쪽을 다시 고치지 않는다. 검증에서 「아직 지원하지 않음」으로 막으면 작업 D 에서 그 규칙을 다시 지워야 하고, 그동안 가져오기·동기화로 들어온 값이 「내용 오류」가 된다.
- 위험: 지금 앱에서 사람이 이 값을 만들 길은 YAML 가져오기뿐이다(화면은 작업 F). 가져와도 조립이 거절하므로 받아쓰기가 클라우드로 나가지 않는다.

### 프로필 `stt.remote` 는 검증까지, 경로 이름은 작업 H

검증은 프로필 `stt.remote` 를 본다(원격 ID = 프로필 `stt.remote`, 없으면 기기 `stt.remote`). 그러나 host 의 `route_names` 는 아직 `route_name(mode, local)`(기기 `stt.remote`)를 써서 프로필의 원격 ID 를 무시한다. D-73 의 작업 H(경로 이름 만들기·키 읽기 대상·동기화 보류 시험)가 `SttConfig::route_name_with` 로 바꾼다. 그 전까지 「기기 `stt.remote` 없음 + 프로필 `remote_only` + 프로필 `stt.remote`」인 설정은 검증을 통과하고, 경로 이름이 이 기기 모델 ID 가 된다(이 기기로 받아쓴다. 밖으로 나가지 않는 쪽으로 틀린다).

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
- `cargo test --workspace --no-fail-fast`: 통과 1967, 실패 0, 무시 57. 새 시험: `talkloft-llm` `tests/cloud_stt.rs` 24개, `stt::terms` 단위 3개, `stt::wav` 단위 1개(옮긴 것 1개 따로), `http` 단위 2개, `talkloft-config` `tests/validation.rs` 11개, `tests/doc_examples.rs` 1개.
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

## 사람이 확인할 것

- 없음(화면·실제 API 를 건드리지 않았다). 실제 API 와의 꼴 맞음(Deepgram 쿼리 이름, ElevenLabs multipart 칸 이름, 응답 꼴)은 작업 G 에서 사람이 자기 키로 연결 확인을 눌러 본다.

## 남은 것

- 작업 D: `build_remote_stt` 를 세 종류로(`DeepgramStt::from_config`·`ElevenLabsStt::from_config`), 경로 해석의 `>` 앞을 `is_remote()` 로, 평가 캐시 키(`deepgram keyterm-v1`·`elevenlabs keyterm-v1`). runtime `logging/system_info.rs` 의 원격 줄(`openai_compatible` 만 보임)과 데스크톱 `settings_screen/stt.rs` 의 원격 칸도 그때 본다.
- 작업 H: host `route_names` 가 `route_name_with` 로 프로필 `stt.remote` 를 쓰게, 키 읽기 대상에 프로필이 가리키는 원격을 더하기.
- Deepgram `redact_usage`(위).
