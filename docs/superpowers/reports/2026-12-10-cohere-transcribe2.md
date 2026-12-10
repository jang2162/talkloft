# 2026-12-10 Cohere Transcribe 2 평가 — transcribe-cpp 0.6.0 과 두 모델

- 결정: [D-84](../../adr/d-84-cohere-transcribe2.md). 3(엔진 판 `=0.6.0`)은 사용자가 확정했고(2026-12-10), 1·2·4(카탈로그)는 제안이다. 사용자 결정으로 [D-47](../../adr/d-47-feature-first-roadmap.md) 순서 7(정확도 작업)을 이 범위로만 다시 열었다. 무음 트랙([D-53](../../adr/d-53-two-track-roadmap.md) 「두 트랙이 부딪히지 않게」): 실제 앱을 띄우지 않았고, 실제 데이터 폴더에는 쓰지 않았다(설정 DB 는 `settings export --db` 로 읽기만, 모델은 임시 `HOME` 에 링크).
- 이 기록에는 사용자 발화 글과 STT 출력을 적지 않는다. 발화는 ID 와 오류 종류로만 적는다([D-83](../../adr/d-83-private-eval-manifest.md)).

## 한 것

1. **엔진 올리기.** `transcribe-cpp`·`transcribe-cpp-sys` 를 `=0.3.1` 에서 `=0.6.0` 으로 올렸다(`transcribe-cpp-types` 0.6.0 이 새로 들어온다). 깨진 API 는 `crates/engine/src/supervisor/worker.rs` 의 `load` 두 곳이다.
    - `Model::capabilities()` 가 `Result` 를 돌려준다. 실패하면 `Failed to read model capabilities` 로 올리기 오류가 된다(ASR 역할이 아닌 모델에서만 실패한다).
    - `ModelOptions` 에 `no_mmap`·`metadata_only` 가 생겼다. `no_mmap: true` 로 0.3.1 처럼 가중치를 메모리에 복사한다. 0.6.0 의 기본값(파일 매핑)은 워커 메모리 계산이 달라지는 동작 변경이라 받지 않았다(D-84 「확인할 것」).
    - 함께 고친 곳: `UPSTREAM.md` 「바꾼 점」·「분기마다 확인」, `stt.rs` 의 덤프 지우기 주석이 가리키는 판(0.6.0 에서도 같은 꼴임을 확인), `notices/cargo-licenses.txt`(`scripts/gen-licenses.sh`), `workspace.md` 「공통 규칙」·구현 안내 규칙 16 과 「구현 중 확인할 것」의 Handy 녹음 구조 줄·`mvp.md` 의존성 표의 판.
2. **회귀 확인.** 0.3.1 빌드를 따로 떠 두고 같은 날 같은 설정으로 Qwen3-ASR-1.7B·whisper-large-v3-turbo 의 `dev` STT 단계(fast, LLM 없음, `--no-cache`)를 전후로 돌렸다. Qwen 은 실시간도 전후로 돌렸다.
3. **평가.** Cohere Transcribe 2(2B)·Nano 를 받아 D-05 조건으로 fast·실시간을 돌렸다. 언어 `ko` 와 자동 감지, 같은 날의 기준(Qwen3-ASR-1.7B, whisper-large-v3-turbo), 옛 Cohere Transcribe(03-2026)를 함께 쟀다.
4. **문서.** D-84(제안), 결정 로그 표, `eval/reports/d84-*.md`(18개), 이 기록.

## 받은 모델 파일

저장소 밖 `~/talkloft-eval-models/` 에 두고 `model_path` 로 썼다. 두 저장소 모두 Q8_0 이 있어 Q8_0 을 받았다. sha256 은 Hugging Face 의 LFS 값, Handy 카탈로그(`fd9136726a43335ddb85d4536212df582c2a6f4a`)의 값과 같다.

| 파일 | 저장소·리비전 | 크기(바이트) | sha256 |
| --- | --- | --- | --- |
| `cohere-transcribe-2.0-Q8_0.gguf` | `handy-computer/cohere-transcribe-2.0-gguf` `c5ee570b152bafdede71a08da15a10526d889209` | 2,352,361,856 | `5541edf296d1c2eac72aa299d653ad750dc1161c8986e1a3df560c3f1507d9ca` |
| `cohere-transcribe-2.0-nano-Q8_0.gguf` | `handy-computer/cohere-transcribe-2.0-nano-gguf` `e964315c3683c5c767418452ccce0819f455ac11` | 527,797,280 | `2afb16bce03e75f2c25aefc3dbc0eaba8734a98a6ddb3bba50147d6b6fcbcd89` |

두 GGUF 의 `stt.cohere_v2.prompt.default_transcript_style` 은 `verbatim` 이다.

## 평가 조건

- 설정: D-05 실행의 `config.snapshot.yaml` 에 있던 `profiles.yaml`·`dictionary.yaml`·`prompts/` 를 그대로 쓰고(지금 앱 설정에는 `document` 프로필이 없어 매니페스트가 읽히지 않는다), `config.yaml` 은 지금 앱 설정을 내보내 `stt`(`mode: local`, `language: ko`, 제공자)와 `llm.chain: []` 만 바꿨다. 사전 용어 5개, 치환 4개다. 한국어 팩의 사전 항목은 모두 이 사전에 이미 있어 합친 사전이 D-05 와 같다.
- 매니페스트는 최상위 체크아웃의 개인 파일을 이 워크트리의 `eval/manifest.yaml`(gitignore)로 복사했다. 오디오는 `~/talkloft-eval-audio`, Silero 는 설치된 앱 번들의 파일(sha256 이 models.md 의 값과 같음)을 `TALKLOFT_SILERO_MODEL` 로 줬다.
- 디버그 빌드 CLI, M5 Pro 48GB, Metal. 실시간 실행은 하나씩 차례로 돌렸고 그동안 다른 빌드·시험을 돌리지 않았다.
- 메모리: 실시간 실행 동안 1초마다 `footprint --pid <워커> -f bytes` 의 `phys_footprint_peak` 를 읽었다. 꼬리 지연은 D-84 「근거」의 방법(`stt_tail_ms` 를 정렬해 0부터 센 `n × p` 번째, 40발화면 21번째·37번째)으로 셌다. `summary.md` 의 「꼬리 지연」 줄은 최근접 순위(20번째·36번째)라 다르다(예: CPU Nano p90 574 대 359 ms). 그 줄이 읽는 `tail_latency_ms` 는 `stt_tail_ms` 보다 0~5 ms 길 뿐이라 차이는 거의 순위 방식에서 온다. 두 방식 모두에서 CPU 의 Nano 가 whisper-small 보다 짧다(p90 574 대 662, 359 대 653 ms).

## 잰 값

표 꼴과 다시 재는 법은 D-84 「근거」에 있다. 여기에는 결정 문서에 없는 값만 더한다.

- 옛 Cohere Transcribe(03-2026)를 0.6.0 으로 돌린 fast 결과는 D-05 와 같다(STT CER 466/1607, 한국어 범주 18.1%, 용어 10/44 / 10/44). 그 계열(`cohere`)에도 회귀가 없다.
- whisper-small 은 fast 32.3%(519/1607), 실시간 32.5%(523/1607)로 실시간이 4편집 많다. 다른 모델은 fast 와 실시간이 같았다. CPU 실시간은 GPU fast 와 견주어 Nano 가 1편집 적고(441/1607), whisper-small 이 30편집 많다(549/1607).
- 조각 처리 비율(조각 STT 시간 / 조각 길이)의 최대: GPU 에서는 모든 모델이 낮고, CPU 로만 돌린 Nano 0.64, whisper-small 0.85 다(1 이하라 실시간을 따라간다).

### 한국어 범주에서 오류가 큰 발화의 종류

정규화(공백·문장 부호 제거) 뒤 정답과 출력을 글자 단위로 맞대어, 바뀐 자리의 글자 종류(한글·라틴·숫자·그 밖)로 나눴다.

| 발화 | 범주 | 2B 편집 / 정답 길이 | 오류 종류 |
| --- | --- | --- | --- |
| doc-004 | document | 15/44 | 정답에서 라틴 문자로 쓴 영어 용어를 한글 음차로 받아씀(12글자). Qwen·Whisper 도 같은 자리에서 틀리지만 적게 틀린다(7·11) |
| fix-003 | self_correction | 9/48 | 숫자를 한글 수사로 받아씀(8글자). Qwen 도 같다 |
| fix-004 | self_correction | 7/42 | 다른 한글 낱말로 받아씀과 말하지 않은 한글 두 글자를 덧붙임 |
| long-002 | long | 6/163 | 다른 한글 낱말로 받아씀 |
| doc-003 | document | 5/44 | 다른 한글 낱말로 받아씀 |
| doc-001 | document | 5/36 | 영어 용어를 한글 음차로 받아씀 |
| short-002, short-003 | short | 3/4, 3/3 | 짧은 발화 전체를 다른 한글 낱말로 받아씀. 자동 감지에서는 같은 발화를 일본어(가타카나)·한자로 받아씀 |

- Nano 도 같은 발화에서 같은 종류로 틀리고, long-001 에서 `ko` 로 정해도 한자를 낸다.
- 자동 감지에서 일본어·한자가 나온 발화: 2B 는 fix-003, long-001, long-002, short-002, short-003, Nano 는 fix-001, long-001, short-002. 2B 의 long-002 는 자동 감지에서 한국어 일부를 영어로도 받아썼다.
- 빠짐(긴 구간이 통째로 없어짐)은 한국어 범주 발화 전체에서 어느 모델·언어 설정에도 없었다(바꿔 쓰지 않고 빠지기만 한 가장 긴 구간이 한 글자).

## 회귀 확인 결과

- whisper-large-v3-turbo: 40발화의 STT 원문이 0.3.1 과 0.6.0 에서 모두 같다(340/1607). 0.6.0 실시간 꼬리 지연 358/434 ms, 워커 정점 1.12 GB(D-46 1.13 GB). 0.3.1 의 Whisper 실시간은 돌리지 않았다.
- Qwen3-ASR-1.7B: fix-004 한 발화만 다르다. 셋째 조각 근처(정규화 전 64글자 중 43번째)의 한글 한 글자가 0.6.0 에서 빠져 편집 수가 8 → 7 이 됐다. 두 판 모두 두 번 돌려 실행마다 같았다. 용어 정확도·덤프 지우기 수는 같다.
    - 진단: 0.3.1 에 인코더 flash attention 을 강제로 켠 실행(`TRANSCRIBE_FORCE_FLASH=1`, 워커가 환경을 물려받음)은 원문과 워커 정점(3.69 GB)이 0.3.1 과 같았다. 0.6.0 의 Qwen 인코더 flash 기본값 변경은 원인이 아니다. 남은 차이는 ggml 갱신(`ggml/` 아래 837개 파일이 다름)과 인코더 conv 단계를 따로 나눠 도는 재구성(`run_subsample`)이고, 둘 중 어느 것인지는 가르지 않았다.
    - 실시간: 꼬리 지연 195/437 → 196/423 ms, 워커 정점 3.69 → 2.63 GB(fast 에서도 3.69 → 2.63 GB). 정점 감소의 원인도 위 둘 중 하나로 본다.
    - D-46 의 3.51 GB 는 같은 0.3.1 이지만 이번 0.3.1 은 3.69 GB 다. 잰 날의 기기 상태·설정 차이로 보고 따로 보지 않았다.
- 용어 프롬프트 꼴: Qwen3-ASR 은 바뀌지 않았다(D-43 「확인할 것」). Whisper 는 `" Glossary: "` 머리가 없어졌다(D-39 「확인할 것」, 지금은 Whisper 에 용어를 넘기지 않아 동작은 같다).

## 검증

| 명령 | 결과 |
| --- | --- |
| `cargo fmt --all --check` | 통과 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 경고 없음 |
| `cargo test --workspace --no-fail-fast` | 통과 2,485, 실패 0, 무시 67(시험 바이너리·doctest 106개) |
| 엔진 실모델 시험 `--test supervisor`(`TALKLOFT_TEST_MODEL` whisper-small, `--include-ignored`) | 15 통과 |
| 엔진 lib 의 ignored 시험(`TALKLOFT_TRANSCRIBE_WORKER_EXE`, whisper-small, 다른 모델은 Nano) | 18 통과, 스트림 시험 4개는 Whisper 라 `not implemented` 로 실패(구현 안내에 적힌 대로) → Nemotron 3.5 ASR Streaming 으로 그 넷만 다시 돌려 4 통과 |
| CLI 실모델 평가 시험 `--test eval_pipeline -- --ignored` | 1 통과 |
| `scripts/gen-licenses.sh --check` | 올리기 전 실패(판이 바뀜) → 다시 만들어 통과. `scripts/tests/check-bundle-notices.sh` 8 통과 |
| `cargo run -p talkloft-app --example export_bindings` 뒤 `bindings.ts` diff | 바뀌지 않음 |

엔진은 `talkloft-app`·`talkloft`(CLI)에만 들어가고 `talkloft-ffi`·`talkloft-host`·릴레이·동기화 서버에는 들어가지 않는다(`cargo tree -i transcribe-cpp-sys`). 그래서 Android 빌드·JVM 시험은 돌리지 않았다.

## 못 한 것

- **`clean` 출력 방식은 재지 못했다.** 지금 코드는 `RunOptions::transcript_style` 을 늘 기본값(모델 파일의 `verbatim`)으로 보낸다. 재려면 제공자나 프로필 STT 칸에 출력 방식 설정 키를 넣고 엔진 요청까지 이어야 한다. 제품 코드라 넣지 않았다.
- LLM 정리까지 붙인 최종 지표(Nano 대 whisper-small, 2B 대 Qwen)는 재지 않았다. 범위가 STT 단계다.
- 영어 정확도는 재지 않았다. 저사양 추천(`low_spec`)은 언어 팩과 상관없이 하나라 영어 팩 사용자에게도 Nano 를 권하게 되는데, 근거는 한국어 `dev` 세트뿐이다(D-84 「대가」·「확인할 것」).
- 저사양 기기(16GB 미만 Apple Silicon, GPU 없는 기기)에서는 재지 않았다. CPU 표는 M5 Pro 의 CPU 다.
- Qwen 회귀의 글자 차이와 정점 감소가 ggml 갱신과 인코더 재구성 중 어느 쪽에서 왔는지 가르지 않았다.
- 0.3.1 의 Whisper 실시간과 Whisper 용어 프롬프트 꼴 변경의 영향(D-39 의 대조)은 재지 않았다.

## 브리프에 없던 판단

- **whisper-small 과 CPU 전용 실행을 더 쟀다.** Nano 를 넣는다면 비길 자리가 저사양 추천(whisper-small)이라, 같은 조건의 whisper-small 값과 GPU 없는 기기를 흉내 낸 `device: cpu` 값 없이는 추천을 쓸 수 없었다. 설정만 바꿨고 제품 코드는 그대로다.
- **0.3.1 에 flash 를 켠 진단 실행을 더했다.** 회귀 차이의 원인 후보를 하나 지우려고 했다.
- **D-84 의 추천은 Nano 를 저사양 추천으로 넣는 것이다.** 브리프의 선택지(넣는다·`recommended`·넣지 않는다) 중 Nano 와 2B 를 나눠 골랐다. 확정 전에는 카탈로그를 바꾸지 않았다.
- **지금 Handy 카탈로그로 카탈로그를 통째로 만들면 안 된다**는 것을 대가에 적었다. 그 커밋의 whisper-large-v3-turbo 리비전·sha256 이 지금과 다르다.
- **결정 로그 표의 상태 설명에 「제안」을 더했다.** 표의 상태 줄(미결 → 검토 중 → 확정)에 없던 상태라 뜻을 한 문장 적었다.
- 워크트리 셋업 훅이 건너뛰어져 `AGENTS.md` 가 없었다. 코디네이터 지시대로 `mise trust && mise install && pnpm install` 을 돌렸다(rustc 1.99.0 = `rust-toolchain.toml`).
