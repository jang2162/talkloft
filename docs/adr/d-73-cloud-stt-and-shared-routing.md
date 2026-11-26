# D-73 클라우드 STT 제공자와 STT 라우팅·폴백을 공통 코어로

- 상태: 제안 (2026-11-26). 사용자 결정(2026-11-26): 2단계([phase2](../guides/plan/phase2.md)) 가운데 iOS·Windows 를 뺀 나머지를 진행하고, 이 결정은 「2단계 로드맵」 2(제공자 확장: 클라우드 STT API 와 셀프 호스팅 서버, 라우팅·폴백을 플랫폼 공통 코어로)를 정한다. 아래 「사용자 결정 필요」의 네 자리는 사용자가 고른다. 나머지는 작성자 판단이다. [D-08](d-08-provider-interface.md)(STT 제공자 구현을 더함, trait 은 그대로)·[D-55](d-55-remote-stt-and-stt-chain.md)(원격 STT 종류를 넓힘, 「2단계에 남기는 것」 가운데 클라우드 STT 전용 제공자·오디오 압축 업로드·여러 원격 서버를 여기서 정함)·[D-72](d-72-android-ffi-boundary.md)(host 가 맡는 STT 라우팅의 범위, ffi 가 내보내는 전송 표시)를 보완한다.
- 원본: [phase2](../guides/plan/phase2.md) 「모델 제공자 연결」·「서버 역할과 배치」·「보안과 프라이버시」·「2단계 로드맵」 2, [D-55](d-55-remote-stt-and-stt-chain.md), [D-08](d-08-provider-interface.md), [제공자 인터페이스](../guides/design/providers.md) 「원격 STT 제공자」·「체인과 폴백」·「STT 방식과 체인」·「2단계에서 바뀌는 것」, [D-39](d-39-whisper-no-stt-vocabulary.md)·[D-43](d-43-qwen-vocabulary-echo.md)·[D-65](d-65-vocabulary-echo-with-selection-terms.md)(STT 에 싣는 용어와 그 부작용), [D-71](d-71-self-hosted-sync.md)(제공자 정의는 동기화하지 않음), [D-72](d-72-android-ffi-boundary.md) 「다음 결정에 넘김」, [구현 안내](../guides/implementation-guide.md) 규칙 3·4·5·11.
- 설계: [제공자 인터페이스](../guides/design/providers.md)·[설정](../guides/design/config.md)·[평가](../guides/design/evaluation.md)는 작업 A~F 가 이 문서의 「다른 문서에 넣을 문장」대로 고친다. 그때까지 이 문서의 「결정」이 설계 초안이다.

1단계는 원격 STT 를 OpenAI 전사 API 형식(`openai_compatible`) 하나로 붙였다(D-55). 내 whisper 서버와 OpenAI 는 그것으로 되지만, 한국어 지원·용어 힌트·가격이 좋은 클라우드 STT 대부분은 그 형식이 아니다. 그리고 Android(D-72)는 이 기기 STT 가 없어 원격·클라우드가 유일한 STT 이고, 그 체인을 고르는 코드가 지금은 데스크톱 runtime 과 셸(`EngineStt`)에 흩어져 있다. 이 결정은 (1) 어떤 클라우드 STT 를 어떤 꼴로 붙이는지, (2) STT 라우팅·폴백 가운데 무엇이 `talkloft-host`(호스트 중립)로 가고 무엇이 데스크톱에 남는지를 정한다.

## 지금 있는 것

- STT 제공자 종류는 `transcribe_cpp`(이 기기)와 `openai_compatible`(원격) 둘이다(`talkloft-config` `SttProviderType`). 원격 구현 `OpenAiCompatibleStt` 는 `talkloft-llm` 의 `stt.rs` 에 있고, HTTP 클라이언트·오류 분류(`http.rs`: 리다이렉트 금지, 오류 본문 안 읽음, 성공 본문 1 MiB, 루프백 프록시 끔, 연결 3초)를 LLM 과 같이 쓴다.
- STT 방식(`stt.mode`: `local`·`remote_first`·`remote_only`)과 원격 서버(`stt.remote`, 기기에 하나)는 runtime `Assembly` 가 경로 이름(`remote>local`)으로 만들고 `Assembly::stt_route` 가 칸으로 푼다. 원격 칸은 `Assembly::remote_stt`(`build_remote_stt`, `openai_compatible` 만), 시간 제한은 `Assembly::stt_timeout`·`stt_chain` 이다.
- 이 기기 칸을 채우는 것(모델 올리기·필요할 때 올리기·되돌리기·플레이그라운드 보유)과 「원격 먼저인데 이 기기 모델을 쓸 수 없으면 원격만」 판정은 데스크톱 셸 `EngineStt::chain`(`apps/desktop/src-tauri/src/shell/ports.rs`)에 있다.
- 조각 단위 폴백과 실패한 칸 건너뛰기는 core(`StreamingTranscriber`·`SttChain`)에 있어 이미 공통이다.
- D-72 작업 A 는 runtime 의 호스트 중립 부분(「조립 가운데 원격 STT·LLM 체인」)을 `talkloft-host` 로 옮긴다. 아직 하지 않았다(`crates/host` 없음).

## 클라우드 STT 후보 조사 (2026-11-26)

조사한 날: 2026-11-26. 가격은 각 회사의 공개 가격표(종량제, 미국 달러) 그대로이며 API 키를 쓰거나 유료 호출을 하지 않았다. 「확인 못 함」은 공개 문서에서 찾지 못한 것이다.

이 앱의 STT 요청은 **조각(12초 이하) 하나에 HTTP 요청 하나, 응답을 기다림**이다(D-08 「검토한 대안」: 스트리밍 세션을 제공자가 다루지 않는다, D-55 시간 제한 10초). 그래서 「조각 하나를 보내면 그 응답에 글이 오는」 동기 REST 가 있는지가 첫 조건이다.

| 후보 | 동기 REST(조각 하나 → 응답) | 한국어 | 용어 힌트 | 앞 문맥(`prompt`) | 일괄 가격 | 데이터 보존·학습 | 출처 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Deepgram Nova-3 | 있음. `POST /v1/listen`, 본문은 오디오 바이트 그대로(`Content-Type: audio/wav`), `Authorization: Token <키>` | 있음(`ko`·`ko-KR`, 단일 언어 모델. 다국어 `multi` 목록에 한국어가 드는지는 문서가 엇갈림) | `keyterm`(쿼리 반복, 100개·합 500토큰 이하). 한국어에서 되는지는 문서에 없음(블로그는 Nova-3 확장 언어 전부에서 된다고 함) | 없음 | 단일 언어 $0.0043/분, 다국어 $0.0052/분, keyterm +$0.0013/분 | 요청마다 `mip_opt_out=true` 면 학습에서 빠지고 처리에 필요한 동안만 둔다. 2026-03-05 변경 기록: 종량제는 빠져도 정가 그대로 | [가격](https://deepgram.com/pricing), [keyterm](https://developers.deepgram.com/docs/keyterm), [언어](https://developers.deepgram.com/docs/models-languages-overview), [MIP](https://developers.deepgram.com/docs/the-deepgram-model-improvement-partnership-program), [변경 기록](https://developers.deepgram.com/changelog/2026/3/5) |
| ElevenLabs Scribe v2·v3 | 있음. `POST /v1/speech-to-text`, multipart(`model_id`, `file`, `language_code`, `keyterms`, `file_format=pcm_s16le_16`), `xi-api-key` 헤더, 응답 `text` | 있음(90개 넘는 언어) | `keyterms`(일괄 1,000개, 하나에 50자·5낱말 이하) | 없음(찾지 못함) | Scribe v2·v3 $0.20/시간, keyterm +$0.05/시간 | `enable_logging=false` 가 무보존 모드인데 **기업 고객만** 쓸 수 있다. 그 밖에는 기록·전사가 남는다 | [API](https://elevenlabs.io/docs/api-reference/speech-to-text/convert), [keyterm](https://elevenlabs.io/docs/ko/eleven-api/guides/how-to/speech-to-text/batch/keyterm-prompting.md), [가격](https://elevenlabs.io/pricing/api) |
| AssemblyAI STT-3.7 | **없음.** 일괄은 올리기 → 작업 만들기 → 끝날 때까지 묻기(폴링). 실시간은 WebSocket | 32개 언어 모델 + 나머지는 Universal-2(한국어 지원 페이지 있음) | `keyterms_prompt`(일괄 1,000개, +$0.05/시간) | `prompt`(일괄에서는 keyterms 와 함께 못 씀) | STT-3.7 $0.21/시간, Universal-2 $0.15/시간 | 확인 못 함(데이터 보존 문서 본문을 읽지 못함) | [가격](https://www.assemblyai.com/pricing), [모델](https://www.assemblyai.com/llms/models.md) |
| Soniox v6 | **없음.** 일괄은 파일 올리기 → 작업 → 폴링 → 지우기. 실시간은 WebSocket | 있음. 한·영 섞인 발화를 자동으로 바꿔 받아쓴다고 함(회사 주장) | `context.terms`(+`general`·`text`, 합 8,000토큰) | `context.text` | $0.10/시간(일괄), $0.12/시간(실시간) | 확인 못 함(예제가 끝난 뒤 파일·전사를 지움 — 지우기 전까지 남는다고 보인다) | [한국어](https://soniox.com/speech-to-text/korean), [context](https://docs.soniox.com/stt/concepts/context), [일괄](https://docs.soniox.com/stt/async/async-transcription) |
| Google Cloud STT v2 (Chirp 3) | 있음(`recognize`, 60초 이하) | 85개 넘는 언어(한국어 칸은 확인 못 함) | 음성 적응(phrase set) | 없음 | 확인 못 함(가격 페이지 본문을 읽지 못함. 2023년 글은 $0.016/분) | 확인 못 함 | [가격](https://cloud.google.com/speech-to-text/pricing) |
| Azure AI Speech (fast transcription) | 있음(REST 2024-11-15 이상) | 있음(확인 못 함) | phrase list | 없음 | 확인 못 함(가격 페이지가 지역 선택 전 값 없음) | 확인 못 함 | [가격](https://azure.microsoft.com/en-us/pricing/details/speech/) |
| OpenAI `gpt-4o-transcribe`, Groq Whisper | 있음 | 있음 | `prompt` | `prompt` | — | — | **이미 `openai_compatible` 로 붙는다**(D-55). 새 종류가 필요 없다 |

이 조사에서 뽑은 것:

- **동기 REST 가 있는 비-OpenAI 형식은 Deepgram·ElevenLabs·Google·Azure 다.** AssemblyAI·Soniox 는 일괄이 폴링이라 조각마다 왕복이 셋 이상이고(올리기·만들기·묻기), 묻는 간격만큼 지연이 붙는다. 실시간 WebSocket 은 「녹음 한 번 = 연결 하나」라 조각 단위 trait(D-08)과 다른 인터페이스다.
- **Google·Azure 는 키 꼴이 맞지 않는다.** Google 은 서비스 계정(JSON 키 → OAuth 토큰 교환, 프로젝트·지역), Azure 는 지역 + 키 둘이다. 지금 키 참조는 `keychain:<이름>` 문자열 하나이고, Google 의 토큰 교환은 따로 구현해야 한다.
- **어느 클라우드도 앞 문맥(`prompt`)을 받지 않는다**(AssemblyAI·Soniox 는 받지만 위 이유로 뺀다). 앞 조각 문맥이 없어도 되는지는 평가로 본다(아래 「평가」).
- **한국어 용어 힌트가 실제로 듣는지는 어느 회사도 한국어로 보여 주지 않는다.** 평가 세트로 잰다.

## 결정

### 1. 첫 판에 넣는 클라우드 STT: Deepgram 과 ElevenLabs (사용자 결정 1)

- 새 STT 제공자 종류 둘을 더한다: **`deepgram`**(Deepgram Nova-3), **`elevenlabs`**(ElevenLabs Scribe). 둘 다 동기 REST 라 조각 하나에 요청 하나인 지금 경로에 그대로 들어간다.
- 고른 까닭: 위 표에서 동기 REST·한국어·용어 힌트·단순한 키(문자열 하나)를 모두 갖춘 것이 둘뿐이다. 요청 꼴이 서로 다르다(Deepgram 은 오디오 바이트 본문 + 쿼리, ElevenLabs 는 multipart) — 둘을 같이 넣으면 제공자 모양이 한 회사에 맞춰지지 않는다. 값이 싸서(아래 「평가」) 둘 다 평가 세트로 재 볼 수 있다.
- 넣지 않는 것: AssemblyAI·Soniox(일괄이 폴링, 조각마다 왕복 셋 이상), Google(서비스 계정 토큰 교환), Azure(지역 + 키, 가격을 확인하지 못함). 다시 여는 조건은 「확인할 것」.

### 2. 제공자 꼴

설정은 지금처럼 `stt.providers.<id>` 다. `model_path`·`quant`·`device` 는 이 종류에 쓰면 오류다(`openai_compatible` 과 같다).

| 키 | `deepgram` | `elevenlabs` | 비고 |
| --- | --- | --- | --- |
| `type` | `deepgram` | `elevenlabs` | |
| `api_key` | **필수** | **필수** | `keychain:`·`env:` 참조만(규칙 5). 화면이 만드는 이름은 `keychain:deepgram`·`keychain:elevenlabs` |
| `model` | 선택, 생략하면 `nova-3` | 선택, 생략하면 `scribe_v2` | 그 회사의 모델 이름 그대로. 카탈로그와 맞추지 않는다 |
| `base_url` | 선택, 생략하면 `https://api.deepgram.com/v1` | 선택, 생략하면 `https://api.elevenlabs.io/v1` | 지역 주소나 그 회사의 자체 호스팅판을 쓸 때. 검증은 `openai_compatible` 과 같다(`http(s)`·호스트) |
| `language` | 선택 | 선택 | 그 제공자에게만 요청의 언어 대신 보낼 값(예: Deepgram `multi`). 생략하면 요청의 언어(아래) |
| `timeout_ms` | 선택, 생략하면 10초 | 선택, 생략하면 10초 | `openai_compatible` 과 같은 기본값과 까닭(D-55) |
| `vocabulary` | 선택, 생략하면 거짓 | 선택, 생략하면 거짓 | 사전 용어를 용어 힌트로 싣는가. 기본값은 작업 G 의 평가로 다시 정한다(아래) |
| `zero_retention` | 없음(늘 학습 제외를 보낸다) | 선택, 생략하면 거짓 | 사용자 결정 2 |

- **종류 묶음:** `SttProviderType` 에 `is_remote()`(이 기기가 아닌 모든 종류: `openai_compatible`·`deepgram`·`elevenlabs`)를 두고, D-55 의 「`openai_compatible` 이어야 한다」 검증을 모두 「원격 종류여야 한다」로 바꾼다: `stt.remote` 는 원격 종류, 경로 해석(`stt_route`)의 `>` 앞도 원격 종류. `stt.default`·프로필 `stt.provider` 는 그대로 `transcribe_cpp` 만이다. 지금 저장된 값 가운데 새 검증에 걸리는 것은 없다(넓히기만 한다).
- **구현 자리:** `talkloft-llm` 에 둔다(D-72 가 말한 「llm 또는 새 제공자 크레이트」 가운데 llm). `http.rs` 를 그대로 같이 쓰기 위해서다. `stt.rs` 를 모듈로 나눈다: `stt/openai.rs`(지금 것), `stt/deepgram.rs`, `stt/elevenlabs.rs`, `stt/wav.rs`(PCM → 16비트 WAV, 지금 `OpenAiCompatibleStt` 안의 것), `stt/terms.rs`(용어 자르기). 크레이트 이름은 바꾸지 않는다(이름보다 옮기는 비용이 크다, 「대가」).
- **요청:**

    | | Deepgram | ElevenLabs |
    | --- | --- | --- |
    | 주소 | `POST {base_url}/listen` | `POST {base_url}/speech-to-text` |
    | 오디오 | 본문 = 16비트 PCM WAV(지금 `wav` 와 같은 바이트), `Content-Type: audio/wav` | multipart `file` = 머리 없는 16비트 PCM, `file_format=pcm_s16le_16`(문서: 지연이 낮다) |
    | 모델 | 쿼리 `model` | `model_id` |
    | 언어 | 쿼리 `language`(아래 「언어」) | `language_code`(있을 때만) |
    | 용어 | `keyterm` 쿼리를 용어마다 반복(퍼센트 인코딩) | `keyterms` 를 용어마다 한 칸씩 |
    | 고정 값 | `smart_format=true`, `punctuate=true`, `mip_opt_out=true` | `zero_retention: true` 면 쿼리 `enable_logging=false` |
    | 키 | `Authorization: Token <키>` | `xi-api-key: <키>` |
    | 응답 | `results.channels[0].alternatives[0].transcript` 문자열 | 최상위 `text` 문자열 |

    오디오는 메모리에서만 만들고 디스크에 쓰지 않는다(규칙 4). 응답이 그 꼴이 아니면 `InvalidOutput`(`malformed response`), 빈 글은 무음 조각이다(D-55 와 같다). `smart_format` 은 숫자·문장 부호를 정리해 1단계 정리(LLM) 앞의 글을 `openai_compatible` Whisper 출력과 비슷하게 만든다 — 끄는 쪽이 나은지는 작업 G 가 본다.
- **언어:** 요청의 언어(`ko`)가 있으면 그것을 보낸다(Deepgram `language=ko`, ElevenLabs `language_code=ko`). 자동 감지(`null`)면 Deepgram 은 `detect_language=true`, ElevenLabs 는 칸을 싣지 않는다. 제공자의 `language` 가 있으면 요청의 언어 대신 그것을 보낸다 — Deepgram 단일 언어 `ko` 가 영어 개발 용어를 한글로 적는지, `multi` 가 낫는지를 작업 G 가 재고 그 결과로 화면이 만드는 기본값을 정한다.
- **용어 싣기(D-55 `prompt` 규칙과의 관계):** 두 회사 모두 용어가 **목록 칸**이고 `prompt` 같은 앞 문장 자리가 없다. 그래서 D-55 의 「용어 부분 + `". "` + 문맥 부분」 조립과 100자·120자 자르기는 쓰지 않는다. 대신:
    - 요청의 용어(빈 것 제외, 우선순위 순)를 **앞에서부터** 싣고, 처음으로 한도를 넘는 용어에서 멈춘다(가운데 것을 건너뛰지 않는다 — `vocabulary_sent` 가 「앞에서부터 몇 개」라서). 한도: Deepgram 50개·합 400자(문서 한도 100개·500토큰보다 낮게 둔다. 토크나이저를 모르기 때문이고, 문서도 20~50개를 권한다), ElevenLabs 200개, 하나에 50자·5낱말(넘는 용어에서 멈춘다). 판단값이다.
    - 실은 수를 `SttProvider::vocabulary_sent` 로 알린다(D-55 와 같은 길). 트레이스는 그만큼만 남는다(D-39).
    - 선택 텍스트 용어(D-20 `context_terms`)도 지금처럼 목록 앞에 있으므로 그대로 실린다. 「앱 맥락이 나간다」는 뜻이라 전송 표시에 넣는다(아래 6).
    - 용어 목록 덤프 지우기(D-43·D-65)는 하지 않는다. 용어가 앞 문장 자리에 들어가지 않으므로 모델이 목록을 받아 적을 자리가 없다. 작업 G 가 결과 맨 앞에 실은 용어가 그대로 나오는 일이 있는지 세고, 있으면 D-55 의 꼴(`", "`)로 지우기를 더한다(「확인할 것」).
    - `vocabulary` 기본값은 거짓으로 시작한다(D-55 와 같은 값, 같은 키의 뜻이 종류마다 다르지 않게). 다만 이 두 회사의 용어 힌트는 Whisper `prompt` 와 달리 처음부터 용어 편향용으로 만든 기능이라, D-55 가 본 해(용어 없는 짧은 한국어가 영어로 깨짐)가 날지 모른다. 작업 G 가 D-55 와 같은 방법(dev 40발화, 조건마다 3회)으로 재서 해가 없고 용어 정확도가 오르면 그 종류의 생략 값을 참으로 바꾸는 작은 결정을 낸다.
- **문맥:** 두 회사 모두 앞 조각 문맥을 받지 않는다. 능력 `context_prompt` 를 거짓으로 알리고 체인이 버린다(지금 규칙, 조각마다 `debug` 한 줄).
- **능력:** `vocabulary` = 설정의 `vocabulary`, `context_prompt` = 거짓, `audio_leaves_device` = `base_url` 이 루프백이 아니면 참(D-55 와 같은 판정. 기본 주소는 늘 참).
- **오류 분류:** `http.rs` 의 표 그대로다(401·403 → `Auth`, 429·5xx·그 밖의 4xx → `Unavailable`, 연결 3초 → `Unavailable`). 키 참조가 있는데 키를 얻지 못했으면 보내지 않고 `Auth`(`missing api key`)다. 두 종류는 `api_key` 가 필수라 키 없이 보내는 길이 없다. Deepgram 의 402(잔액 없음)는 표대로 `Unavailable` 이다 — 사람에게 알리지 않으므로 「확인할 것」에서 다시 본다. 오류 본문은 읽지 않는다(그 회사가 오류 본문에 요청 내용을 되돌려 줄 수 있다).
- **`http.rs` 에 더하는 것:** 키 헤더를 이름·꼴로 받는 것(`Bearer`·`Token`·헤더 이름만), 본문을 바이트 그대로 보내는 요청(Deepgram). 둘 다 `Sensitive` 표시(`HeaderValue::set_sensitive`)를 지금처럼 건다.
- **로그:** 제공자는 로그를 남기지 않는다. 체인이 칸마다 제공자 ID·오류 분류·걸린 시간을 남긴다(지금 규칙). 주소·용어·응답 글은 남기지 않는다.

### 3. 업로드 형식: 이 결정에서는 Opus 를 하지 않는다 (사용자 결정 4)

- 두 회사 모두 16비트 PCM 을 그대로 보낸다. 12초 조각은 16 kHz·16비트·모노로 384 KB 이고, 조각 단위로 나가므로 말하는 동안 흩어져 올라간다.
- Opus 는 phase2 가 「통합 처리 모드」의 업로드로 적은 것이고, 릴레이에 오디오를 흘려 보내는 길(D-74)에서 정하는 편이 맞다. 그 결정이 인코더(순수 Rust 인가, libopus 인가)와 Android 빌드를 함께 본다 — D-72 가 이 결정에 넘긴 「인코더가 Android 에서 빌드되는가」는 D-74 로 넘긴다. 클라우드 쪽은 Opus 로 보내도 값이 오디오 길이로 매겨져 이득이 업로드 시간뿐이다.

### 4. STT 라우팅·폴백을 공통 코어(`talkloft-host`)로

D-72 작업 A 가 runtime 의 호스트 중립 부분을 host 로 옮길 때, STT 쪽은 다음처럼 나눈다. 옮긴 뒤에도 데스크톱 동작은 바뀌지 않는다.

```mermaid
flowchart TB
    subgraph host["talkloft-host (공통)"]
        route["경로 이름 만들기 · 경로 해석<br/>SttRoute · stt_provider_name · stt_route"]
        slots["칸 풀기 SttSlots<br/>원격 제공자 만들기(세 종류) · 키 읽기 · 시간 제한"]
        disc["전송 표시 SttDisclosure"]
        rsrc["RemoteSttSource<br/>(이 기기 칸 없는 SttSource)"]
    end
    subgraph core["talkloft-core (이미 공통)"]
        chain["SttChain · StreamingTranscriber<br/>조각 단위 폴백 · 실패한 칸 건너뛰기"]
    end
    subgraph desk["데스크톱 (runtime · 셸)"]
        engine["EngineStt<br/>이 기기 칸: 올리기 · 필요할 때 올리기 · 되돌리기 · 플레이그라운드 보유 · 트레이 준비 상태"]
    end
    ffi["talkloft-ffi (Android)"]
    route --> slots
    slots --> rsrc
    slots --> engine
    rsrc --> chain
    engine --> chain
    ffi --> rsrc
    ffi --> disc
```

| 몫 | 어디 | 비고 |
| --- | --- | --- |
| 설정 모양·검증(`stt.mode`·`stt.remote`·원격 종류) | `talkloft-config`(이미 공통) | 위 2의 `is_remote()` |
| 경로 이름 만들기·빌려 주기(`stt_provider_name`), 경로 해석(`stt_route`, `SttRoute`), 기본 방식(`default_stt_mode`) | host | D-72 작업 A 가 그대로 옮긴다 |
| 칸 풀기: 경로 → `SttSlots { remote: Option<Arc<dyn SttProvider>>, local: Option<String> }` | host(새) | 원격 제공자 만들기(`build_remote_stt` 를 세 종류로), 키를 읽는 대상(원격을 쓰는 방식의 `stt.remote`, 위 사용자 결정 3 을 고르면 프로필의 원격도), 시간 제한(`stt_timeout`·`stt_chain`) |
| 이 기기 칸 없는 `SttSource`(`RemoteSttSource`) | host(새) | `remote_first` 면 원격만(데스크톱의 「이 기기 모델을 쓸 수 없음」과 같은 길, `info` 한 줄), `local` 이면 녹음을 시작하지 않고 `NotReady { reason: no_local_stt }`. ffi 의 `DictationSession` 이 쓴다 |
| 이 기기 칸 채우기, 첫 폴백 때 올리기, 되돌리기·내리기, 트레이 준비 상태, 플레이그라운드 보유 | 데스크톱 셸 `EngineStt`(그대로) | `SttSlots` 를 받아 `local` 을 채운다. 「원격 먼저인데 이 기기 모델을 쓸 수 없으면 원격만」 판정은 셸에 남는다(모델 상태를 아는 곳) |
| 조각 단위 폴백, 실패한 칸 건너뛰기, 칸마다 자식 취소 토큰 | core(그대로) | |
| 원격 연결 확인(1초 무음 전사) | host(새, 지금은 셸 명령) | 화면이 둘(데스크톱·Android)이라 요청 만들기는 한 곳 |

- Android 는 `local`·`remote_first` 를 화면에 두지 않는다(D-75). 그래도 동기화는 프로필의 `stt.mode` 를 나르므로(D-71: 프로필은 동기화되고 제공자 정의는 아니다), 데스크톱에서 `local` 로 둔 프로필이 Android 에 오면 그 프로필로는 받아쓰지 못한다(`no_local_stt`). Android 에서는 프로필의 `local` 을 「기본 방식 따름」으로 읽는 길도 있지만, 사람이 고른 값을 기기가 다르게 읽는 것이라 하지 않는다 — Android 화면이 그 프로필 칸에 「이 기기에서는 받아쓸 수 없다(이 기기 모델 없음)」를 보인다(D-75).
- `remote_first` 의 Android 체인이 `[원격]` 하나인 것은 D-72 「첫 판의 STT 는 원격뿐」 그대로다.

### 5. 여러 원격 서버: 프로필마다 원격 서버를 고른다 (사용자 결정 3)

- 프로필에 `stt.remote`(선택, 원격 종류 STT 제공자 ID)를 더한다. 생략하면 기기 설정의 `stt.remote` 다. 경로 이름은 지금 꼴 그대로(`<원격 ID>><이 기기 모델 ID>`, `<원격 ID>`)이고 그 원격 ID 자리에 프로필의 값이 들어간다. 경로 이름이 스스로 풀리는 성질(D-55)이 그대로라 받아쓰기 흐름(`dictation/`)을 고치지 않는다.
- 검증: 프로필 `stt.remote` 는 원격 종류여야 한다. 그 프로필의 방식(프로필 `stt.mode`, 없으면 기기)이 원격을 쓰는데 프로필 `stt.remote` 도 기기 `stt.remote` 도 없으면 오류다(지금 규칙을 넓힘). 원격 경로 이름이 다른 제공자 ID 와 같으면 오류인 규칙도 프로필의 원격 ID 로 만든 이름에 건다.
- 예: 「AI 코딩」 프로필은 집 whisper 서버(`stt.remote: home`), 「메신저」 프로필은 Deepgram(`stt.remote: deepgram`).
- **원격 둘을 잇는 체인(내 서버 → 클라우드)과 상태 확인은 하지 않는다.** phase2 가 「서버 상태를 확인해 살아 있는 곳으로」를 모델 릴레이 몫으로 적었고(「서버 역할과 배치」), 기기가 상태를 주기적으로 묻는 것은 규칙 11 이 막는다. D-74 로 넘긴다.
- 프로필은 동기화되고 제공자 정의는 되지 않는다(D-71). 받은 프로필의 `stt.remote` 가 이 기기에 없는 제공자면 D-71 「합친 결과가 이 기기에서 틀릴 때」대로 그 몫을 보류한다 — 새 규칙이 아니라 지금 검증이 그 일을 한다.

### 6. 설정 화면과 「데이터가 기기를 떠난다」 표시

- **「음성 인식」 탭(D-68)의 원격 서버 묶음**을 「원격 음성 인식」으로 부르고 맨 위에 **종류** 칸을 둔다: 「내 서버(OpenAI 전사 형식)」·「Deepgram」·「ElevenLabs」.
    - 종류를 고르면 그 종류의 제공자가 있으면(ID 순 첫 것) `stt.remote` 를 그것으로 바꾸고, 없으면 한 쓰기에서 `stt.providers.deepgram`(`type: deepgram`, `api_key: keychain:deepgram`) 또는 `stt.providers.elevenlabs` 를 만들고 `stt.remote` 를 쓴다(그 ID 가 이미 다른 종류로 있으면 `-2` 부터). 앞의 제공자는 지우지 않는다 — 종류를 되돌리면 그대로 돌아온다.
    - 「내 서버」 칸은 지금 그대로(주소·모델·키 사용·연결 확인, config.md).
    - 클라우드 칸: 모델(글칸, 비우면 기본 모델), API 키 줄(지금의 키 줄과 같은 것, `deepgram`·`elevenlabs` 이름), 연결 확인. ElevenLabs 는 「무보존 모드(기업 요금제만)」 켜기·끄기(사용자 결정 2 를 a 로 고르면).
    - `language`·`timeout_ms`·`vocabulary`·`base_url` 은 가져오기로 고친다(지금의 `timeout_ms`·`vocabulary` 와 같다).
    - 가격은 화면에 적지 않는다. 바뀌는 값이라 앱에 박으면 틀린다. 대신 「요금은 <회사> 계정에 청구된다」를 적는다.
- **연결 확인:** 누를 때만(규칙 11) 1초 무음을 전사 요청 하나로 보낸다(D-55 와 같다). 용어·문맥은 싣지 않는다. 그 1초도 요금이 매겨진다(가격표로 1센트의 100분의 1 아래).
- **전송 표시(phase2 「무엇이 나가는지」, 「내 하드웨어 밖인지」):** host 에 `SttDisclosure` 를 두고 데스크톱 화면과 ffi(D-75)가 같은 값을 쓴다 — D-72 가 넘긴 「ffi 가 제공자마다 무엇이 나가는지를 내보내야 하는가」에 대한 답은 **내보낸다**이다. 화면 문구를 두 벌로 만들지 않고, 무엇이 나가는지를 판정하는 곳이 하나여야 두 플랫폼이 같은 것을 보인다.

    | 칸 | 뜻 |
    | --- | --- |
    | `destination` | `this_device`(루프백) · `own_server`(`openai_compatible` 의 그 밖 주소) · `cloud { vendor }`(`deepgram`·`elevenlabs`, 그리고 `openai_compatible` 인데 호스트가 `api.openai.com`·`api.groq.com` 인 것) |
    | `host` | 보내는 곳의 호스트 이름(쿼리·userinfo 없음) |
    | `audio` | 말한 오디오가 나가는가(늘 참, `this_device` 면 거짓) |
    | `vocabulary` | 사전 용어가 나가는가(그 제공자의 `vocabulary`) |
    | `selection_terms` | 선택 텍스트에서 뽑은 용어가 나가는가(`vocabulary` 이고 그 프로필이 선택 텍스트 맥락을 쓸 때, D-20) |
    | `context` | 앞 문장이 나가는가(`context_prompt` 능력, 클라우드 둘은 거짓) |
    | `retention` | `not_stored`(Deepgram 학습 제외, ElevenLabs 무보존) · `vendor_policy`(그 회사 정책대로 남음) · `unknown`(내 서버) |

    데스크톱 문구 예: 「말한 오디오와 사전 용어가 Deepgram(api.deepgram.com, 클라우드)으로 전송된다. 학습에 쓰지 않도록 요청한다.」, 「말한 오디오가 ElevenLabs(api.elevenlabs.io, 클라우드)로 전송된다. ElevenLabs 정책대로 기록이 남는다.」 내 서버는 지금 문구 그대로(config.md 「음성 인식(STT) 방식」). 프로필 편집 화면의 전송 표시(D-55)도 같은 값을 쓴다.
- 첫 실행 안내의 「데이터가 가는 곳」 단계(D-49)는 바꾸지 않는다. 클라우드는 설정 화면에서만 켠다 — 기본이 이 기기라는 1단계 약속을 첫 실행에서 흔들지 않는다.

### 7. 평가

- `talkloft eval --stt <id>` 가 새 두 종류에도 된다(`Assembly::remote_stt` 가 세 종류를 만든다). `--stt` 없이 돌리면 앱과 같은 체인이다(지금 규칙).
- **캐시 키**(D-55 꼴): `model` = 설정의 모델(생략이면 기본 모델 이름), `fingerprint` = `<type>:<base_url, userinfo·쿼리 제거>`(생략이면 기본 주소), `engine` = `deepgram keyterm-v1`·`elevenlabs keyterm-v1`, 용어를 싣지 않으면 뒤에 ` no-vocab`, 제공자 `language` 가 있으면 뒤에 ` lang=<값>`. 용어 자르기 규칙(한도)이 바뀌면 `keyterm-v1` 의 판을 올린다. 키 모양이 바뀌지 않으므로 캐시 형식 판은 그대로다.
- **비용(가격표, 2026-11-26):** dev 40발화는 6.85분, holdout 10발화는 1.71분이다(`eval/manifest.yaml` 의 `duration_ms` 합). D-55 와 같은 방법(조건마다 3회, `--no-cache`)으로 용어 실음·뺌 두 조건이면 dev 6회 = 41분이다.
    - Deepgram: 단일 언어 + keyterm 이면 분당 $0.0056 → 41분에 약 $0.23. 언어 `multi` 조건을 더하면 그만큼 더.
    - ElevenLabs: 시간당 $0.25(keyterm 포함) → 41분에 약 $0.17.
    - 두 회사, 두 조건, 언어 조건까지 모두 해도 $1 아래다. 요청 단위 올림(최소 과금 길이)이 있으면 조각 수(발화마다 1~3개)만큼 더 든다 — 「확인할 것」.
- 평가는 사람이 자기 키로 돌린다(작업 G). 키는 `keychain:` 에 넣고, 보고·커밋·로그에 키와 받아쓴 내용을 넣지 않는다. 결과 요약을 `eval/reports/d73-*.md` 로 커밋한다.
- 비교 기준선: D-55 의 원격 whisper(용어 뺌) STT CER 21.3%·영어 용어 정확도 20.5%와, 지금 기본 이 기기 모델(Qwen3-ASR, D-44)을 같은 날 다시 잰 값.

## 사용자 결정 필요

| # | 자리 | 선택지 | 작성자 추천 |
| --- | --- | --- | --- |
| 1 | 첫 판에 넣는 클라우드 STT | (a) Deepgram + ElevenLabs 둘, (b) ElevenLabs 하나, (c) Deepgram 하나, (d) (a) + Soniox(일괄 폴링: 올리기·만들기·묻기·지우기, 조각마다 왕복 넷) | **(a).** 둘 다 동기 REST·한국어·용어 힌트·문자열 키다. 꼴이 다른 둘을 같이 넣어야 제공자 모양이 한 회사에 묶이지 않는다. 평가 비용이 $1 아래라 둘 다 재 보고, 한쪽이 한국어 혼용에서 크게 나쁘면 화면의 종류 목록에서만 빼면 된다(코드는 작다). Soniox 는 한·영 혼용 주장이 가장 강하지만 폴링 왕복이 꼬리 지연(목표 1~2초)을 깎는다 — (a) 의 평가가 둘 다 나쁠 때 다시 연다 |
| 2 | ElevenLabs 의 무보존(`enable_logging=false`)이 기업 요금제만인 것 | (a) 제공자 키 `zero_retention`(생략하면 거짓), 화면에 켜기·끄기와 「꺼져 있으면 ElevenLabs 정책대로 기록이 남는다」 표시, (b) 늘 `enable_logging=false` 를 보냄(기업 요금제가 아니면 모든 요청이 거절됨), (c) ElevenLabs 를 넣지 않음 | **(a).** (b) 는 대부분의 개인 계정에서 쓸 수 없다. (c) 는 1 의 까닭(꼴이 다른 둘)을 잃는다. 기록이 남는다는 것을 숨기지 않고 표시하는 것이 phase2 「무엇이 나가는지」의 뜻이다. Deepgram 은 종량제에서 학습 제외(`mip_opt_out=true`)가 정가 그대로라 늘 보내고 선택지를 두지 않는다 |
| 3 | 여러 원격 서버(D-55 가 2단계로 넘김) | (a) 프로필마다 `stt.remote` 를 덮어씀(원격 칸은 하나), (b) (a) + 원격 둘째 칸 `stt.remote_fallback`(체인 `[원격, 원격 폴백, 이 기기]`, 예: 집 서버 → 클라우드), (c) 이 결정에서는 하지 않고 D-74(릴레이)로 | **(a).** 경로 이름 꼴이 그대로라 받아쓰기 흐름도 경로 해석도 거의 그대로이고, 「코딩은 집 서버, 메신저는 클라우드」가 된다. (b) 는 Android(이 기기 칸 없음)에서 집 밖일 때 쓸모가 크지만, 경로 이름에 원격 둘을 담으면 `>` 해석이 세 조각이 되고 검증 규칙이 늘며, 「살아 있는 서버로 보냄」은 phase2 가 릴레이 몫으로 둔 일이다. Android 에서 (b) 가 꼭 필요해지면(D-75 사용) 다시 연다 |
| 4 | 오디오 압축 업로드(Opus) | (a) 이 결정에서 하지 않음, PCM/WAV 그대로, Opus 는 D-74(릴레이 업로드)에서, (b) 이번에 클라우드·원격 업로드를 Opus 로 | **(a).** 클라우드 값은 오디오 길이로 매겨져 Opus 의 이득이 업로드 시간뿐이고, 12초 조각이 384 KB 다. 인코더 고르기(순수 Rust·libopus)와 Android 빌드는 릴레이 스트리밍과 함께 보는 편이 한 번에 끝난다. 그 회사들이 Opus 를 받는 꼴(Ogg 컨테이너 등)도 따로 맞춰야 한다 |

## 근거

- 동기 REST 를 첫 조건으로 둔 까닭: 지금 STT 경로는 조각마다 요청 하나·응답 하나이고(D-08·D-30), 실패한 조각을 다음 칸으로 넘기는 폴백(D-55)이 그 단위로 돈다. 폴링 API 는 조각마다 왕복이 셋 넘게 늘고, WebSocket 은 「녹음 = 세션」 인터페이스라 D-08 이 버린 대안을 되살린다.
- `type` 을 회사마다 두는 까닭: 회사마다 요청 꼴(본문·multipart·쿼리)과 키 헤더와 응답 꼴이 달라, 「범용 클라우드」 한 종류에 회사 이름 칸을 두어도 구현 안에서 결국 갈린다. 회사 이름이 `type` 이면 설정 검증이 그 회사에 없는 키(`zero_retention` 을 Deepgram 에)를 바로 거부한다.
- `api_key` 를 필수로 둔 까닭: 두 회사 모두 키 없이는 401 이다. 설정 때 거부하면 「연결 확인을 누르기 전에는 모름」이 없어진다.
- 용어를 앞에서부터 멈추는 까닭: 우선순위 순 목록(선택 용어 → 사전 용어)이라 앞이 중요하고, `vocabulary_sent` 의 뜻(앞에서부터 몇 개)과 트레이스(D-39 「실은 것을 남긴다」)가 그대로 맞는다.
- 라우팅을 host 로 옮기는 범위를 「경로·칸 풀기·원격 제공자·전송 표시」로 자른 까닭: Android 가 데스크톱과 **같은 경로 이름·같은 해석·같은 원격 제공자**를 지나야 D-72 「결과가 같은지」의 결정적 단계가 성립한다. 이 기기 칸의 정책(올리기·되돌리기·트레이)은 엔진과 모델 상태를 아는 데스크톱에만 뜻이 있다.
- 프로필별 원격(사용자 결정 3 a)이 싼 까닭: D-55 가 경로 이름에 원격 ID 를 이미 담아 두었다. 프로필이 그 ID 를 바꿔도 해석은 같은 코드다.
- 가격을 화면에 넣지 않는 까닭: 조사 중에도 Deepgram 스트리밍 가격이 판촉가로 바뀌어 있었고, AssemblyAI 는 모델 이름이 바뀌어 있었다. 앱 판보다 가격이 자주 바뀐다.
- 전송 표시를 host 에 두는 까닭: 「무엇이 나가는가」는 설정(종류·주소·`vocabulary`·선택 텍스트 맥락)만으로 정해지고 OS 를 모른다. 두 화면이 각자 판정하면 한쪽이 틀린다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| 클라우드를 모두 `openai_compatible` 로(그 회사의 OpenAI 호환 주소가 있으면 쓰고, 없으면 프록시를 띄우라고 안내) | Deepgram·ElevenLabs 는 OpenAI 형식 전사 주소가 없고, 있어도 용어 힌트는 그 회사 칸에만 있다. 프록시는 사용자에게 서버 하나를 더 띄우게 한다 |
| 범용 `cloud_stt` 한 종류 + `vendor` 칸 | 위 「근거」 둘째. 갈림이 구현 안으로 숨고 검증이 회사별 키를 거부하지 못한다 |
| 스트리밍 WebSocket 제공자(Deepgram·AssemblyAI·Soniox 실시간) | D-08 의 조각 단위 trait 과 다른 인터페이스. 꼬리 지연은 줄 수 있지만 폴백(조각을 다음 칸으로)·문맥·시험 가짜가 모두 다시 만들어진다. 꼬리 지연이 목표를 넘을 때 따로 연다 |
| AssemblyAI·Soniox 일괄을 폴링으로 | 조각마다 올리기·만들기·묻기(·지우기). 묻는 간격만큼 꼬리 지연이 붙고 10초 시간 제한 안에서 왕복 수가 흔들린다 |
| Google Chirp 3 | 서비스 계정 JSON → OAuth 토큰 교환을 구현해야 하고 키 참조가 문자열 하나라는 약속(규칙 5, D-72 의 `SecretStore`)과 맞지 않는다. 가격·한국어 칸도 확인하지 못했다 |
| Azure fast transcription | 지역 + 키 두 값이 필요하다(`base_url` 에 지역을 담으면 되긴 한다). 가격을 확인하지 못했다. 1 의 둘로 모자랄 때 다시 본다 |
| 새 크레이트 `talkloft-providers`(또는 `talkloft-stt`)로 STT 제공자를 뗌 | `http.rs` 를 두 크레이트가 같이 쓰려면 그것도 떼야 한다. 이름 말고 얻는 것이 없다 |
| 라우팅 전체(이 기기 칸 정책 포함)를 host 로 | host 가 엔진·모델 상태를 알아야 해 D-72 의 금지 의존(transcribe-cpp 없음)을 깬다 |
| 원격 둘 이상을 잇는 체인 + 기기의 상태 확인 | 규칙 11(주기적으로 묻지 않음)과 phase2 의 릴레이 몫. 사용자 결정 3 (b) 는 상태 확인 없이 잇는 것이라 따로 선택지로 둔다 |
| Android 에서 프로필의 `local` 을 「기본 방식 따름」으로 읽음 | 사람이 고른 값을 기기가 다르게 읽는다. 동기화된 같은 프로필이 기기마다 다른 방식으로 돈다 |
| Deepgram 학습 제외를 선택으로 | 종량제는 정가가 같다(2026-03-05 변경 기록). 켜 둘 까닭이 없다 |

## 대가

- 원격 종류가 셋이 되어 설정 검증·화면·평가 캐시 키에 종류별 갈래가 는다.
- 클라우드 둘은 앞 문맥을 받지 않는다. 조각 경계에서 이어지는 낱말·문장의 품질이 Whisper `prompt` 보다 나쁠 수 있다(평가로 본다).
- 클라우드를 고르면 말한 오디오가 내 하드웨어 밖으로 나가고, ElevenLabs 를 기업 요금제 없이 쓰면 그 회사에 기록이 남는다. 화면이 알리지만 막지 않는다.
- 요금이 사용자 계정에 매겨진다. 앱은 사용량을 세지 않는다(통계의 단가 `stats.prices` 는 LLM 몫이다. STT 비용 세기는 이 결정 밖).
- 프로필별 원격(3 a)을 고르면 프로필이 가리키는 원격 제공자의 키도 시작·다시 읽기 때 읽는다(macOS 키체인 허락 창이 그만큼 늘 수 있다).
- 동기화된 `local` 프로필은 Android 에서 받아쓰지 못한다(화면이 알린다).
- `talkloft-llm` 이라는 이름이 STT 제공자 셋을 담는다.

## 구현 나누기

모두 **무음 트랙**이다(스피커·마이크가 필요 없다). 실제 앱의 화면 확인(작업 F)과 키를 쓰는 평가(작업 G)는 사람이 한다 — 워커는 실제 앱을 띄우지 않고 실제 데이터 폴더에 쓰지 않는다(D-53).

| 작업 | 범위 | 앞선 작업 |
| --- | --- | --- |
| A | `talkloft-config`: `SttProviderType` 에 `Deepgram`·`Elevenlabs`, `is_remote()`, 새 키(`language`·`zero_retention`, 위 표의 필수·금지), 검증을 「원격 종류」로 넓힘. 사용자 결정 3 (a) 면 프로필 `stt.remote` 와 그 검증(작업 H 로 나눠도 된다). 설정 스키마 판은 키를 더하기만 하므로 그대로인지 config.md 규칙으로 본다 | — |
| B | `talkloft-llm`: `stt` 모듈 나누기(`openai`·`wav`·`terms`), `http.rs` 의 키 헤더 꼴·바이트 본문 요청, `DeepgramStt`(요청·응답·용어 한도·`vocabulary_sent`·능력·오류 분류). 가짜 HTTP 서버 시험(쿼리의 `keyterm` 반복·인코딩, `mip_opt_out`, 401·429·5xx·연결 실패·모양 다른 응답·1 MiB 상한, 키 헤더가 sensitive) | A |
| C | `ElevenLabsStt`(multipart·`pcm_s16le_16`·`keyterms`·`zero_retention`), 같은 꼴의 시험 | A, B 의 `http.rs`·`terms` |
| D | runtime `Assembly`: `build_remote_stt` 를 세 종류로, 시간 제한 기본값, 키 읽기 대상, 평가 캐시 키(fingerprint·engine), `talkloft eval --stt` 가 새 종류로 도는지 가짜 서버로. 설계 문서(providers.md·config.md·evaluation.md) 고침 | B, C |
| E | host 몫(D-72 작업 A 뒤): `SttSlots`, `RemoteSttSource`(`local` → `no_local_stt`, `remote_first` → 원격만), 연결 확인 요청을 host 로, `SttDisclosure`. 데스크톱 `EngineStt` 가 `SttSlots` 를 쓰도록(동작 그대로, 셸 시험 그대로 통과). ffi 의 설정 읽기에 `SttDisclosure` 레코드(D-72 작업 B 와 순서를 맞춤) | D, D-72 A |
| F | 데스크톱 「음성 인식」 탭: 종류 칸, 클라우드 칸(모델·키 줄·연결 확인·무보존), 전송 표시를 `SttDisclosure` 로, 프로필 편집 화면의 전송 표시. 사용자 결정 3 (a) 면 프로필 「받아쓰기」 탭에 원격 서버 칸(「기본 따름」·제공자 목록). 화면 시험·바인딩 재생성·ko/en 문구(D-70). 실제 앱 확인은 사람 | E(전송 표시), D |
| G | (사람, 자기 키로) 평가: 두 회사 × 용어 실음·뺌 × (Deepgram) `ko`·`multi`, dev 40발화 조건마다 3회 `--no-cache`, 같은 날 이 기기 기준선. 결과로 `vocabulary`·`language` 기본값, `smart_format`, 덤프 지우기 필요 여부를 작은 결정으로 냄. `eval/reports/d73-*.md` 커밋. 비용은 위 「평가」(전부 $1 아래) | D |
| H | (사용자 결정 3 (a)) 프로필 `stt.remote`: 경로 이름 만들기·키 읽기 대상·동기화 보류 시험(D-71 메모리 서버) | A, D |

## 다른 문서에 넣을 문장

확정된 결정 문서(D-08·D-55·D-72)는 고쳐 쓰지 않는다. 확정되면 결정 로그 표의 그 줄 상태 칸에 「D-73에서 보완」을 붙인다. 설계·계획 문서는 작업 D·E·F 가 다음을 넣는다.

- [제공자 인터페이스](../guides/design/providers.md) 「STT 제공자」 첫 항목: 「구현은 넷이다. 이 기기 모델은 `TranscribeCppStt`, 원격은 `OpenAiCompatibleStt`(OpenAI 전사 API 형식)·`DeepgramStt`·`ElevenLabsStt`(아래 「원격 STT 제공자」·「클라우드 STT 제공자」)다.」 그리고 「원격 STT 제공자 (D-55)」 뒤에 새 절 「클라우드 STT 제공자 (D-73)」(이 문서 「결정」 2 의 요청 표·용어 한도·능력·언어).
- 같은 문서 「2단계에서 바뀌는 것」 첫 둘째 항목을: 「클라우드 STT 는 `deepgram`·`elevenlabs` 를 더했다(D-73). 모델 릴레이 제공자, 원격 둘 이상을 잇는 라우팅·상태 확인, 오디오 압축 업로드(Opus)는 D-74 다.」
- 같은 문서 「STT 방식과 체인」 끝: 「경로 해석·칸 풀기(`SttSlots`)·원격 제공자 만들기는 `talkloft-host` 에 있다. 데스크톱 `EngineStt` 는 이 기기 칸만 채우고, Android(`RemoteSttSource`)는 이 기기 칸이 없어 `remote_first` 는 원격만, `local` 은 `no_local_stt` 로 시작하지 않는다(D-73).」
- [설정](../guides/design/config.md) 「config.yaml」 규칙: `type` 목록에 `deepgram`·`elevenlabs`, 「`stt.remote` 는 원격 종류(`openai_compatible`·`deepgram`·`elevenlabs`) STT 제공자여야 한다」, 두 종류의 키(필수 `api_key`, 선택 `model`·`base_url`·`language`·`timeout_ms`·`vocabulary`, ElevenLabs 만 `zero_retention`). 「설정 화면: 음성 인식(STT) 방식」 표에 종류 칸·클라우드 칸, 전송 표시 문장을 `SttDisclosure` 기준으로.
- [평가](../guides/design/evaluation.md) 「채점 도구」 캐시 키 항목: 「클라우드 STT 면 `fingerprint`=`<type>:<base_url>`, `engine`=`<type> keyterm-v1`(+` no-vocab`, +` lang=<값>`)(D-73).」
- [phase2](../guides/plan/phase2.md) 「2단계 로드맵」 2 끝: 「클라우드 STT(Deepgram·ElevenLabs), 프로필별 원격 서버, 라우팅을 host 로 옮기는 범위와 전송 표시는 [D-73](../../adr/d-73-cloud-stt-and-shared-routing.md).」 「서버 역할과 배치」의 「STT 서버 요건: OpenAI 전사 API 형식…」 뒤: 「클라우드 STT 는 그 회사의 API(D-73)로 붙인다.」
- [구현 안내](../guides/implementation-guide.md) 규칙 11 의 「설정한 원격 STT 호출」을 「설정한 원격·클라우드 STT 호출」로, 「원격 STT 연결 확인(누를 때만)」은 그대로.
- [저장소와 크레이트 구조](../guides/design/workspace.md) 크레이트 표의 `talkloft-llm` 줄 「담는 것」에 「클라우드 STT 제공자(Deepgram·ElevenLabs)」, 「2단계에서 더하는 크레이트」의 host 줄에 「STT 경로 해석·칸 풀기·`RemoteSttSource`·`SttDisclosure`(D-73)」.

## 확인할 것

- Deepgram `ko`(단일 언어)가 영어 개발 용어(`useEffect`, `Tauri`)를 영문으로 적는지, 한글 음차로 적는지. `multi` 가 한국어를 받는지(문서가 엇갈림). keyterm 이 한국어 요청에서 실제로 듣는지(작업 G).
- ElevenLabs 가 `language_code=ko` 에서 영어 용어를 영문으로 적는지, 언어를 비우면 한·영 혼용이 나은지(작업 G).
- 두 회사의 최소 과금 길이(요청마다 올림이 있는지). 조각마다 요청이라 조각 수만큼 차이가 난다.
- 클라우드 결과 맨 앞에 실은 용어가 그대로 나오는 일(덤프)이 있는지 작업 G 의 결과로 센다. 있으면 D-55 꼴의 지우기를 더한다.
- Deepgram keyterm 이 사용 기록(usage)에 남는 것: 문서는 `redact_usage=true` 를 말한다. 사전 용어는 사용자 파일이라 가리지 않는 기준(config.md)이지만, 선택 텍스트 용어가 섞이므로 `redact_usage=true` 를 늘 보낼지 작업 B 때 문서로 다시 보고 정한다(작성자 의견: 보낸다).
- 402(잔액 없음)·ElevenLabs 의 할당량 초과 응답을 `Unavailable` 로 두면 사람에게 알리지 않는다. 실제 사용에서 그 일이 보이면 `Auth` 처럼 한 번 알리는 갈래를 다시 본다(분류 표는 LLM 과 같이 쓰므로 함께 본다).
- 꼬리 지연: 12초 조각의 클라우드 응답 시간과 10초 시간 제한이 맞는지(작업 G 의 `stt_ms`). 집 밖 휴대폰 망은 D-75 의 기기 확인.
- Android 에서 프로필 `local` 을 만나는 빈도(동기화된 데스크톱 프로필). 잦으면 Android 화면 안내를 다시 본다(D-75).
- 다시 여는 조건: 두 회사 모두 한국어 혼용에서 지금 원격 whisper(STT CER 21.3%)보다 나쁘면 Soniox(일괄)나 스트리밍 제공자를 다시 연다. 사용자가 Google·Azure 계정을 이미 쓰면 그 종류를 다시 본다.
- D-72 작업 B 의 Android 기본 설정에 `transcribe_cpp` 제공자 칸이 없을 때 `stt.default` 검증(이 기기 모델 필수)과 어떻게 맞출지 — D-72 작업 B 와 이 결정의 작업 A 가 같이 본다.
