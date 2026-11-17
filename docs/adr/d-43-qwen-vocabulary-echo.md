# D-43 Qwen3-ASR에는 STT 용어 목록을 넘기고 통째로 받아쓴 목록을 지운다

- 상태: 확정 (2026-10-31). [D-39](d-39-whisper-no-stt-vocabulary.md) 「확인할 것」의 Qwen3-ASR 항목을 사람 목소리(D-14 평가 세트)로 확인한 결정이다. D-39 「결정」의 「Whisper가 아닌 STT(Qwen3-ASR…)에는 지금처럼 넘긴다」를 보완하고, 평가 STT 캐시 형식을 5로 올린다. [D-65](d-65-vocabulary-echo-with-selection-terms.md)에서 보완(맨 앞의 선택 용어 자리와 쉼표 구분자도 덤프로 봄).
- 설계: [docs/guides/design/providers.md](../guides/design/providers.md) 「STT 제공자」, [docs/guides/design/playground.md](../guides/design/playground.md) 「저장소 변경 (D-10 확장)」, [docs/guides/design/evaluation.md](../guides/design/evaluation.md) 「채점 도구」

## 결정

- Qwen3-ASR(transcribe.cpp가 보고하는 계열 이름 `qwen3_asr`)에는 사전의 용어 목록(`vocabulary`)을 지금처럼 STT에 넘긴다.
- `TranscribeCppStt`가 조각마다 받아쓴 텍스트가 그 요청에 실은 용어 목록을 엔진이 실은 꼴 그대로 맨 앞에 담고 있으면 그 부분을 지운다.
    - 조건: 그 요청에 실은 용어(빈 용어는 세지 않는다)가 3개 이상일 때만 지운다. 2개 이하면 덤프가 나와도 지우지 않는다.
        - 3은 측정값이 아니라 판단값이다. 용어가 한두 개인 사전에서는 사용자가 그 용어로 말을 시작하는 정상 발화와 덤프를 텍스트만으로 가를 수 없다. 예를 들어 사전이 `React` 하나면 「React로 시작하는 모든 조각」에서 그 낱말이 지워지고, `React.` 한 마디는 빈 조각이 된다. 측정된 덤프는 용어 5개였으므로 이 조건으로 측정 범위를 잃지 않는다.
    - 엔진이 실은 꼴: 빈 용어를 뺀 용어를 순서대로 공백 하나로 이은 문자열이다(아래 「근거」).
    - 같다고 보는 범위: 용어의 순서·철자·대소문자가 같아야 한다. 허용하는 변형은 앞 공백과 낱말 사이 공백의 개수·종류뿐이다. 덤프 바로 뒤는 텍스트 끝·공백·문장 부호(`.` `,` `!` `?` `。` `、`)여야 하고, 뒤따르는 공백·문장 부호도 함께 지운다.
    - 지우지 않는 것: 일부 용어만 나온 것, 쉼표로 이은 것, 대소문자나 순서가 다른 것, 마지막 용어에 말이 붙은 것(`Tauri앱`), 텍스트 가운데에 나온 것. 이 범위는 `talkloft-engine`의 단위 시험이 못 박는다(아래 「확인할 것」).
    - 지운 뒤 남은 것이 없으면 그 조각은 빈 결과다.
    - 다른 계열은 보지 않는다. Whisper는 용어를 받지 않고(D-39), 다른 계열은 용어를 다른 꼴로 싣는다.
- 지운 텍스트가 그 조각의 결과다. 다음 조각의 문맥 프롬프트와 트레이스의 조각 텍스트도 지운 뒤의 것이다.
- 지웠다는 사실은 분류만 남긴다. 용어·텍스트는 남기지 않는다.
    - 트레이스 `stt_params_json`의 `vocabulary_echo_chunks`: 이 발화에서 덤프를 지운 조각 수.
    - 로그: 지운 조각마다 `debug` 한 줄(`removed the vocabulary the model echoed`, 모델 ID와 용어 개수). 조각마다 생길 수 있는 줄이라 [D-42](d-42-stt-dropped-field-log-level.md)의 규칙대로 `debug`다.
- 사용자 설정은 바꾸지 않는다(구현 안내 규칙 6).
- 평가 STT 캐시 형식을 5로 올린다. 엔진 판과 키(설정의 용어 목록을 담는다)가 같아 키만으로는 덤프를 지우지 않던 빌드의 전사가 그대로 적중하기 때문이다. 캐시 항목에는 `vocabulary_echo_chunks`도 넣는다.

## 근거

- 출처는 transcribe.cpp의 Qwen3-ASR 프롬프트다. `transcribe-cpp-sys` 0.3.1 `src/arch/qwen3_asr/model.cpp`의 `encode_system_context`가 `RunOptions::vocabulary`를 머리·꼬리 없이 공백 하나(`" "`)로 이어(`fit_terms_and_context`에 `{ "", " ", "" }`) 시스템 메시지(`<|im_start|>system`)에 넣고, 문맥 프롬프트는 그 뒤에 공백 하나를 두고 붙인다. 같은 파일의 주석은 이 꼴이 `", "`보다 「사전 전체를 출력에 쏟는 일」이 적었다고 적는다. 그 일이 남아 있다는 뜻이다. 빈 용어는 `src/transcribe-prompting.cpp`의 `terms`가 뺀다. 같은 크레이트 `src/arch/qwen3_asr/capabilities.cpp`가 `VOCABULARY`·`CONTEXT_PROMPT` 기능을 켠다.
- 같은 크레이트의 `cohere`(`src/arch/cohere/capabilities.cpp`)와 `parakeet`(`src/arch/parakeet/capabilities.cpp`, nemotron-3.5-asr-streaming 포함) 계열은 `VOCABULARY`를 켜지 않고, 모델 파일의 기능 키(`src/transcribe-meta.cpp`의 `read_capability_kv`)도 이 기능을 다루지 않는다. 엔진이 용어 기능 없음으로 알리므로 체인이 넘기지 않는다(엔진도 받은 용어를 버린다). 이 결정의 덤프 지우기가 닿지 않는다.
- 대조 실험에서 용어를 넘기면 한 발화에서 사전 단어 5개가 원문 맨 앞에 엔진이 실은 꼴 그대로 붙었다. 그 밖의 해(다른 언어로 깨짐, 실행마다 바뀜)는 없었다. 반대로 용어를 넘기면 STT 용어 정확도와 CER이 나아졌다.

    | 조건 | 끼어듦 | STT CER | STT 용어 정확도 | 치환 뒤 용어 정확도 | 실행마다 바뀐 항목 |
    | --- | --- | --- | --- | --- | --- |
    | 용어 5개를 넘김 | 3/120 | 409/1607 (25.5%) | 11/44 | 13/44 | 0/40 |
    | `stt.use_vocabulary: false` | 0/120 | 417/1607 (25.9%) | 8/44 | 9/44 | 0/40 |
    | 용어 5개, 이 결정의 빌드 | 0/120 | 374/1607 (23.3%) | 11/44 | 13/44 | 0/40 |

    - 덤프가 난 발화 하나를 빼면 STT CER은 용어를 넘길 때 345/1561(22.1%), 끌 때 386/1561(24.7%)이다. 두 조건에서 STT 원문이 달라진 19항목 중 용어를 넘긴 쪽이 나은 것이 9, 나쁜 것이 4다. 용어 정확도 이득은 대부분 사전에 없는 용어의 발화에서 나왔다. 사전 단어를 맞히는 것보다 영어 개발 용어 문맥을 주는 효과로 보인다.
    - 이 결정의 빌드에서 용어 5개 설정의 STT 원문은 덤프가 난 발화 하나만 달라졌다. 그 발화의 CER 편집 수는 64에서 29가 됐다(용어를 끈 조건은 31). 다른 39발화는 3회 모두 지우기 전과 같았다.
    - 덤프는 그 발화의 첫 조각(660 ms)에서 나왔다. dev 40발화의 조각 95개 중 700 ms보다 짧은 조각은 이것 하나다. 1초보다 짧은 다른 조각 두 개에서는 나오지 않았다.
    - 다시 재는 법: `talkloft settings export --output <폴더>`로 앱 설정을 내보내고, `config.yaml`의 `llm.chain`과 프로필의 `llm.chain`을 비운 폴더(조건 「넘김」)와 거기에 `stt.use_vocabulary: false`를 더한 폴더(조건 「끔」)를 만든다. 사전의 `vocabulary`는 `React`, `useEffect`, `Kubernetes`, `talkloft`, `Tauri` 다섯 개다. 모델은 `qwen3-asr-1.7b` Q8_0, VAD는 Silero(`pause_ms` 400, `max_chunk_ms` 12000)다. 조건마다 `talkloft eval --split dev --stt local-qwen --config-dir <폴더> --no-cache`를 fast로 3회 돌린다. 번들 밖 CLI면 `TALKLOFT_SILERO_MODEL`을 준다.
    - 세는 법: 끼어듦은 STT 원문에 사전 단어가 그 발화의 `verbatim`보다 많이 든(대소문자 무시) 항목이다. 분모는 항목 수 × 3회다. CER·용어 정확도는 `talkloft eval`의 `items.jsonl` 지표(`stt_cer`, `term_accuracy.stt`·`term_accuracy.replaced`)를 발화마다 더한 것이고, 3회가 같아 한 실행의 값을 적었다. 실행마다 바뀐 항목은 같은 조건 3회에서 STT 원문이 하나라도 다른 항목이다(분모는 항목 수).
    - 표본의 한계: dev 40발화, 덤프 1건이다. 이득(용어 3개, CER 0.5%p)도 이 표본에서 잰 것이다. 덤프가 짧은 조각에서만 나는지, 일부 용어만 쏟는 덤프가 있는지는 이 표본으로 말할 수 없다.
- [MVP 설계](../guides/plan/mvp.md) 「용어 처리」는 STT 용어 힌트를 평가에서 효과가 확인될 때만 적용한다고 정했다. Qwen3-ASR에서는 효과가 확인됐고, 확인된 해는 엔진이 실은 꼴 그대로의 덤프 하나라 그 꼴만 겨눠 지울 수 있다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| Qwen3-ASR에도 용어를 넘기지 않는다(D-39를 「평가로 이득이 확인된 계열에만 넘긴다」로 넓힌다) | 끼어듦은 없어지지만 위 표의 이득(STT 용어 11 → 8/44, 치환 뒤 13 → 9/44, CER 25.5% → 25.9%)을 잃는다. Qwen3-ASR은 평가로 이득이 확인된 계열이라 이 규칙으로도 넘기게 된다 |
| 짧은 조각에만 용어를 뺀다 | 덤프가 난 조각이 가장 짧은 조각이었지만 사례가 하나라 임계값 근거가 없다(D-39에서 Whisper에 대해 버린 이유와 같다). 짧은 조각에서 용어 이득을 잃는지도 모른다 |
| 바꾸지 않는다 | 사용자가 말하지 않은 단어 다섯 개가 그대로 입력된다. 같은 음성이면 매번 난다 |
| (D-39에서 버린 것) STT 출력에서 덤프를 지운다 | D-39가 Whisper에서 이 대안을 버린 이유는 증상만 가리고 한국어 발화 깨짐(20/60)과 실행마다 바뀌는 결과가 남는다는 것이었다. Qwen3-ASR에서는 깨짐과 흔들림이 용어를 넘길 때도 없었고(위 표), 해는 엔진이 실은 꼴 그대로의 덤프뿐이라 지우기가 측정된 해 전부를 겨눈다. 그래서 이 결정은 이 대안을 택한다 |

## 대가

- 일부 용어만 쏟은 덤프, 순서·대소문자·구분자가 바뀐 덤프, 텍스트 가운데의 덤프는 지우지 못한다. 이 표본에서는 그런 꼴이 나오지 않았다.
- 두 번째 조각부터는 시스템 메시지에 용어 뒤로 앞 조각 텍스트(문맥 프롬프트)가 붙는다. 모델이 용어와 문맥을 함께 쏟으면 용어 부분만 지워지고 문맥 부분은 남는다.
- 엔진이 컨텍스트 창 예산을 넘겨 용어를 앞에서부터 일부만 실은 요청에서는 실린 것과 설정의 목록이 달라 덤프를 지우지 못한다. 예산은 수천 토큰이라 사전 용어 목록으로는 닿지 않는다.
- 용어가 2개 이하인 사전의 덤프는 지우지 않는다. 그런 사전에서 덤프가 나면 사용자가 말하지 않은 용어가 그대로 입력된다.
- 용어가 3개 이상인 사전에서 사용자가 사전의 용어를 전부 그 순서대로 이어 말하며 발화를 시작하면 그 부분도 지워진다.
- 덤프를 지운 조각 수는 트레이스에만 남고, 기본 로그 수준(`info`)에는 남지 않는다.

## 확인할 것

- 실제 사용 트레이스에서 `stt_params_json`의 `vocabulary_echo_chunks`가 0이 아닌 발화의 빈도를 본다(`talkloft traces`). 지우지 못한 덤프(일부 용어, 다른 꼴)가 원문에 남는지도 함께 본다. 빈도가 높거나 다른 꼴이 나오면 이 결정을 다시 잰다.
- transcribe-cpp 판을 올릴 때 Qwen3-ASR 용어 프롬프트(`qwen3_asr/model.cpp`의 `encode_system_context`)의 꼴이 바뀌었는지 본다. 머리·구분자·꼬리가 바뀌면 지우기의 기준 문자열도 바꾼다.
- 다른 계열(cohere, parakeet 등)을 카탈로그에 넣을 때 그 계열이 용어 기능을 켜는지 보고, 켜면 같은 대조로 잰다.
- 시험이 보증하는 것: 덤프로 보는 범위와 보지 않는 범위, 용어가 2개 이하인 사전에서는 그 용어로 시작하는 발화를 그대로 두고 3개부터 지우는 것(`a_vocabulary_of_two_or_fewer_terms_is_never_stripped`), 다른 계열·용어를 싣지 않은 요청은 그대로 두는 것, 전사 결과의 텍스트와 첫 조각에서 지우고 지웠다고 알리는 것(`talkloft-engine`의 `stt` 단위 시험 `a_qwen_vocabulary_echo_is_removed_only_as_the_whole_list_in_front`, `the_engine_output_loses_the_echo_of_the_vocabulary_it_was_sent`), 지운 조각 수가 트레이스에 남고 다음 조각의 문맥이 지운 뒤의 텍스트인 것(`talkloft-core`의 `chunks_whose_vocabulary_echo_was_removed_are_counted`). Qwen3-ASR에 용어를 넘기는 것은 D-39의 시험(`whisper_gets_no_vocabulary_but_other_models_do`)이 그대로 본다.
