# D-84 Cohere Transcribe 2: Nano 를 저사양 추천으로, 2B 는 넣지 않고, transcribe-cpp 는 0.6.0

- 상태: 항목마다 다르다. **3(`transcribe-cpp`·`transcribe-cpp-sys` `=0.6.0` 고정)은 확정 (2026-12-10, 사용자 결정)**이다. [D-04](d-04-handy-reuse.md)의 `transcribe-cpp` 고정 판(0.3.1)과 [D-21](d-21-workspace.md) 설계(workspace.md 「공통 규칙」, 구현 안내 규칙 16)의 `=0.3.1` 고정을 보완한다. 두 결정 가운데 엔진 판만 이 항목으로 대체하고 나머지는 그대로다. 3 으로 [D-05](d-05-stt-model.md)·[D-44](d-44-stt-default-qwen3-asr.md) 「확인할 것」의 「transcribe-cpp를 올릴 때 이 비교를 다시 잰다」를 채운다(아래 「근거」의 회귀 확인). **1(Nano 를 카탈로그에 넣고 저사양 추천을 옮김)·2(2B 는 넣지 않음)·4(기본 STT 는 그대로)는 제안 (2026-12-10)**이다. 사용자가 확정하기 전에는 카탈로그(`crates/engine/catalog/catalog.json`)와 기본 STT(`stt.default`)를 바꾸지 않는다. 1·2 가 확정되면 D-44 의 저사양 추천(whisper-small)을 보완한다. [D-47](d-47-feature-first-roadmap.md) 순서 7(정확도 작업)을 이 범위로만 다시 연 사용자 결정으로 쟀다.
- 설계: [docs/guides/design/models.md](../guides/design/models.md) 「카탈로그」, [docs/guides/design/onboarding.md](../guides/design/onboarding.md) 「STT 모델 추천」, [docs/guides/design/workspace.md](../guides/design/workspace.md) 「공통 규칙」
- 판단 기록: [2026-12-10 Cohere Transcribe 2 평가](../superpowers/reports/2026-12-10-cohere-transcribe2.md)

Cohere 가 `cohere-transcribe-2.0`(2.1B)과 `cohere-transcribe-2.0-nano`(456M)를 Apache 2.0 오픈 웨이트로 냈다. 한국어를 포함한 14개 언어를 받고 언어 자동 감지가 있다. 용어 목록(`vocabulary`)·문맥 프롬프트는 받지 않는다. 출력 방식은 `verbatim`(말한 그대로, 두 모델 파일의 기본값)과 `clean` 둘이다. transcribe.cpp 는 0.6.0(`src/arch/cohere_v2/`)부터 이 계열을 올린다. 그래서 엔진을 0.3.1 에서 0.6.0 으로 올렸고, 올리기 전후의 회귀와 두 모델을 D-05 와 같은 조건으로 쟀다.

## 결정과 제안

3 은 확정, 1·2·4 는 제안이다(위 「상태」).

1. (제안) **Cohere Transcribe 2 Nano 를 카탈로그에 넣고, 저사양 추천(`recommended: low_spec`)을 whisper-small 에서 Nano 로 옮긴다.** whisper-small 은 카탈로그에 남기고 `recommended` 를 비운다. 기본 양자화는 다른 모델처럼 `Q8_0` 이다. 첫 실행 안내의 저사양 추천(D-46 최소 사양 미만)이 Nano 가 된다. 이미 저장된 설정은 바꾸지 않는다([D-27](d-27-settings-store.md)).
2. (제안) **Cohere Transcribe 2(2B)는 카탈로그에 넣지 않는다.** 카탈로그 밖 모델 파일(`model_path`, [D-22](d-22-models.md))로는 쓸 수 있다.
3. (확정, 2026-12-10) **`transcribe-cpp`·`transcribe-cpp-sys` 는 `=0.6.0` 으로 고정한다.** 모델 파일은 0.3.1 처럼 메모리에 복사해 올린다(`ModelOptions::no_mmap: true`). 0.6.0 의 기본값인 파일 매핑으로 바꾸는 것은 이 결정에 넣지 않는다.
4. (제안) 기본 STT 는 그대로 Qwen3-ASR-1.7B 다(D-44).

## 근거

평가 세트 `dev` 40발화, 맥북 내장 마이크([D-15](d-15-microphone.md)), LLM 없음, 사전 용어는 앱 기본대로 켰다(Qwen3-ASR 은 [D-43](d-43-qwen-vocabulary-echo.md)대로 받고, Whisper 는 [D-39](d-39-whisper-no-stt-vocabulary.md)로, Cohere 는 용어 기능이 없어 체인이 버린다). STT 언어는 `ko`, VAD 는 Silero(`pause_ms` 400, `max_chunk_ms` 12000), 엔진은 0.6.0, M5 Pro 48GB 의 GPU(Metal)다. 모든 실행이 40발화를 STT 실패 없이 받아썼다.

| 모델 | 크기(Q8_0) | STT CER | 한국어 범주 CER | 용어 범주 CER | 용어 정확도(STT / 치환 뒤) | STT 꼬리 지연 p50 / p90 | STT 워커 정점 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Qwen3-ASR-1.7B (기본) | 2.19 GB | **23.2%** | 6.6% | **45.5%** | **11/44 / 13/44** | 196 / 423 ms | 2.63 GB |
| whisper-large-v3-turbo | 886 MB | **21.2%** | **1.8%** | 47.1% | 10/44 / 11/44 | 358 / 434 ms | 1.12 GB |
| Cohere Transcribe 2 | 2.35 GB | 24.1% | 7.6% | 46.4% | **11/44 / 13/44** | 111 / 196 ms | 2.59 GB |
| Cohere Transcribe 2 Nano | 528 MB | 27.5% | 9.6% | 51.6% | 5/44 / 7/44 | **53 / 85 ms** | 0.74 GB |
| whisper-small (지금의 저사양) | 270 MB | 32.3% | 14.8% | 55.8% | 7/44 / 8/44 | 146 / 215 ms | **0.53 GB** |
| Cohere Transcribe 03-2026 (참고, D-05) | 2.41 GB | 29.0% | 18.1% | 43.6% | 10/44 / 10/44 | 재지 않음 | 재지 않음 |

저사양 기기에는 GPU 를 쓰지 못하는 기기도 있어 두 저사양 후보를 CPU 로만(`device: cpu`) 다시 쟀다.

| 모델 (CPU) | STT CER | 한국어 범주 CER | 용어 범주 CER | 용어 정확도(STT / 치환 뒤) | STT 꼬리 지연 p50 / p90 | 조각 처리 비율 최대 | STT 워커 정점 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Cohere Transcribe 2 Nano | **27.4%** | **9.6%** | **51.5%** | 5/44 / 7/44 | **118 / 574 ms** | **0.64** | 0.66 GB |
| whisper-small | 34.2% | 16.8% | 57.4% | **7/44 / 8/44** | 575 / 662 ms | 0.85 | **0.44 GB** |

- **Nano 는 whisper-small 보다 STT CER 이 4.8%p(GPU)·6.8%p(CPU), 한국어 범주 CER 이 5.2%p·7.2%p 낮고, 꼬리 지연도 짧다.** 대신 파일이 두 배(528 대 270 MB)이고 워커 정점이 0.2 GB 크며, STT 단계 용어는 2개 덜 맞힌다(치환 뒤 1개). 저사양 추천은 정확도와 지연이 먼저라고 본다. D-46 최소 사양 미만 기기에서도 0.7 GB 남짓은 다른 앱과 함께 쓸 여유 안이다.
- **Cohere Transcribe 2 는 Qwen3-ASR-1.7B 와 거의 같은 정확도지만 앞서는 정확도 지표가 없다.** STT CER +0.9%p, 한국어 범주 +1.0%p, 용어 범주 +0.9%p, 용어 정확도는 같다. 용어 목록을 받지 않고도 Qwen 과 같은 용어를 맞힌 것은 눈여겨볼 점이다. 크기와 메모리는 같은 급이다. 꼬리 지연은 짧지만(p90 196 대 423 ms) 두 모델 모두 목표(p90 2초 이하)를 넉넉히 지키고, 사용자가 기다리는 시간은 LLM 정리(p90 1.3초, D-06·D-07)가 대부분이다. 기본을 바꾸거나 같은 급의 두 번째 선택지를 더할 근거가 되지 않는다.
- 옛 Cohere Transcribe(03-2026)의 한국어 범주 CER 18.1% 는 새 판에서 7.6% 로 줄었다. D-05 가 이 계열을 뺀 가장 큰 까닭이 풀렸다.
- 정답의 기울기: 정답(`verbatim`)의 초안이 whisper-large-v3-turbo 결과였다(D-05 「근거」). 한국어 범주에서 whisper-large-v3-turbo 가 유난히 낮은 것은 이 기울기가 섞인 값이다. 다른 모델끼리의 비교에는 같은 기울기가 걸린다.

**언어 자동 감지(`stt.language: null`):**

| 모델 | STT CER | 한국어 범주 CER | 용어 범주 CER | 용어 정확도(STT / 치환 뒤) |
| --- | --- | --- | --- | --- |
| Cohere Transcribe 2, `ko` | 24.1% | 7.6% | 46.4% | 11/44 / 13/44 |
| Cohere Transcribe 2, 자동 감지 | 24.4% | 8.0% | 46.4% | 10/44 / 12/44 |
| Nano, `ko` | 27.5% | 9.6% | 51.6% | 5/44 / 7/44 |
| Nano, 자동 감지 | 26.8% | 9.3% | 50.3% | 6/44 / 8/44 |

- 합계는 비슷하지만 자동 감지에서는 짧은 발화와 일부 긴 발화를 일본어(히라가나·가타카나)나 한자로 받아쓴 발화가 생긴다(2B: fix-003, long-001, long-002, short-002, short-003. Nano: fix-001, long-001, short-002). `ko` 로 정하면 2B 는 그런 발화가 없고 Nano 는 long-001 에 한자가 남는다. 한국어 팩의 기본은 `ko` 라(D-76, D-80) 기본 설정에서는 걸리지 않는다.

**출력 방식(`verbatim`/`clean`):** `verbatim`(모델 파일의 기본)만 쟀다. `clean` 은 지금 코드로 고를 길이 없다. 엔진 요청의 `RunOptions::transcript_style` 을 채우는 설정 키(제공자나 프로필의 STT 칸)를 새로 넣어야 한다.

**엔진 0.6.0 회귀:** 같은 날, 같은 설정으로 0.3.1 과 0.6.0 을 견줬다(fast 는 두 번씩 돌려 실행마다 같았다).

| 모델 | 판 | STT CER | 한국어 범주 CER | 용어 범주 CER | 용어 정확도 | 꼬리 지연 p50 / p90 | 워커 정점 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Qwen3-ASR-1.7B | 0.3.1 | 374/1607 (23.3%) | 6.7% | 45.5% | 11/44 / 13/44 | 195 / 437 ms | 3.69 GB |
| Qwen3-ASR-1.7B | 0.6.0 | 373/1607 (23.2%) | 6.6% | 45.5% | 11/44 / 13/44 | 196 / 423 ms | 2.63 GB |
| whisper-large-v3-turbo | 0.3.1 | 340/1607 (21.2%) | 1.8% | 47.1% | 10/44 / 11/44 | 재지 않음 | 재지 않음 |
| whisper-large-v3-turbo | 0.6.0 | 340/1607 (21.2%) | 1.8% | 47.1% | 10/44 / 11/44 | 358 / 434 ms | 1.12 GB |

- Whisper 는 40발화의 STT 원문이 모두 같다. Qwen 은 fix-004 한 발화에서 한글 한 글자가 빠져 편집 수가 8 에서 7 이 됐고 나머지 39발화는 같다. 0.3.1 의 값은 D-05·D-43 의 측정과도 같다.
- 0.6.0 에서 바뀐 것: ggml 갱신, Qwen3-ASR 인코더의 conv 단계를 따로 나눠 도는 것(`run_subsample`), 인코더 flash attention 켜기. 0.3.1 에 인코더 flash 를 켠 실행(`TRANSCRIBE_FORCE_FLASH=1`)은 원문·정점이 0.3.1 과 같았으므로 flash 는 원인이 아니다. 글자 차이와 Qwen 워커 정점 1.06 GB 감소는 나머지 둘에서 온다고 본다(어느 쪽인지는 가르지 않았다). Whisper 의 정점은 D-46(1.13 GB)과 같다.
- 용어를 싣는 꼴: Qwen3-ASR 은 그대로다(`qwen3_asr/model.cpp` 의 `encode_system_context` 가 `{ "", " ", "" }`, D-43 의 지우기 기준 그대로). Whisper 는 머리 `" Glossary: "` 가 `" "` 로 바뀌었다(`whisper/model.cpp`). 지금은 Whisper 에 용어를 넘기지 않으므로(D-39) 동작은 같다.

다시 재는 법:

- 설정: `talkloft settings export --output <폴더>`(실제 설정 DB 는 `--db` 로 읽기 전용, `--data-dir` 은 임시 폴더)로 몫 파일을 만들고, `config.yaml` 의 `stt` 를 `mode: local`, `language: ko`(자동 감지는 `null`, `ai_coding` 프로필의 `stt.language` 도 지운다)로, `llm.chain` 과 프로필의 `llm.chain` 을 `[]` 로 둔다. 카탈로그 밖 모델은 `stt.providers.<ID>` 에 `model_path` 로, CPU 는 `device: cpu` 로 넣는다. 받은 파일은 `handy-computer/<모델>-gguf` 의 Q8_0 이다(2B 리비전 `c5ee570b152bafdede71a08da15a10526d889209`, sha256 `5541edf296d1c2eac72aa299d653ad750dc1161c8986e1a3df560c3f1507d9ca`, 2,352,361,856 바이트. Nano 리비전 `e964315c3683c5c767418452ccce0819f455ac11`, sha256 `2afb16bce03e75f2c25aefc3dbc0eaba8734a98a6ddb3bba50147d6b6fcbcd89`, 527,797,280 바이트).
- 실행: 실제 데이터 폴더를 건드리지 않게 `HOME` 을 임시 폴더로 두고(eval/README.md 「실행」) `talkloft eval --config-dir <폴더> --stt <제공자 ID> --no-cache --run-id <이름>`(fast), 같은 인자에 `--realtime`(꼬리 지연·메모리). 번들 밖 CLI 라 `TALKLOFT_SILERO_MODEL` 을 준다.
- 표의 STT CER·용어 정확도는 fast 실행 `items.jsonl` 의 `metrics.stt_cer`·`term_accuracy.stt`·`term_accuracy.replaced` 를 발화마다 더한 것이다(`summary.md` 「지표」와 같다). CPU 표는 실시간 실행의 값이다. GPU fast 와 견주면 Nano 는 CPU 가 1편집 적고(441 대 442/1607), whisper-small 은 CPU 가 30편집 많다(549 대 519/1607). 범주별 CER 과 꼬리 지연은 D-05 「근거」의 방법(한국어 범주 = `messenger`·`document`·`loanword`·`self_correction`·`short`·`long`, 꼬리 지연은 `run.stt.stt_tail_ms` 를 정렬해 `n × p` 번째를 0부터 세고 내림해 읽는다. 40발화면 p50 은 21번째, p90 은 37번째)이다. `summary.md` 의 「꼬리 지연」 줄은 발화 꼬리 지연 `tail_latency_ms` 를 최근접 순위(`ceil(p × n)` 번째, 40발화면 20번째·36번째)로 읽어 이 표와 다르다(예: Qwen 0.6.0 p90 423 대 395 ms, CPU Nano p90 574 대 359 ms). 차이는 거의 순위 방식에서 온다. LLM 체인이 비어 있어 `tail_latency_ms` 는 `stt_tail_ms` 보다 0~5 ms 길 뿐이다. 조각 처리 비율은 실시간 실행 조각의 `stt_ms / (end_ms − start_ms)` 다.
- STT 워커 정점은 실시간 실행 동안 1초마다 `footprint --pid <워커> -f bytes` 의 `phys_footprint_peak` 를 읽은 최댓값이다(D-46 과 같은 값, 디버그 빌드).
- 이 결정에 쓴 요약은 [`eval/reports/`](../../eval/reports/) 의 `d84-*.md` 다.

## 고르지 않은 것

| 길 | 고르지 않은 까닭 |
| --- | --- |
| Cohere Transcribe 2 를 기본으로 | 정확도 지표가 모두 Qwen3-ASR-1.7B 보다 조금 높다. 용어 목록을 받지 않아 D-43 의 STT 용어 이득이 LLM 정리 뒤에 어떻게 남는지(D-44 의 근거) 재지 않았다 |
| Cohere Transcribe 2 를 고를 수 있는 선택지로(추천 없음) | Qwen3-ASR-1.7B 와 같은 크기·같은 정확도라 사용자가 얻는 것이 짧은 STT 지연뿐이다. 카탈로그 항목마다 생성기·시험·안내를 지켜야 한다 |
| Nano 를 넣되 추천은 비움 | 첫 실행 안내는 저사양 기기에 `low_spec` 을 추천한다. 추천을 whisper-small 에 두면 정확도·지연이 모두 나은 모델을 두고 덜 나은 모델을 권한다 |
| whisper-small 을 카탈로그에서 뺌 | 이미 받은 사용자가 있다. 가장 작은 파일(270 MB)과 메모리(0.44 GB)가 필요한 기기에 남긴다 |
| 엔진을 0.3.1 에 둠 | Cohere Transcribe 2 를 올릴 수 없다. 0.6.0 은 기존 두 모델에서 회귀가 없고 Qwen 워커 메모리가 1 GB 준다 |
| 0.6.0 의 기본(모델 파일 매핑)을 함께 받음 | 워커 메모리 계산(D-46 의 근거)이 바뀌는 동작 변경이다. 엔진 판 올리기와 따로 재고 정한다 |

## 대가

- 저사양 추천의 파일이 270 MB 에서 528 MB 로, 워커 정점이 0.53 GB 에서 0.74 GB(CPU 0.44 → 0.66 GB)로 는다. STT 단계 용어 정확도는 7/44 에서 5/44 로 준다(치환 뒤 8 → 7).
- Nano 는 용어 목록을 받지 않는다. 사전 용어는 치환 규칙과 LLM 정리만 맡는다(Whisper 와 같은 처지, D-39).
- Nano 를 카탈로그에 넣으려면 생성기(`crates/engine/catalog/generate.py`)를 고쳐야 한다. 지금 Handy 카탈로그(`fd9136726a43335ddb85d4536212df582c2a6f4a`)는 형식이 바뀌었고(`files` 가 양자화를 키로 한 사전, 크기 칸 `size`), 그 커밋의 whisper-large-v3-turbo 항목은 리비전·sha256 이 지금 카탈로그와 다르다. 카탈로그를 통째로 새 커밋으로 만들면 whisper-large-v3-turbo 를 받아 둔 사용자가 다시 받아야 하므로, Nano 항목만 새 카탈로그에서 가져와야 한다. Nano 의 리비전·sha256 은 위 「다시 재는 법」의 값과 같다. 계열 `cohere_v2` 의 기능은 용어·문맥 프롬프트 모두 거짓이다.
- 언어를 자동 감지로 둔 사용자는 짧은 발화가 일본어·한자로 받아써지는 일을 겪을 수 있다.
- 엔진 0.6.0 에서 Qwen3-ASR 의 출력이 0.3.1 과 한 발화에서 한 글자 다르다. 평가 STT 캐시는 엔진 판이 키에 들어 있어 다시 전사한다.
- 저사양 추천은 언어 팩과 상관없이 하나다. `low_spec` 은 카탈로그의 전역 값이고(`model_setup::low_spec_model`), 언어 팩의 `stt.recommended_models` 는 안내로만 보인다(D-76). 근거는 한국어 `dev` 세트뿐이라 영어 팩 사용자에게 추천하는 Nano 의 영어 정확도는 재지 않았다. Cohere Transcribe 2 는 14개 언어만 받으므로, 그 밖의 언어 팩이 기여되면 그 팩 사용자에게 받아쓰지 못하는 모델을 추천한다.
- 측정은 M5 Pro 한 대다. 저사양 기기(16GB 미만, GPU 없는 기기)의 실제 지연은 재지 않았다.

## 확인할 것

- 1·2 가 확정된 뒤 구현: 생성기와 카탈로그(Nano 항목, `recommended` 옮기기), 시험 `recommended_follows_d44`(`talkloft-engine`) 갱신, `models.md` 「카탈로그」 표, `onboarding.md` 「STT 모델 추천」의 저사양 줄.
- LLM 정리까지 붙인 최종 지표를 Nano 와 whisper-small 로 견준다(STT 캐시를 다시 쓰므로 LLM 만 돌린다). 저사양 기기는 API LLM 이나 LLM 없이 쓰는 경우가 많다(D-46).
- 저사양 기기(8GB Apple Silicon 등)에서 Nano 의 꼬리 지연과 메모리.
- 영어 평가 세트(`packs/en/eval`)로 Nano 와 whisper-small 을 같은 조건으로 견준다. Nano 가 영어에서 뒤지면 저사양 추천을 언어 팩별로 나누는 길을 함께 본다. Cohere 가 받지 않는 언어의 팩이 기여될 때도 같은 길이 필요하다.
- `clean` 출력 방식: 설정 키를 넣는다면 `verbatim` 과 같은 조건으로 재 본다. 필러를 덜 받아쓰면 LLM 없이 쓰는 경우(`raw`)에 도움이 될 수 있다.
- 모델 파일 매핑(0.6.0 기본값)으로 바꿀지: 워커 정점·첫 올리기 시간을 재고 따로 정한다.
- D-39 「확인할 것」: Whisper 의 용어 프롬프트 꼴이 바뀌었다(`" Glossary: "` → `" "`). Whisper 에 용어를 다시 넘길지는 D-39 의 대조를 다시 재야 정할 수 있다(이번 범위 밖).
