# 원격 연결 2부 판단 기록 (무음 트랙 순서 3)

- 결정: [D-55](../../adr/d-55-remote-stt-and-stt-chain.md). 계획: [원격 연결 2부 구현 계획](../plans/2026-11-02-remote-connection.md). 브랜치 `jang2162/silent-remote`, 1부 설계 커밋 `e711391`·`dda3751` 뒤.
- 이 기록은 구현 워커의 판단 기록이다. 코디네이터 판정 전이다.

## 만든 것

계획 「작업 순서」 1~9를 그 순서로 커밋했다.

| # | 커밋 | 한 일 |
| --- | --- | --- |
| 1 | `e842749`, `f98e3e7` | 설정: `SttProviderType::OpenaiCompatible`, STT 제공자 `base_url`·`api_key`·`vocabulary`, `stt.mode`(`SttMode`, 기본 `local`)·`stt.remote`, 프로필 `stt.mode`. 검증(종류별 필드, `stt.default`·프로필 `stt.provider`는 `transcribe_cpp`, `stt.remote`는 원격 종류, 원격 방식인데 `stt.remote` 없음(꺼진 프로필 포함), 원격 경로 이름이 STT 제공자 ID와 같음, 평문 키 거부). 기본 YAML 주석 줄(값은 그대로). `ConfigSet::stt_remote_in_use`, `SttConfig::route_name` |
| 2 | `2d6e7f9`, `e39b240` | `OpenAiCompatibleStt`(`crates/llm/src/stt.rs`): 메모리 WAV, multipart, `prompt` 조립(용어 100자·문맥 120자·낱말 경계), 덤프 지우기(`", "`), 오류 분류(`http.rs` 공유), 연결 3초, 키 헤더, 루프백 프록시 끔, 연결 확인 `check_connection`(무음 1초·20초). 루트 `Cargo.toml`에서 `reqwest`의 `multipart` 기능을 켰다(`Cargo.lock`에 `mime_guess`) |
| 3 | `2a0b4cb` | core: `SttProvider::vocabulary_sent`(아래 「설계와 다르게 한 것」), `SttChain::transcribe_skipping`, `StreamingTranscriber`가 세션 안에서 실패한 칸(취소 제외)을 건너뜀, `Transcript::failed_attempts`가 `ChunkAttempt`(조각 번호)이고 트레이스 `failed_attempts[].chunk` |
| 4 | `bd753bb` | runtime: 기본·프로필 경로 이름을 구성 때 만들어 `stt_provider_name`이 빌려 줌(시그니처 그대로), `stt_route`(정확한 ID 먼저), `default_stt_mode`, `remote_stt`(원격 방식이 있을 때만 키를 읽어 미리 만듦), `DEFAULT_REMOTE_STT_TIMEOUT` 10초, `SystemInfo`의 `stt.mode`·`stt.remote`·원격 제공자 줄(주소 없이 「루프백/이 기기 밖」) |
| 5 | `b644029` | 셸: `EngineStt::chain(경로 이름)`, `remote_first`에서 이 기기 모델을 쓸 수 없으면 원격만, 기본 방식이 원격이면 시작 때 올리지 않음·되돌리기 = 내리기·쓰는 녹음이 없으면 바로 내림, `ModelState::OnDemand`(할 일 아님), 설정이 바뀔 때 기본 방식도 비교 |
| 6 | `124e44c` | 설정 화면 백엔드 `settings_screen/stt.rs`: 「음성 인식(STT) 방식」 값·쓰기(`save_speech_setting`), 연결 확인(`check_remote_stt`), API 키 칸에 `stt.remote` 키, 프로필 STT 방식 칸(`ProfileEdit::SetSttMode`), 「정리 방식」의 `local_host`·`local_loopback`. 바인딩 재생성 |
| 7 | `19126d8` | UI: `SpeechInput.tsx`(기본 설정 화면, 언어와 정리 방식 사이), 프로필 편집의 STT 방식 칸과 모델 칸 안내·흐림, 「정리 방식」 문구(자체 서버, 메모리 경고는 루프백일 때만, 원격 주소 전송 표시). 문구 로직은 `screen.ts`와 시험 |
| 8 | `15e9daa`, `29d3b39` | 평가: `PipelineEnv::stt_slots`(기본 구현 한 칸), 첫 칸은 바로·뒤 칸은 처음 필요할 때(`LazySlot`), `--stt <원격 ID>`, 캐시 키는 첫 칸(원격: 서버 모델·주소(userinfo·쿼리 제거)·`openai_compatible prompt-v1`), 첫 칸만으로 끝난 전사만 캐시, `items.jsonl`의 `chunks[].provider`·`failed_attempts`, `summary.md` 머리 「STT 체인(프로필별)」 |
| 9 | `de9cba5`, `aa72539` | providers.md·D-55의 `vocabulary_sent` 문장을 코드와 맞춤(코디네이터 허락), `eval/README.md`에 원격 STT로 돌리는 법, 평가 요약 셋 |

## 브리프·계획에 없던 판단

- **`device`를 `Option<SttDevice>`로 바꿨다.** config.md는 원격 제공자에 `device`를 쓰면 오류라고 한다. 기존 타입은 생략과 `auto`를 가를 수 없어서다. 읽는 곳은 `SttProviderConfig::device()`(생략하면 `auto`). 직렬화는 값이 있을 때만이라 `device`를 적지 않은 제공자의 스냅숏에서 `device: auto` 줄이 빠진다(값의 뜻은 같다). 처음 커밋 뒤 CLI·runtime 시험의 두 자리를 늦게 고쳤다(`f98e3e7`) — 아래 「지침 보고」 1.
- `SttProviderConfig`의 `Debug`가 `base_url`을 가린다(userinfo·쿼리에 키를 넣는 서버). LLM 쪽 `LlmProviderConfig`는 가리지 않는다(그대로 뒀다).
- `http.rs`에 상태 코드를 잃지 않는 `CallError`를 두고 `send_json`을 그 위에 얹었다(연결 확인이 401·404·5xx를 가르려고). 연결 단계 오류를 시간 초과보다 먼저 본다(reqwest는 연결 시간 제한에 `is_timeout`과 `is_connect`를 함께 켠다. 설계는 `Unavailable`/`connect failed`). 클라이언트 타임아웃이 없는 LLM 쪽에는 영향이 없다.
- 응답은 JSON 객체(`Map`)로 읽고 `text`를 꺼낸다. 구조체로 받으면 serde가 `["…"]` 배열도 받아 버렸다(시험이 잡았다).
- 연결 확인 결과에 설계의 여덟 분류 밖에 「주소가 http(s)가 아님」과 「원격 서버 없음」을 더했다.
- `stt_provider_name`은 받은 프로필이 이 구성의 같은 `id` 프로필과 STT 설정(방식·모델)이 다르면(다른 구성에서 고른 프로필) 이 기기 모델 이름으로 물러선다. 반환 타입이 `&str`이라 그 자리에서 경로 이름을 만들 수 없다.
- 검증 오류 자리: 기기 방식이 원격인데 `stt.remote`가 없으면 `stt.mode`에 한 번만 알린다(방식을 적지 않은 프로필마다 되풀이하지 않는다). 프로필 경로 이름의 겹침은 프로필 `stt.mode`, 방식을 적지 않았으면 `stt.provider`에 알린다.
- 셸의 임대(되돌리기 타이머)는 이 기기 칸에만 건다. 원격만 쓰는 녹음은 모델을 쓰지 않는다.
- 평가 CLI의 `remote_first`도 앱처럼 이 기기 모델을 쓸 수 없으면 원격만으로 돈다(표준 오류에 한 줄).
- 평가 `ChunkRun`에 `provider`가 생겨 `Copy`를 뺐다. 옛 `items.jsonl`은 그대로 읽힌다(`old_run_records_read_back_unchanged`).
- 원격 STT 키 줄(`remote-stt`)은 「음성 인식(STT) 방식」 묶음에도 「API 키」 절과 같은 줄(`KeyRow`)로 보인다. 「API 키」 머리말을 「LLM 정리와 원격 STT 서버에 쓰는 키」로 고쳤다.
- 「정리 방식」의 「찾기」 아래에 「이 기기의 Ollama·LM Studio 만 찾는다, 내 서버는 주소를 직접 적는다」 한 줄을 더했다.
- 기존 시험 셋을 고쳤다: core `recorded_vocabulary_is_what_the_last_successful_chunk_was_sent`(옛 동작 「실패한 칸을 다음 조각에서 다시 부름」을 못 박고 있어 D-55 규칙으로 시나리오를 바꿨다. 의도 「기록하는 용어는 마지막 성공 조각 기준」은 그대로), config `de.rs`의 모르는 키 시험(`api_key`가 이제 아는 키라 `auth_key`로), 평가의 옛 기록 비교(새 칸을 더하는 도우미).
- (리뷰 반영 회차) CLI 로그가 명령이 받은 `--data-dir`을 따르게 고쳤다(`settings`·`diagnostics`). 원격 연결 범위 밖이지만, 무음 트랙이 실제 데이터 폴더를 건드리지 않고 CLI를 돌리는 데 필요해 이번에 넣었다(아래 「리뷰 반영」).
- 실제 원격 서버 평가는 `HOME`을 scratchpad로 바꾼 격리 데이터 폴더에서 돌렸다(모델 파일은 심볼릭 링크, 검증 기록은 복사). 아래 「지침 보고」 2의 까닭이다.

## 설계와 다르게 한 것

- **`SttResult::vocabulary_sent` 대신 `SttProvider::vocabulary_sent(&self, req) -> Option<usize>`(기본 `None`).** 받아쓰기 시험(`apps/desktop/src-tauri/src/dictation/tests.rs:217`, 음성 트랙 몫)의 가짜 STT가 `SttResult`를 구조체 리터럴로 만들어, 칸을 더하면 그 파일을 고쳐야 했다. 코디네이터에게 물어(선택지 B) 정했고, 같은 조립 함수로 세므로 실제로 보낸 `prompt`와 갈리지 않는다. providers.md 「STT 제공자」·「`prompt` 조립」과 D-55 「`prompt` 하나에…」 문장을 코드와 맞게 고쳤다(`de9cba5`). 같은 까닭으로 dictation이 리터럴로 만드는 `SttCapabilities`·`TraceContext`에는 칸을 더하지 않았다.
- 그 밖에 설계와 갈린 곳은 찾지 못했다.

## 검증

- 전체 시험 `cargo test --workspace --no-fail-fast -- --skip paste::macos`: **통과 1391, 실패 0, 무시 55**(마지막 실행). 받아쓰기 시험(`dictation::tests`) 60개가 고치지 않은 채 통과했다.
- UI(`apps/desktop/ui`): `pnpm test` **93개 통과**, `pnpm typecheck`·`pnpm lint` 깨끗. UI에는 저장소 포매터(oxfmt) 설정이 없다.
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` 깨끗.
- 바인딩은 `cargo run -p talkloft-app --example export_bindings`로 재생성했다(`apps/desktop/ui/src/bindings.ts`).
- 새 `#[cfg(...)]` 블록은 없다.
- 새 시험(크레이트별): config 검증 12·가림 2·왕복 1, llm 제공자 단위 5·가짜 서버 16, core 세션 4·트레이스 1, runtime 경로 7·시스템 정보(기존 시험에 원격 줄), 런타임 카나리아(기존 시험에 원격 STT 가짜 서버), 셸 8·준비 상태 1, 설정 화면 13, UI 7, 평가 3·CLI 1.

## 구분력

수정을 되돌려 새 시험이 떨어지는지 `--no-fail-fast`로 봤고, 매번 `git checkout -- crates apps`로 복구한 뒤 `git status`가 깨끗했다. 변형 스크립트는 scratchpad의 `mutate.py`·`discriminate.sh`다.

| 대상(계획 「구분력 실증 대상」) | 되돌린 것 | 떨어진 시험 |
| --- | --- | --- |
| 실패 칸 건너뛰기 | `skip.insert` 뺌 | core `a_failed_slot_is_skipped_…`, `a_timed_out_slot_…`, `recorded_vocabulary_…`, 트레이스 `per_chunk_providers_…`, 평가 `a_remote_failure_falls_back_…` |
| `prompt`에서 문맥을 앞에 | 순서 바꿈 | llm `prompt_puts_terms_first_…`, `sends_a_multipart_transcription_request` |
| 용어를 뒤에서 자름 | 뒤에서부터 채움 | llm `vocabulary_is_cut_whole_…` 외 넷 |
| 루프백 프록시 | STT 클라이언트만 루프백 아님으로 | `proxy.rs`가 STT 부분(68줄)에서 떨어짐. 공유 `builder`의 `no_proxy`를 빼면 LLM 부분(48줄)에서 먼저 떨어진다 |
| 리다이렉트를 따라감 | `Policy::none()` 뺌 | llm `does_not_follow_redirects` — **처음엔 떨어지지 않았다.** 307만 봤는데 multipart 본문은 다시 보낼 수 없어 reqwest가 기본 정책에서도 307을 따라가지 않는다. 302·303을 더해 고쳤고(`e39b240`) 이제 떨어진다 |
| `remote_first` 모델 없음을 `NotStarted` | 원격만 분기 끔 | 셸 `remote_first_without_the_model_is_remote_only` |
| `stt_provider_name`이 프로필 방식 무시 | 기기 방식만 씀 | runtime `route_names_follow_the_profile_mode_…` |
| `stt_route`가 정확한 ID를 먼저 찾지 않음 | `>` 든 이름은 정확히 찾지 않음 | runtime `a_provider_id_with_the_separator_…` |
| 원격 방식에서 `load_default`가 올림 | 원격 분기 끔 | 셸 `load_default_loads_nothing_…` |
| 폴백이 섞인 전사를 캐시에 넣음 | `first_slot_only`가 늘 참 | 평가 `only_transcripts_finished_…` — **통합 시험은 처음엔 떨어지지 않았다.** 섞인 전사는 마지막 조각의 장치(`cpu`)로 저장돼 원격 경로(장치 없음) 조회에서 우연히 빗나갔다. 캐시 항목 파일이 생기지 않는지 직접 세게 고쳐(`29d3b39`) 이제 둘 다 떨어진다 |
| `vocabulary_sent` 무시 | 자르지 않음 | core `recorded_vocabulary_is_cut_…`, 트레이스 `per_chunk_providers_…` |

- 「취소는 건너뛰기에 넣지 않음」은 관찰할 수 없다: 칸이 `Cancelled`를 내면 체인이 곧바로 발화를 취소로 끝내 다음 조각이 없다. 코드에 분기는 있고 시험은 없다.

## 원격 서버 평가 결과

- 띄운 것: Homebrew `whisper-cpp`(포뮬러 이름 `whisper.cpp` 1.9.5), 모델 `~/talkloft-remote-stt/ggml-large-v3-turbo-q8_0.bin`(874,188,075 바이트), `whisper-server --host 127.0.0.1 --port 18178 --inference-path /v1/audio/transcriptions`(처음엔 `-l` 없이, 다음엔 `-l ko`). 포트는 띄우기 전에 비어 있음을 봤다.
- **서버는 요청의 `language` 칸을 따르지 않는다.** `-l` 없이 띄우고 `language=ko`를 보내도 서버 로그가 `lang = en`이고 한국어 녹음에서 한글이 0자였다. `-l ko`로 띄우면 한국어가 나온다. 그래서 평가는 `-l ko`로 돌렸다. 이 서버를 쓰는 사용자도 `-l ko`가 필요하다(아래 「지침 보고」 3).
- **서버는 `prompt` 칸을 읽는다.** 같은 녹음 5개를 `prompt` 유무로 보내 5개 모두 결과가 달랐다.
- `prompt` 자르기 경고: 서버 로그의 요청 319건(평가 7회 포함)에서 자르기·경고 줄은 0건이다. whisper.cpp가 자르기를 로그에 남기는지는 확인하지 않았다 — 「경고가 없었다」이지 「자르지 않았다」의 보증이 아니다.
- 설정: 실제 설정 DB를 읽기 전용으로 내보내 scratchpad에서 고쳤다(`llm.chain`과 프로필 `llm.chain` 비움, `local-whisper` 기준선 제공자와 `remote` 제공자 더함). 조건별 폴더 `vocab-on`(`vocabulary: true`)·`vocab-off`(`false`)·`fallback`(`stt.mode: remote_first`).
- dev 40발화(builtin), fast, `--no-cache`, 조건마다 3회. 기준선은 이 기기 `local-whisper`(같은 모델 whisper-large-v3-turbo Q8_0, 용어를 받지 않음, D-39) 1회. 세는 법은 D-39와 같다(깨짐은 무음이 아닌 항목 중 STT CER 0.5 이상. 단 CER 정규화는 D-39의 손 정규화가 아니라 채점기의 것). 사전 용어 5개(`React`·`useEffect`·`Kubernetes`·`talkloft`·`Tauri`)라 100자 안에 다 실렸다.

| 조건 | 사전 단어 끼어듦¹ | 목록 덤프² | 한국어 발화 깨짐 | 실행마다 바뀐 항목 | STT CER | STT 용어 정확도 |
| --- | --- | --- | --- | --- | --- | --- |
| 원격, 용어 실음 | 0/120 | 0/120 | 30/120 (10/40 × 3) | 0/40 | 23.0% | 36/132 (27.3%) |
| 원격, 용어 뺌 | 0/120 | 0/120 | 30/120 (10/40 × 3) | 0/40 | 21.3% | 27/132 (20.5%) |
| 이 기기 `local-whisper` | 0/40 | 0/40 | 10/40 | (1회) | 21.2% | 10/44 (22.7%) |

¹ STT 원문에 기대 문장에 없는 사전 용어가 든 항목. ² 사전 용어 둘 이상이 쉼표로 이어졌거나 `glossary`가 든 항목.

- 용어를 빼면 원격 결과는 이 기기 기준선과 깨진 항목 집합까지 같다(CER 21.3% 대 21.2%). 원격 경로와 `prompt`의 문맥 부분만으로는 해가 없다.
- **용어를 실으면 깨진 항목이 바뀐다.** 수는 같지만(10/40) 용어가 거의 없는 발화 셋이 새로 깨진다 — `fix-002`(자기 정정, CER 0 → 1.23, 한글 30자 → 한글 12자·라틴 37자), `msg-002`(메신저, 0 → 0.55, 라틴 11자 끼어듦), `code-010`(0.30 → 0.55). 대신 용어가 많은 셋이 나아진다(`code-004` 0.51 → 0.29, `term-002` 0.60 → 0.40, `term-006` 0.62 → 0.29). 3회 모두 같았다(결정적). 범주별 오류 수 변화: 자기 정정 +47, 메신저 +14, 용어 많음 −26, AI 코딩 질문 −22. 한국어 발화가 영어로 깨지는 것은 D-39가 본 해와 같은 종류다.
- 덤프를 지운 조각 수는 세지 못했다: 평가 `items.jsonl`에 `vocabulary_echo_chunks`가 없다(트레이스에는 있다). 목록 덤프 꼴(²)은 결과 텍스트에 0건이었다.
- 결정에 쓴 실행의 요약: `eval/reports/d55-fast-remote-vocab-on.md`, `d55-fast-remote-vocab-off.md`, `d55-fast-local-whisper.md`(`aa72539`).

### 결정 제안: 원격 STT `vocabulary` 기본값을 거짓으로

- 근거: Whisper 계열 원격 서버(whisper.cpp)에서 용어를 실으면 STT 용어 정확도는 +6.8%p지만, 용어가 없는 한국어 발화가 결정적으로 영어로 깨진다(dev 40개 중 2개가 CER 0에서 0.55 이상으로). 용어 철자는 STT 뒤의 사전 치환이 이미 맡는다(D-39 「근거」). 원격 서버는 Whisper 계열이 많다(D-55 「근거」).
- 제안: 새 결정으로 `stt.providers.<id>.vocabulary`의 생략 값을 거짓으로 바꾼다(D-39를 원격에도 적용). 설정 화면 전송 표시는 이미 `vocabulary`를 따른다. 용어를 받는 원격 모델(예: Qwen3-ASR 서버)이 생기면 그 제공자에서 `vocabulary: true`를 가져오기로 켠다.
- 리뷰 반영 회차에서 받아들였다: 코디네이터 결정으로 생략 값을 거짓으로 바꾸고, D-55가 아직 main에 없어 새 번호 대신 D-55를 고쳤다(아래 「리뷰 반영」).

### 폴백 확인

- `fallback` 폴더(`stt.mode: remote_first`)로 서버를 끈 채 `--realtime` 3발화(`code-001`·`msg-001`·`long-001`)를 돌렸다(매니페스트는 scratchpad의 부분집합).
- 세 발화 모두 이 기기 모델(`local`, Qwen3-ASR-1.7B)로 끝났다(STT 실패 0). `items.jsonl`의 조각별 제공자는 모두 `local`이고, 실패 시도는 발화마다 첫 조각 하나(`remote`·`unavailable`·`connect failed`, 1~5 ms)뿐이다 — 남은 조각은 원격을 부르지 않았고, 다음 발화는 다시 원격부터 시도했다.
- 첫 발화의 첫 조각만 3,854 ms(모델 올리기와 준비 운전), 둘째 조각은 320 ms였다. 다음 발화들의 조각은 90~393 ms다(평가는 체인을 발화끼리 같이 써 모델이 남아 있다). 꼬리 지연 p90 952 ms.
- 요약 머리: `STT 체인(프로필별): ai_coding=remote → local, messenger=remote → local`.

## dev 평가를 하지 않는 근거

계획 「dev 평가」대로 하지 않았다. 기본 설정의 동작이 바뀌지 않음을 이렇게 확인했다.

- 내장 기본값: `stt.mode` 기본 `local`, `stt.remote` 없음(`stt_mode_defaults_to_local_and_remote_is_unused`). 기본 YAML에는 주석 줄만 더했다 — `design_default_files_load_without_errors_or_warnings`·`reads_a_minimal_file_with_design_defaults`(`Config::default()`와 같음)가 통과하고, 처음 설정 DB 값의 내보내기·가져오기 왕복이 같다(`export_then_import_gives_the_same_values`).
- 기본 설정의 경로 이름은 이 기기 모델 ID 그대로다(`route_names_follow_the_profile_mode_then_the_device_mode`의 `local`). 받아쓰기 시험 60개가 고치지 않은 채 통과했다.
- 기본 설정에서 도는 바뀐 코드는 core의 실패 칸 건너뛰기와 `vocabulary_sent`뿐이다. 칸이 하나면 그 칸이 실패한 조각에서 발화가 끝나므로 건너뛸 다음 조각이 없고, 이 기기 제공자는 `vocabulary_sent`가 `None`(전부)이다.
- 기본 방식이 `local`이면 `load_default`·되돌리기는 이전 분기 그대로다(셸 시험의 대조군 `local`).

## 남은 것

- 실제 데이터 폴더 `logs/cli-20261102.log`에 남은 내용 없는 한 줄(`settings exported files=5`, 14:32)은 그대로 있다(실제 데이터 폴더에 쓰지 않는다는 계약이라 지우지 않았다). 그 원인(CLI 로그가 `--data-dir`을 따르지 않음)은 리뷰 반영 회차에서 고쳤다. `talkloft eval`은 `--data-dir`이 없어 여전히 `HOME` 격리로 돌린다(`eval/README.md` 「실행」).
- 연결 시간 제한 분류 순서에 구분력이 없다(리뷰 사소 5). `crates/llm/src/http.rs` `classify_transport`는 `is_connect`를 `is_timeout`보다 먼저 봐 연결 시간 제한(3초)을 `Unavailable`(`connect failed`)로 두는데, 두 분기를 뒤집어도 `talkloft-llm` 시험 74개가 모두 통과한다(리뷰어 실증). 연결이 응답 없이 걸리는 경우를 결정적으로 만들기 어려워 이월한다. 고칠 방향 후보: `connect_timeout`을 시험에서 짧게 주입할 수 있게 하고, `accept` 백로그를 채운 리스너(받아들이지 않아 연결이 걸림)로 그 시간을 넘긴다.
- 평가 `items.jsonl`에 `vocabulary_echo_chunks`가 없어 원격 덤프 지우기를 평가로 셀 수 없다.
- 「기본이 `local`이고 한 프로필만 원격 먼저일 때 기본 모델은 그대로 올라가 있음」은 실제 모델 없이 칸을 만드는 것이 모델을 내리거나 올리지 않는 것까지만 시험했다(시험에서 실제 모델을 올리지 않는다).
- 판단값(원격 시간 제한 10초, 연결 3초, `prompt` 100·120자, 연결 확인 20초)은 다시 재지 않았다. 평가에서 원격 시간 초과는 0건이었다(평가는 시간 제한을 두지 않는다).

## 음성 확인 묶음 (음성 트랙에 넘길 것)

계획의 것:

- 기본은 이 기기만, 한 프로필만 원격 먼저로 둔 채 두 프로필로 번갈아 받아써 각 발화의 조각별 제공자가 맞는지(`talkloft traces show`).
- 원격 먼저로 받아쓰다 원격 서버를 끄면 첫 조각이 이 기기 모델로 입력되는지, 알약에 「모델 준비 중」이 뜨지 않는지, 트레이 준비 상태.
- 기본 방식이 원격 먼저일 때 폴백으로 이 기기 모델을 올리는 동안과 그 올리기가 실패한 뒤의 트레이 상태(리뷰 사소 6). `ensure_loaded`가 그 때도 상태를 `Loading` → `Ready`/`Failed`로 바꿔 「올리는 중」이 잠깐 보이고, 실패하면 다음 기본 모델 올리기(설정 바뀜·받기 끝남) 전까지 「올리지 못함」 할 일이 남는다. 폴백 모델이 고장 났다는 뜻이라 틀린 표시는 아니다.
- 원격만 방식에서 모델을 받지 않은 기기의 첫 실행·트레이 상태.
- 설정 화면 「음성 인식(STT) 방식」의 연결 확인·전송 표시.

새로 생긴 것:

- 기본이 원격(원격 먼저)이고 이 기기 모델이 올라가 있지 않을 때 서버를 끄고 받아쓰면 첫 조각이 모델 올리기만큼 늦다(평가에서 3.9초). 실제 앱의 `stt.timeout_ms`(60초) 안에 드는지와 알약 표시.
- 기본 방식을 이 기기 → 원격으로 바꾸면 쓰는 녹음이 없을 때 모델이 바로 내려가는지(활성 상태 보기 등으로 메모리), 원격 → 이 기기로 바꾸면 다시 올라가는지.
- whisper.cpp 서버를 `-l ko` 없이 띄우면 한국어가 영어로 나온다 — 실제 앱에서 사용자가 그렇게 띄웠을 때의 증상 확인.

## 앱 화면 확인 (소리 없이 화면만)

음성 트랙이 쉬는 때인지 사용자에게 먼저 묻는다(D-53).

- 기본 설정 「음성 인식(STT) 방식」: 방식 셋, 원격 서버가 없을 때 원격 방식을 고르면 칸 옆 「원격 서버 주소와 모델을 먼저 저장한다」, 주소·모델 함께 저장 뒤 칸별 저장, 키 사용 켜기(API 키 줄이 생김), 연결 확인 결과 문구(서버 켬·끔·잘못된 경로), 전송 표시(루프백·원격 주소·`vocabulary: false`), 「원격 먼저」인데 기본 모델을 받지 않았을 때 안내와 받기 단추, 「원격만」일 때 STT 모델 칸의 「쓰지 않는다」, 자기 방식 프로필 목록.
- 프로필 편집 「받아쓰기」: STT 방식 칸(「기본 방식 따름」 포함), 원격 서버 없이 원격 방식을 고르면 칸 옆 오류, 원격만이면 모델 칸 흐림, 원격 먼저면 「원격이 실패하면 이 모델로 받아써요」.
- 「정리 방식」: 「자체 서버 (이 기기나 내 서버)」 이름, 원격 주소(`http://100.x.y.z:11434/v1`)를 넣으면 메모리 경고가 사라지고 「받아쓴 텍스트가 <호스트>로 전송돼요」가 보이는지.
- 「API 키」 머리말 문구.

## 지침 보고

1. **틀린 곳: 종료 코드를 잃는 검사.** 1번 커밋 뒤 `cargo check … 2>&1 | grep … | head`를 배경으로 돌렸는데 파이프 끝(`head`)의 종료 코드 0과 빈 출력만 보고 「통과」로 읽었다. 실제로는 CLI·runtime 시험의 두 자리가 컴파일되지 않았다(`f98e3e7`로 고침).
   - 어느 문서: `docs/guideline/base/`의 검증 절(이 저장소 `AGENTS.md`의 「「통과」를 보기 전에 몇 개가 실행됐는지 확인한다」 절). 사본이라 `guideline propose`로 올린다.
   - 넣을 문장: 「How to apply」에 「검사·시험 출력을 `| grep`·`| head`로 줄이면 종료 코드가 파이프 끝의 것이 된다. 출력은 파일로 받고 `$?`(또는 `set -o pipefail`)로 성공을 본다. 출력이 비었으면 통과가 아니라 아직 확인하지 않은 것이다.」
2. **빈 곳: CLI가 실제 데이터 폴더에 쓰는 것.** 계획 「실제 원격 서버로 평가하기」는 `settings export`가 「읽기만 하므로 된다」고 하고 평가 명령을 그대로 돌리라고 하는데, CLI 로그는 늘 기본 데이터 폴더 `logs/`에 쓰이고(`--data-dir`을 따르지 않는다) `talkloft eval`은 그 데이터 폴더의 기록 DB를 연다(`eval/README.md` 「처음 돌리면 … 기록 DB와 `device_id`가 생긴다」).
   - 어느 문서: [D-53](../../adr/d-53-two-track-roadmap.md) 「두 트랙이 부딪히지 않게」(확정 문서라 새 ID나 구현 안내로) 또는 `eval/README.md` 「실행」의 준비 목록.
   - 넣을 문장: 「무음 트랙이 CLI(`talkloft eval`·`settings export` 등)를 돌리면 CLI 로그가 늘 기본 데이터 폴더의 `logs/`에 쓰이고, `talkloft eval`은 그 폴더의 기록 DB를 연다. 실제 데이터 폴더에 쓰지 않으려면 `HOME`을 임시 폴더로 바꿔 돌리고, 필요한 모델 파일은 그 아래 `Library/Application Support/talkloft/data/models/<모델>/`에 링크하고 `.verified` 기록을 복사한다.」 고칠 코드 후보: `apps/cli/src/logging.rs`가 `--data-dir`을 따르게.
3. **빈 곳: whisper.cpp 서버의 언어.** config.md 「config.yaml」의 원격 STT 규칙과 「설정 화면: 음성 인식(STT) 방식」에 서버 쪽 설정이 없다.
   - 어느 문서: [config.md](../../guides/design/config.md) 「설정 화면: 음성 인식(STT) 방식」(또는 사용자 안내가 생기면 그곳).
   - 넣을 문장: 「whisper.cpp `whisper-server`(1.9.5에서 확인)는 요청의 `language` 칸을 따르지 않고 서버를 띄울 때의 `-l`(기본 `en`)을 쓴다. 한국어로 받아쓰려면 `-l ko`로 띄운다. `prompt` 칸은 따른다.」 `eval/README.md`에는 이번에 적었다.

처리(리뷰 반영 회차):

- 1: 코디네이터가 사용자에게 올렸다.
- 2: 처리했다. CLI 로그가 명령이 받은 `--data-dir`을 따르고([logging.md](../../guides/design/logging.md) 「파일과 보존」), `eval/README.md` 「실행」에 실제 데이터 폴더를 건드리지 않고 돌리는 법(`settings export --db … --data-dir …`, `talkloft eval`은 `HOME` 격리와 모델 링크)을 적었다. D-53은 고치지 않았다.
- 3: 처리했다. [config.md](../../guides/design/config.md) 「설정 화면: 음성 인식(STT) 방식」 끝에 넣었다.

## 리뷰 반영

리뷰 판정은 「고친 뒤 병합」(막힘 없음, 중요 1, 사소 5)이다. 코디네이터 판정대로 처리했다.

| 발견 | 처리 |
| --- | --- |
| 중요 1: 평가 STT 캐시 키가 원격 제공자의 `vocabulary`를 모름 | 고쳤다. 원격 키의 엔진 칸이 용어를 싣지 않으면 `openai_compatible prompt-v1 no-vocab`, 실으면 `openai_compatible prompt-v1`(`apps/cli/src/eval/pipeline.rs` `remote_model_key`). 생략은 뺌과 같은 키다. 시험 `the_remote_cache_key_tells_vocabulary_on_from_off`. D-55 「평가」, evaluation.md 「채점 도구」, `eval/README.md` 원격 줄을 맞췄다 |
| 사소 2: providers.md 로그 문장 | 「제공자는 로그를 남기지 않는다. 체인이 칸마다 제공자 ID·오류 분류(HTTP 상태 포함)·걸린 시간을 남긴다」로 |
| 사소 3: providers.md 「체인과 폴백」 첫 문단 | 「발화의 방식(프로필 `stt.mode`, 없으면 기기 `stt.mode`)」으로 |
| 사소 4: 설계 문서의 연대기·작업 지시 말투 | providers.md(「이미 있다」 줄 삭제, 「받아쓰기 흐름은 고치지 않는다」 삭제, 「지금처럼」 둘), hotkeys-profiles.md(「지금처럼」, 「지금의 제공자 이름」, 「위 정책은 이렇게 바뀐다」), models.md·onboarding.md(「지금처럼」), config.md(「무음 트랙 원격 연결에서 더한다」)를 지금을 말하는 문장으로. 찾은 범위: `git diff d7b0ef9..HEAD -- docs/guides/design`의 더한 줄 |
| 사소 5: 연결 시간 제한 분류 순서에 시험 없음 | 이월(「남은 것」에 고칠 방향 후보) |
| 사소 6: 원격 기본에서 폴백 올리기 동안·실패 뒤 트레이 상태 | 코드는 고치지 않고 「음성 확인 묶음」에 한 줄 |

원격 `vocabulary` 기본값(코디네이터 결정, 리뷰어 찬성):

- 코드: `SttProviderConfig::sends_vocabulary`의 생략 값을 거짓으로. 시험 `remote_stt_vocabulary_is_off_unless_turned_on`(생략은 끔, `vocabulary: true`는 켬).
- 문서: D-55(상태 줄에 「원격 `vocabulary` 기본값(거짓)은 코디네이터 판단(평가 근거)」, 결정 문장, 근거에 평가 수치와 리뷰어가 짚은 범주별 STT CER 표, 「확인할 것」 첫 항목을 결과로), config.md(필드 설명·기본 YAML 주석·전송 표시), providers.md(능력 줄, 「`prompt` 조립」에 용어 부분은 `vocabulary: true`일 때만), 기본 YAML(`crates/config/defaults/config.yaml` 주석 줄), `eval/README.md`.
- D-39는 고치지 않았다(상태 줄에 이미 「D-55에서 보완」이 있다).
- 설정 화면: 전송 표시는 백엔드가 `sends_vocabulary()`를 그대로 넘기므로(`settings_screen/stt.rs`) 문구 로직을 고칠 것이 없다. 화면이 만든 원격 제공자(`vocabulary`를 적지 않음)는 이제 「사전 용어」 없이 보인다. 옛 기본값을 단언하던 셸 시험 `the_first_server_save_creates_the_remote_provider_and_stt_remote`는 전체 시험에서 떨어져(되돌리기 실증을 패키지 둘로만 돌려 못 봤다) 새 기본값으로 고쳤다. `RemoteSttView::vocabulary`의 문서 주석이 바뀌어 바인딩(`apps/desktop/ui/src/bindings.ts`)을 재생성했다.
- dev 평가를 하지 않는 근거는 그대로다: 내장 기본값과 기본 YAML은 `stt.mode: local`이고 원격 제공자가 없어(기본 YAML의 원격 제공자는 주석 줄) 생략 값이 쓰이는 자리가 기본 설정에 없다. `design_default_files_load_without_errors_or_warnings`·`stt_mode_defaults_to_local_and_remote_is_unused`가 통과한다.

CLI 로그(코디네이터 판정 7):

- 설계 판단: config.md 「위치」의 데이터 폴더는 설정 DB·기록 DB·모델·로그를 담고, `settings`·`diagnostics`의 `--data-dir`은 그 데이터 폴더를 받는다. 받은 폴더의 `logs/`에 쓰는 것이 설계에 맞다고 보고 고쳤다(ask 없음).
- 코드: `apps/cli/src/main.rs`의 `Command::data_dir`가 받은 `--data-dir`을 `logging::init`에 넘긴다. 없으면 이 OS의 기본 위치, 폴더가 없으면 로그를 걸지 않는 규칙은 그대로다. `eval`·`traces`·`models`는 `--data-dir`이 없어 기본 위치다.
- 시험: `logs_go_to_the_given_data_dir_not_the_default_one`(샌드박스 `HOME` 아래 기본 데이터 폴더를 만들어 두고 `--data-dir`로 다른 폴더를 주면 그 폴더의 `logs/`에만 `cli-*.log`). 옛 동작을 못 박던 `verbose_logs_go_to_stderr_and_file_never_stdout`(진단 내보내기)는 받은 폴더의 `logs/`를 보고 기본 폴더에 쓰지 않았는지 보도록 고쳤다.
- 문서: logging.md 「파일과 보존」 표의 CLI 줄, `eval/README.md` 「실행」 준비 목록.

리뷰 반영 구분력:

| 대상 | 되돌린 것 | 결과 |
| --- | --- | --- |
| `vocabulary` 기본값 | `unwrap_or(false)` → `unwrap_or(true)` | `talkloft-config`·`talkloft`에서 2 실패: `remote_stt_vocabulary_is_off_unless_turned_on`, `the_remote_cache_key_tells_vocabulary_on_from_off` |
| 캐시 키 | 엔진 칸 분기를 늘 「실음」으로(`if true \|\| …`) | `talkloft` 92 통과, 1 실패: `the_remote_cache_key_tells_vocabulary_on_from_off` |
| CLI 로그 위치 | `logging::init`에 늘 `None` | `talkloft`의 `settings`·`diagnostics` 시험에서 2 실패: `logs_go_to_the_given_data_dir_not_the_default_one`, `verbose_logs_go_to_stderr_and_file_never_stdout` |

되돌린 뒤 복구했다. CLI 로그 변형을 `git checkout -- apps/cli/src/main.rs`로 되돌리다 아직 커밋하지 않은 `main.rs` 수정까지 지워 다시 적용했고, 다시 적용한 뒤 `talkloft` 시험 94개가 통과했다.

리뷰 반영 검증(출력은 파일로 받고 종료 코드를 따로 봤다): `cargo fmt --all --check` 0, `cargo clippy --workspace --all-targets -- -D warnings` 0, `cargo test --workspace --no-fail-fast -- --skip paste::macos` 0 — `test result` 합계 통과 1394, 실패 0, 무시 55(`dictation::tests` 60개 고치지 않은 채 통과). UI `pnpm test` 93개 통과, `pnpm typecheck`·`pnpm lint` 0. 원격 서버 평가는 다시 돌리지 않았다(기본값만 바뀌고 두 조건은 이미 쟀다). 띄운 것: 없음(끝나는 `cargo`·`pnpm` 명령뿐) / 끈 것: 해당 없음.

## 띄운 것·끈 것

- 띄운 것: `whisper-server`(127.0.0.1:18178) 두 번(`-l` 없이, `-l ko`), 평가 실행 7회와 폴백 확인 1회(끝나면 끝나는 명령), Homebrew 설치·모델 받기(끝남).
- 끈 것: `whisper-server` 둘 다(포트 18178 닫힘 확인, `pgrep` 없음). 남은 배경 프로세스 없음.
- 저장소 밖에 남긴 것: `~/talkloft-remote-stt/`(모델·설치 로그, 사용자 승인), Homebrew `whisper-cpp`.

## 병합 판정 (코디네이터)

- 리뷰어(Claude Opus) 판정 「고친 뒤 병합」, 막힘 없음, 중요 1(평가 캐시 키에 원격 `vocabulary` 없음)·사소 5. 리뷰어가 다시 돌린 검증: fmt·`build --locked`·clippy 깨끗, `cargo test --workspace --no-fail-fast -- --skip paste::macos` 통과 1391·실패 0·무시 55(받아쓰기 시험 60개 그대로 통과), UI 93. 되돌림 9건 중 8건이 시험을 떨어뜨렸고, 남은 1건(연결 시간 제한 분류 순서)은 사소 5로 이월했다.
- 원격 STT `vocabulary` 기본값 거짓은 코디네이터 판단이다(구현자의 결정 제안, 리뷰어 찬성, 위 평가 근거). D-55는 병합 전이라 새 번호 없이 D-55에 넣었다.
- CLI 로그가 `--data-dir`를 따르게 한 것은 원격 연결 범위 밖이지만, 무음 트랙이 실제 데이터 폴더를 건드리지 않고 CLI를 돌리는 데 필요해 이번에 넣었다. `talkloft eval`은 `--data-dir`가 없어 여전히 `HOME` 격리가 필요하다(`eval/README.md`). 첫 회차에 실제 데이터 폴더 로그에 남은 내용 없는 한 줄은 지우지 않았다.
- 리뷰 반영 뒤 통과 1394, UI 93. 병합 전 `git diff --name-only`를 브리프와 대조했고 음성 트랙 몫 파일 변경은 0개다.
- 「지침 보고」 1(파이프로 줄인 검사의 종료 코드)은 공용 지침 사본(`docs/guideline/base/`)의 몫이라 사용자에게 올렸다.

## 실제 앱 확인 (2026-11-13)

main `67d20dc` 와 코드가 같은 개발 빌드(미리보기 B 워크트리 번들)로 확인했다. 받아쓰기는 `say -v Yuna` 를 스피커로 틀어 내장 마이크로 받았고, 키는 보내기 직전마다 맨 앞 앱을 확인했다. 확인 전 설정을 내보내 두었다가 끝난 뒤 가져와 `diff -r` 가 비는 것을 봤다.

**앱 화면 확인: 통과.** 방식 셋과 원격 서버 없을 때의 칸 옆 오류, 주소·모델 함께 저장 뒤 칸별 저장, 키 사용 켜기·끄기, 연결 확인 문구 셋(「연결됐어요 (1.1초)」·404 경로 안내·「연결하지 못했어요…」), 전송 표시 셋(루프백·원격 주소·`vocabulary: true`), 「원격 먼저」인데 기본 모델이 없을 때 안내·받기 단추, 「원격만」의 「쓰지 않아요」, 프로필 편집 「받아쓰기」의 선택지·오류·흐림·폴백 안내, 「API 키」 머리말. 「정리 방식」은 이름과 「받아쓴 텍스트가 100.64.1.2로 전송돼요.」까지 봤고, **메모리 경고가 사라지는지는 보지 못했다** — 이 기기(48GB)는 루프백 주소에서도 경고가 뜨지 않는다.

**음성 확인 묶음.**

- **두 프로필 번갈아: 통과.** 조각 제공자가 이 기기 프로필은 `local/Qwen3-ASR-1.7B`, 원격 먼저 프로필은 `remote/whisper-large-v3-turbo`.
- **원격 먼저에서 서버를 끔: 폴백 통과, 알약은 보지 못함.** 첫 조각이 `local` 로 입력되고 `failed_attempts` 는 첫 조각의 `unavailable`(6ms) 하나뿐, 나머지 조각은 원격을 부르지 않았다. 셸에 화면 기록 권한이 없어 알약 문구는 보지 못했고, 로그에 `recording not started` 는 없다.
- **폴백 모델 올리는 동안·실패 뒤 트레이: 통과.** 올리는 동안 할 일 1개 → 끝나면 준비됨. 망가진 모델 파일이면 발화 `failed` 와 할 일 「STT 모델을 쓸 수 없어요: 모델을 올리지 못했어요」.
- **원격만, 모델 없는 기기의 첫 실행: 통과.** 모델을 올리지 않고 준비됨, 원격으로 입력.
- **모델이 내려간 채 서버를 끔: 통과(알약은 보지 못함).** 첫 조각 `stt_ms` 1137(올리기 800ms 포함), 60초 제한 안.
- **기본 방식 전환: 통과.** 이 기기 → 원격이면 곧바로 `stt model unloaded` 와 전사 worker 종료, 원격 → 이 기기면 1053ms 에 다시 올라간다.
- **`-l ko` 없이 띄운 서버: 증상이 나오지 않았다.** 요청에 `language: ko` 가 실려 서버 로그가 `lang = ko` 였다. `config.md` 「설정 화면: 음성 인식(STT) 방식」의 해당 문장을 「요청의 `language` 를 따르고, 없을 때만 `-l` 을 쓴다」로 고쳤다.
