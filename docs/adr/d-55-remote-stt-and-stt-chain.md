# D-55 원격 STT 제공자, STT 방식(체인), 원격 LLM 주소

- 상태: 확정 (2026-11-02). 사용자 결정 둘: 설정 화면에 STT 방식 칸과 원격 서버 칸·연결 확인을 둔다(체인 편집기는 만들지 않는다), STT 체인 맨 앞이 원격이면 이 기기 모델은 원격이 실패해 그 칸에 처음 올 때 올린다. 설정 모양·폴백 규칙·요청 모양·`prompt` 조립·시간 제한·평가·원격 LLM 표시는 워커 판단(코디네이터 판정 전). [D-08](d-08-provider-interface.md)을 보완하고 [제공자 인터페이스](../guides/design/providers.md)의 「STT는 프로필마다 제공자 하나, 체인은 2단계」를 대체한다. [D-22](d-22-models.md)(앱 시작 때 기본 모델을 올림), [D-28](d-28-profiles-dictionary-stt-timeout.md)(STT 시간 제한의 기본값), [D-39](d-39-whisper-no-stt-vocabulary.md)(원격 STT에 싣는 용어와 기록), [D-48](d-48-llm-settings-screen.md)(정리 방식 칸의 자체 서버 주소 표시)을 보완한다. [D-53](d-53-two-track-roadmap.md) 무음 순서 3이다.
- 설계: [docs/guides/design/providers.md](../guides/design/providers.md) 「원격 STT 제공자」·「체인과 폴백」, [docs/guides/design/config.md](../guides/design/config.md) 「config.yaml」·「설정 화면: 음성 인식(STT) 방식」·「설정 화면: 정리 방식(LLM)」, [docs/guides/design/models.md](../guides/design/models.md) 「올리기와 준비 운전」, [docs/guides/design/evaluation.md](../guides/design/evaluation.md) 「채점 도구」

## 결정

### 원격 STT 제공자

- STT 제공자 종류에 `openai_compatible`을 더한다. 구현은 `OpenAiCompatibleStt`(`talkloft-llm` 크레이트, HTTP 클라이언트와 오류 분류를 LLM 제공자와 같이 쓴다)이고, OpenAI 전사 API 형식(`POST {base_url}/audio/transcriptions`, multipart)을 쓰는 서버에 붙는다: OpenAI, whisper.cpp `whisper-server`, faster-whisper 기반 서버 등.
- 설정은 `stt.providers.<id>`의 `type: openai_compatible`, `base_url`(필수, 버전 경로까지), `model`(필수, 서버의 모델 이름), `api_key`(선택, `keychain:`·`env:` 참조만), `timeout_ms`(선택, 생략하면 10초), `vocabulary`(선택, 사전 용어를 `prompt`에 싣는가, 생략하면 참)다. `model_path`·`quant`·`device`는 이 종류에 쓰면 오류다.
- 요청: 조각 PCM(16 kHz 모노 f32)을 메모리에서 16비트 PCM WAV로 인코딩해 `file`로 싣고, `model`, `language`(설정에 있을 때), `prompt`(비지 않았을 때), `response_format: json`을 보낸다. 디스크에 쓰지 않는다(규칙 4). 응답은 `text` 문자열이 있는 JSON 객체여야 하고, 빈 `text`는 무음 조각이다.
- 오류 분류·리다이렉트 금지·오류 본문을 읽지 않음·성공 본문 1 MiB 상한·루프백은 프록시 없이·키 헤더(`Authorization: Bearer`)는 `OpenAiCompatibleLlm`과 같다. 키 참조가 있는데 키를 얻지 못했으면 보내지 않고 `Auth`다. 연결 시간 제한 3초를 둔다(넘으면 `Unavailable`, `connect failed`).
- 능력: `vocabulary`는 설정의 `vocabulary`, `context_prompt`는 참, `audio_leaves_device`는 `base_url`이 루프백이 아니면 참이다.

### `prompt` 하나에 용어와 문맥을 싣는 방법

- `prompt` = 용어 부분, 둘 다 있으면 `". "`, 문맥 부분. 머리말(`Glossary:` 등)은 붙이지 않는다.
- 용어 부분: 요청의 용어(빈 것 제외)를 순서대로 `", "`로 잇되 100자를 넘기지 않는 데까지 앞에서부터 통째로 싣는다(우선순위 순 목록이라 앞이 남는다).
- 문맥 부분: `context_prompt`의 끝 120자. 자른 자리가 낱말 가운데면 그 낱말을 뺀다. 공백이 없으면 글자 경계에서 자른다.
- 실제로 실은 용어 수를 결과(`SttResult::vocabulary_sent`)로 알리고, 체인은 트레이스에 그만큼만 남긴다(D-39 「기록은 STT에 실제로 실은 것을 남긴다」).
- 결과 텍스트가 그 요청에 실은 용어 부분(용어 3개 이상)을 그 꼴 그대로 맨 앞에 담으면 지운다. 기준은 D-43과 같고 구분자만 `", "`다.

### STT 방식(체인)

- 기기 설정에 `stt.mode`(`local` | `remote_first` | `remote_only`, 내장 기본값 `local`)와 `stt.remote`(원격 STT 제공자 ID)를 더한다. `stt.default`와 프로필 `stt.provider`는 지금처럼 이 기기 모델(`transcribe_cpp`) 제공자를 가리킨다.

    | `stt.mode` | 화면 | 발화의 STT 체인 |
    | --- | --- | --- |
    | `local` | 이 기기만 | `[이 기기 모델]` |
    | `remote_first` | 원격 먼저, 실패하면 이 기기 | `[stt.remote, 이 기기 모델]` |
    | `remote_only` | 원격만 | `[stt.remote]` |

    「이 기기 모델」은 프로필 `stt.provider`, 없으면 `stt.default`다.
- 검증: `stt.default`·프로필 `stt.provider`가 `transcribe_cpp`가 아니면 오류, `stt.remote`가 `openai_compatible` STT 제공자가 아니면 오류, `stt.mode`가 원격을 쓰는데 `stt.remote`가 없으면 오류다. `stt.mode: local`이면 `stt.remote`는 남아 있어도 쓰지 않는다.
- 방식은 기기 전체 하나다. 프로필마다 방식을 고르지 않는다.
- 폴백은 조각 단위다. 한 조각에서 칸이 실패하면(취소 제외) 그 조각을 다음 칸으로 다시 보내고, 그 발화의 남은 조각은 실패한 칸을 건너뛴다. 다음 발화는 다시 맨 앞부터다. 모든 칸이 실패한 조각이 있으면 지금처럼 발화를 입력하지 않는다.
- STT 칸의 시간 제한은 제공자의 `timeout_ms`, 없으면 종류별 기본값이다: `transcribe_cpp` 60초(D-28 그대로), `openai_compatible` 10초. STT에는 발화 예산이 없다.
- 트레이스: 조각마다 처리한 제공자·모델(`chunks_json`), 실패한 시도와 그 조각 번호(`stt_params_json.failed_attempts`의 `chunk`), 모델 출처와 실은 용어는 마지막으로 성공한 조각 기준(지금 규칙), `utterance.stt_provider`·`stt_model`도 마지막으로 성공한 조각의 것이다.
- `retry_last`는 지금 설정의 방식으로 다시 처리한다(원격을 쓰면 오디오를 다시 보낸다).

### 이 기기 모델을 필요할 때 올리기

- `stt.mode`가 `local`이면 지금처럼 앱 시작 때 `stt.default`를 올린다. 원격을 쓰면 시작 때 올리지 않는다.
- `remote_first`에서 원격이 실패해 이 기기 칸에 처음 오면 그때 올리고 준비 운전한 뒤 전사한다. 올리는 시간은 그 칸의 시간 제한(60초) 안에 든다.
- 원격을 쓰는 동안 올라간 이 기기 모델은 그 모델을 쓴 녹음이 모두 끝나고 `stt.idle_unload_s` 동안 다시 쓰지 않으면 내린다(`local`에서 기본 모델로 되돌리는 규칙의 원격판). 방식을 원격으로 바꿨을 때 쓰는 녹음이 없으면 바로 내린다.
- 녹음 시작: 원격을 쓰면 이 기기 모델이 없거나 쓸 수 없어도 녹음을 시작한다. `remote_first`에서 이 기기 모델을 쓸 수 없으면 그 발화의 체인은 `[stt.remote]`다. 이 판정은 데스크톱 앱의 `SttSource` 구현(`EngineStt`, `shell/ports.rs`)과 runtime이 하고, 받아쓰기 흐름(`dictation/`)은 고치지 않는다.
- 트레이 준비 상태: 원격을 쓸 때 이 기기 모델이 올라가 있지 않은 것은 할 일이 아니다. `remote_first`에서 이 기기 모델이 없으면(받지 않음·검증 안 됨) 할 일로 센다. `remote_only`는 이 기기 모델을 세지 않는다. 원격 서버가 살아 있는지는 확인하지 않는다(규칙 11).

### 설정 화면

- 「음성 인식(STT) 방식」 묶음: 방식(셋 중 하나, `stt.mode`), 원격 서버 주소·모델(처음엔 함께 저장해 `stt.providers.remote`를 만들고 `stt.remote: remote`를 같은 쓰기에서 쓴다, 그 뒤로는 `stt.remote`가 가리키는 제공자를 고친다), 인증 키 사용(`api_key: keychain:remote-stt`, 키는 API 키 칸에서 넣는다), 연결 확인. `timeout_ms`·`vocabulary`는 가져오기로 고친다.
- 「이 기기만」은 `stt.mode` 키를 지운다(내장 기본값을 사용자 값으로 굳히지 않는다).
- 연결 확인은 누를 때만 저장된 설정으로 1초짜리 무음 WAV를 전사 요청 하나로 보낸다(규칙 11). 받아쓴 내용·사전·문맥은 싣지 않고, 응답 텍스트는 버린다.
- 방식이 원격을 쓰고 주소가 루프백이 아니면 「말한 오디오가 <호스트>로 전송된다」를 칸 아래에 보인다.

### 원격 LLM 주소

- `openai_compatible` LLM은 `base_url`에 원격 주소(Tailscale `http://100.x.y.z:11434/v1`, `http://gpu-box.local:1234/v1`)를 그대로 쓸 수 있다. 코드 변경이 없다: 주소 검증은 `http(s)`와 호스트만 보고, 루프백이 아니면 환경 변수 프록시를 따르고 `text_leaves_device`가 참이며, 준비 운전(D-54)은 키 없는 원격 서버도 대상이다.
- 설정 화면 「정리 방식」(D-48)만 고친다: 「로컬 서버 주소」를 「자체 서버 주소(이 기기나 내 서버)」로 부르고, D-46 메모리 경고는 그 주소가 루프백일 때만 보이며, 루프백이 아니면 「받아쓴 텍스트가 <호스트>로 전송된다」를 보인다. 「찾기」는 그대로 이 기기의 두 주소만 본다.

### 평가

- `talkloft eval`은 `--stt <id>`면 그 제공자 하나(원격 ID도 된다), 없으면 앱과 같은 방식으로 체인을 만든다(원격을 쓰면 이 기기 모델은 처음 필요할 때 올린다). 평가는 지금처럼 STT 시간 제한을 두지 않는다.
- STT 캐시 키의 모델 칸은 체인 첫 칸의 것이다. 원격이면 `model`=서버 모델 이름, `fingerprint`=`openai_compatible:<base_url, userinfo·쿼리 제거>`, `engine`=`openai_compatible prompt-v1`(`prompt` 조립 판)이다. 캐시에는 모든 조각을 첫 칸이 처리하고 실패한 시도가 없는 전사만 넣는다. 키 모양이 바뀌지 않아 캐시 형식 판은 그대로다.

### 2단계에 남기는 것

- 동기화 서버, 모델 릴레이, 통합 처리 모드(`PipelineProvider`), 클라우드 STT 전용 제공자(OpenAI 형식이 아닌 API), 여러 원격 서버 라우팅·상태 확인, 오디오 압축 업로드(Opus), 프로필별 STT 방식.

## 근거

- 사용자 결정(2026-11-02): 설정 화면에 방식 칸과 원격 서버 칸·연결 확인을 두고 체인 편집기는 만들지 않는다. 체인 맨 앞이 원격이면 이 기기 모델은 처음 폴백 때 올린다 — 원격 STT를 앞당긴 근거 하나가 16GB 기기의 메모리다(D-53 「근거」).
- `stt.mode`·`stt.remote`를 따로 두는 까닭: 「어느 이 기기 모델을 쓰는가」(기본·프로필별, D-49)와 「원격을 쓰는가」를 한 목록(`stt.chain`)에 섞으면 프로필의 모델 고르기가 목록의 어느 칸을 바꾸는지 규칙이 따로 필요하다. 두 축으로 두면 `stt.default`·`stt.provider`의 뜻이 바뀌지 않아 저장된 값을 옮기지 않는다(규칙 6). 기존 STT 제공자는 모두 `transcribe_cpp`라 새 검증(기본·프로필은 `transcribe_cpp`)에 걸리는 저장된 값이 없다.
- 방식을 기기 전체 하나로 두는 까닭: 받아쓰기 흐름은 `SttSource::chain(제공자 이름)`에 이 기기 모델 이름 하나만 넘기고 프로필을 넘기지 않는다. 프로필별 방식은 그 포트를 바꿔야 하고 `dictation/`은 음성 트랙 몫이다(D-53). 전역 방식은 `SttSource` 구현이 runtime 설정에서 읽어 지금 포트로 된다. `timed_chain`이 칸마다 제공자 ID로 시간 제한을 다시 거므로 여러 칸 체인도 받아쓰기 흐름을 고치지 않고 돈다.
- 남은 조각에서 실패한 칸을 건너뛰는 까닭: 원격이 시간 제한으로 실패하면 조각마다 10초씩 늦어진다. 연결 거부는 수 ms라 손해가 작고, 한 번의 끊김이 그 발화 나머지를 이 기기로 보내는 값은 정확도가 아니라 속도다.
- 원격 시간 제한 10초: 조각은 12초를 넘지 않고(D-13), GPU 서버는 실시간보다 훨씬 빠르다. 60초면 서버가 멈췄을 때 첫 폴백까지 1분을 기다린다. 판단값이고 실제 사용 트레이스로 다시 잰다. 연결 3초: Tailscale 상대가 꺼져 있으면 연결이 응답 없이 걸려, 시간 제한 전체를 기다리지 않고 바로 폴백하게 한다.
- `prompt` 길이: OpenAI 문서와 Whisper 계열 서버(faster-whisper는 `max_length // 2 - 1` 토큰)는 `prompt`의 뒤쪽 224토큰 남짓만 쓰고 앞을 버린다. 토크나이저를 모르므로 글자 수로 미리 잘라 서버의 자르기가 걸리지 않게 하고, 그래도 걸리면 앞(용어)이 먼저 빠지도록 문맥을 뒤에 둔다. Whisper의 `prompt`는 「앞 텍스트」 자리라 소리 바로 앞에 앞 조각의 끝이 오는 것이 자연스럽다. 100·120자는 판단값이다.
- 머리말을 붙이지 않는 까닭: D-39에서 transcribe.cpp가 붙인 ` Glossary:`를 Whisper가 그대로 받아썼다.
- 용어를 기본으로 싣는 까닭: D-39가 원격 제공자에는 넘긴다고 정했다. 원격 서버는 Whisper 계열이 많고 D-39는 Whisper에 용어를 넘길 때 해를 쟀으므로, 제공자마다 `vocabulary: false`로 끌 수 있게 하고 2부의 실제 서버 평가로 다시 잰다(「확인할 것」).
- 연결 확인을 무음 전사로 하는 까닭: `GET /models`는 whisper.cpp 서버에 없다. 전사 요청 하나는 주소·경로·키·모델 이름을 한 번에 확인하고, 모델을 늦게 올리는 서버는 그 요청으로 미리 올린다. 내용이 없어 사용자가 시킨 일 밖의 데이터가 나가지 않는다.
- 원격 LLM: 코드로 확인했다 — `crates/llm`의 `http::base_url`(주소 검증), `http::client`(루프백만 프록시 끔), `OpenAiCompatibleLlm`의 `text_leaves_device`, runtime `Assembly::warm_up_target`. 화면의 메모리 경고는 기기 사양만 보고 주소를 보지 않아, 원격 서버를 쓰는 사용자에게 틀린 경고가 나간다.
- 평가 캐시에 폴백이 섞인 전사를 넣지 않는 까닭: 원격 실패는 망 상태라 재현되지 않는다. 넣으면 한 번의 끊김이 그 뒤 실행에 계속 적중한다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| `stt.chain` 목록(LLM처럼) | 위 근거 둘째. 프로필 모델과 목록 칸의 관계 규칙이 따로 필요하다 |
| 프로필 `stt.provider`가 원격도 가리킬 수 있게 | 프로필의 모델 칸이 「이 기기 모델」과 「원격」을 섞어 고르게 되고, 원격일 때 폴백 모델을 정할 곳이 없다 |
| 조각마다 원격부터 다시 시도 | 원격이 시간 제한으로 실패하면 조각마다 10초씩 늦는다 |
| 원격이 한 번 실패하면 일정 시간 원격을 쓰지 않음 | 시간 값을 정할 근거가 없고, 서버가 돌아온 것을 알 길이 상태 확인뿐이다(규칙 11) |
| 연결 확인을 `GET /models`로 | whisper.cpp 서버에 없다 |
| 이 기기 모델을 앱 시작 때 늘 올림 | 사용자 결정(필요할 때 올림)과 맞지 않고 원격을 쓰는 메모리 이득을 잃는다 |
| 원격 STT의 `audio_leaves_device`를 늘 참 | 이 기기의 `whisper-server`(루프백)는 오디오가 기기를 떠나지 않는다. LLM과 같은 판정이 맞다 |

## 대가

- 첫 폴백 조각은 이 기기 모델을 올리는 시간(Qwen3-ASR-1.7B 수 초)만큼 늦다.
- 원격 서버가 시간 제한으로 실패한 발화는 첫 조각이 10초 더 걸린다.
- 한 번의 일시 실패로 그 발화의 나머지는 이 기기 모델로 간다(그 사이 원격이 살아나도).
- 프로필마다 방식을 고르지 못한다. 예를 들어 메신저만 이 기기로 받아쓰는 구성은 없다.
- 조각마다 제공자가 섞인 발화는 `utterance.stt_provider`가 마지막 조각의 것이다. 섞였는지는 `chunks_json`과 `failed_attempts`로 본다.
- 서버 쪽에서 같은 이름으로 모델을 바꾸면 평가 캐시 키가 모른다(`--no-cache`).
- 연결 3초 제한은 느린 망의 첫 연결을 실패로 볼 수 있다.

## 확인할 것

- 2부: 실제 OpenAI 호환 전사 서버(whisper.cpp `whisper-server`)로 평가 세트를 돌려, 용어를 싣는 것(`vocabulary: true`)과 싣지 않는 것을 D-39와 같은 방법으로 비교한다(용어 끼어듦, 한국어 발화 깨짐, 실행마다 바뀜, STT 용어 정확도). 해가 보이면 `vocabulary` 기본값을 새 결정으로 바꾼다.
- 2부: 같은 서버로 `prompt` 길이(100·120자)에서 서버가 자른다는 경고가 나는지 서버 로그로 본다.
- (음성 트랙, 실제 앱) 원격 먼저 방식으로 받아쓰다 원격 서버를 끄면 첫 조각이 이 기기 모델로 입력되는지, 알약·트레이 상태, `talkloft traces show`의 조각별 제공자.
- 실제 사용 트레이스에서 원격 칸의 `Timeout` 빈도로 10초를 다시 잰다.
- 원격 STT를 쓰는 16GB 기기에서 로컬 LLM 메모리 경고(D-46)가 맞는지는 재지 않았다. 원격만 쓰는 기기의 메모리를 재면 경고 조건을 다시 본다.
