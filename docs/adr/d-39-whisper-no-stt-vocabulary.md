# D-39 Whisper에 STT 용어 목록을 넘기지 않는다

- 상태: 확정 (2026-10-25). [D-04](d-04-handy-reuse.md) 「다른 결정에 주는 영향」의 D-12·D-13 줄(Whisper와 Qwen3-ASR 모두 용어 목록을 STT 엔진 기능으로 처리)을 보완한다. [D-20](d-20-selection-context.md)이 STT 용어 목록에 더하는 선택 텍스트의 용어도 Whisper에는 닿지 않는다. [D-42](d-42-stt-dropped-field-log-level.md)에서 보완(버린 용어의 로그 수준: 조각마다 `debug`, 모델을 올릴 때 `info` 한 번). [D-43](d-43-qwen-vocabulary-echo.md)에서 보완(Qwen3-ASR에는 넘기고 통째로 받아쓴 용어 목록을 지움, 평가 캐시 형식 5). [D-55](d-55-remote-stt-and-stt-chain.md)에서 보완(원격 STT는 용어를 `prompt` 앞에 길이 제한 안에서 싣고 실제로 실은 수를 트레이스에 남김, 제공자마다 `vocabulary: false`로 끔)
- 설계: [docs/guides/design/providers.md](../guides/design/providers.md) 「STT 제공자」, [docs/guides/design/playground.md](../guides/design/playground.md) 「저장소 변경 (D-10 확장)」, [docs/guides/design/evaluation.md](../guides/design/evaluation.md) 「채점 도구」

## 결정

- 모델 계열이 Whisper(transcribe.cpp가 보고하는 계열 이름 `whisper`)면 사전의 용어 목록(`vocabulary`)을 STT에 넘기지 않는다. `TranscribeCppStt`가 이 모델은 용어를 받지 않는다고 알리고, `SttChain`이 [제공자 설계](../guides/design/providers.md) 「STT 제공자」의 규칙(기능이 없는 모델이면 해당 필드를 버린다)대로 요청에서 뺀다(조각마다 경고 한 줄, 용어 내용은 남기지 않는다).
- 앞 조각 텍스트를 넘기는 문맥 프롬프트(`context_prompt`)는 Whisper에도 그대로 넘긴다.
- 용어 목록의 STT 밖 쓰임은 그대로다: 정리 프롬프트의 `<CUSTOM_VOCABULARY>`, 출력 검사의 영어 용어 보존([D-12](d-12-cleanup-prompt.md)).
- Whisper가 아닌 STT(Qwen3-ASR, 2단계의 원격 제공자)에는 지금처럼 넘긴다.
- 사용자 설정은 바꾸지 않는다. `stt.use_vocabulary`와 사전의 용어 목록은 설정 그대로 두고, 모델이 받지 않는 것은 코드가 모델 능력으로 다룬다(구현 안내 규칙 6).
- 기록은 STT에 실제로 실은 것을 남긴다.
    - 트레이스 `stt_params_json`의 `vocabulary_len`·`vocabulary_hash`는 모델·출처와 같이 마지막으로 성공한 조각의 제공자에게 실제로 실은 용어 목록이다. 싣지 않았으면 용어 목록이 빈 때(`stt.use_vocabulary: false`)와 같은 값(길이 0, 빈 목록의 해시)이다. 성공한 조각이 없으면 싣지 않은 것으로 남는다.
    - 평가 STT 캐시 키는 설정의 용어 목록을 그대로 담는다. 키는 모델을 올리기 전에 만들어 모델 계열을 모르기 때문이다. Whisper에서는 키가 필요 이상으로 갈릴 뿐 틀린 적중은 없다. 엔진 판이 같아 키만으로는 용어를 넘기던 빌드의 전사가 그대로 적중하므로 캐시 형식 판을 4로 올린다.

## 근거

- 받아쓰기 결과에 말하지 않은 `Glossary`가 나왔다(발화 기록 45건 중 8건). STT 원문 단계에서 나왔다.
- 출처는 transcribe.cpp의 Whisper 프롬프트다. `transcribe-cpp-sys` 0.3.1 `src/arch/whisper/model.cpp`의 `whisper_generic_prompt_ids`가 `RunOptions::vocabulary`를 ` Glossary: React, useEffect, Kubernetes, talkloft` 꼴(머리 `" Glossary: "`, 구분자 `", "`)로 만들어 Whisper의 `<|startofprev|>` 자리에 문맥 앞에 넣는다. 같은 크레이트 `src/arch/whisper/capabilities.cpp`가 Whisper의 `VOCABULARY` 기능을 켠다. 진단 때 본 0.4.1도 같은 꼴이다.
- 대조 실험에서 용어를 넘기면 `Glossary`가 나오고, 한국어 발화가 다른 언어(중국어·러시아어·엉뚱한 영어)로 깨지고, 같은 음성이 실행마다 다르게 나왔다. 용어를 비우거나 `stt.use_vocabulary: false`로 끄면 셋 다 없었다.

    | 조건 | `Glossary` 포함 (fast / realtime) | 한국어 발화 깨짐 (fast / realtime) | 실행마다 바뀐 항목 (fast / realtime) |
    | --- | --- | --- | --- |
    | 용어 4개를 넘김 | 6/72 / 7/72 | 20/60 / 20/60 | 6/24 / 6/24 |
    | 용어 비움 | 0/72 / 0/72 | 0/60 / 0/60 | 0/24 / 0/24 |
    | `stt.use_vocabulary: false` | 0/72 / 0/72 | 0/60 / 0/60 | 0/24 / 0/24 |
    | 용어 4개, 이 결정의 빌드 | 0/72 / 0/72 | 0/60 / 0/60 | 0/24 / 0/24 |

    - 다시 재는 법: 합성 음성(TTS) 24클립(그중 4개는 무음에 가깝다)의 매니페스트로, 모델 `whisper-large-v3-turbo` Q8_0, `llm.chain`을 비운 설정 폴더를 조건마다 만들어 `talkloft eval --manifest <매니페스트> --audio-dir <음성 폴더> --config-dir <설정 폴더> --no-cache`를 fast와 `--realtime`으로 3회씩 돌린다. 번들 밖 CLI면 `TALKLOFT_SILERO_MODEL`을 준다.
    - 세는 법: 칸의 분모는 항목 수 × 3회다. `Glossary` 포함은 STT 원문에 `glossary`(대소문자 무시)가 든 항목, 깨짐은 무음이 아닌 항목 중 정규화 CER(공백·문장 부호를 빼고 `React`·`Kubernetes`·`Hook`을 한글 음차로 맞춘 뒤)이 0.5 이상인 항목, 실행마다 바뀐 항목은 같은 모드 3회에서 STT 원문이 하나라도 다른 항목(분모는 항목 수)이다.
    - 이 결정의 빌드에서 용어 4개 설정의 STT 원문은 용어를 비운 조건과 항목마다 같았다(fast·realtime 각 72항목).
    - 합성 음성이다. 사람 목소리(D-14 평가 세트)에서는 수치가 다를 수 있다(아래 「확인할 것」).
- 용어를 넘기면 `React Hook`·`Kubernetes` 철자가 맞게 나오는 이득이 있었다. 같은 일을 STT 뒤의 사전 치환 규칙이 이미 한다(기본 사전의 `리액트`→`React`, `쿠버(네티스|네티즈)`→`Kubernetes` 등).
- [MVP 설계](../guides/plan/mvp.md) 「용어 처리」는 STT 용어 힌트를 평가에서 효과가 확인될 때만 적용한다고 정했다. Whisper에서는 해가 확인됐다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| `Glossary:` 없이 `WhisperRunOptions.initial_prompt`로 용어를 원문으로 넣는다 | 같은 `<|startofprev|>` 자리라 용어 자체가 받아쓰기에 새어 나올 수 있다. 엔진이 일반 `vocabulary`·`prompt`와 Whisper 확장의 프롬프트를 함께 받지 않아(`model.cpp`의 「generic vocabulary/prompt cannot be combined with the whisper extension」 오류) 문맥 프롬프트와 같이 쓸 수 없다 |
| 짧은 조각에만 용어를 뺀다 | 짧은 조각에서 더 자주 나오는지, 어디까지가 짧은지의 임계값 근거가 없다 |
| STT 출력에서 `Glossary`를 지운다 | 증상만 가린다. 한국어 발화 깨짐(20/60)과 실행마다 바뀌는 결과는 그대로다 |
| transcribe-cpp 판을 올린다 | 0.4.1도 같은 프롬프트 꼴이다 |

## 대가

- Whisper 출력의 영어 철자는 STT가 아니라 사전 치환 규칙과 LLM 정리에 기댄다. 치환 규칙이 없는 용어는 Whisper가 낸 음차·철자 그대로 정리로 간다.
- D-20의 선택 텍스트 용어는 Whisper STT를 돕지 않는다. 정리 프롬프트의 `<SELECTED_TEXT>`로만 쓰인다.
- 용어 목록이 있는 동안 Whisper 받아쓰기는 조각마다 경고 한 줄(`provider ignores vocabulary; dropped`)을 남긴다.
- 모델 카탈로그의 `capabilities.vocabulary`는 엔진 기능 그대로라 Whisper 모델도 참이다. 이것을 화면에 「용어 힌트 지원」으로 보일 때는 이 결정을 따라 Whisper를 빼야 한다.

## 확인할 것

- 사람 목소리(D-14 평가 세트)로 같은 대조를 다시 본다: `Glossary`가 나오지 않는지, 한국어 발화가 깨지지 않는지, 용어 철자가 치환 규칙과 정리로 메워지는지.
- Qwen3-ASR에도 용어 목록이 해가 없는지 같은 대조로 본다. transcribe.cpp는 계열마다 용어를 다른 꼴로 싣는다.
- transcribe-cpp 판을 올릴 때 Whisper 용어 프롬프트(`whisper_generic_prompt_ids`)의 꼴이 바뀌었는지 본다. 바뀌었으면 이 결정을 다시 잰다.
- 시험이 보증하는 것: Whisper 계열이면 용어 능력이 거짓이고 엔진 요청에 용어가 실리지 않는 것, 다른 계열은 실리는 것(`talkloft-engine`의 `stt` 단위 시험), 실제 Whisper 모델의 능력(`crates/engine/tests/supervisor.rs`, 모델이 있을 때만 돈다), 체인 결과와 트레이스가 실제로 실은 용어를 남기는 것(`talkloft-core`의 체인·세션·트레이스 시험).
