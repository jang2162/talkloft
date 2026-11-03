# 원격 연결 2부 구현 계획 (초안)

- 트랙: 무음 트랙 순서 3([D-53](../../adr/d-53-two-track-roadmap.md)). 워크트리 `.worktrees/talkloft/silent-remote`, 브랜치 `jang2162/silent-remote`.
- 결정: [D-55](../../adr/d-55-remote-stt-and-stt-chain.md). 설계 원본: [providers](../../guides/design/providers.md) 「원격 STT 제공자」·「STT 방식과 체인」, [config](../../guides/design/config.md) 「config.yaml」·「설정 화면: 음성 인식(STT) 방식」·「설정 화면: 정리 방식(LLM)」, [models](../../guides/design/models.md) 「올리기와 준비 운전」, [evaluation](../../guides/design/evaluation.md) 「채점 도구」.
- 이 문서는 1부(설계) 시점의 계획이다. 설계와 다르게 해야 하면 코드부터 바꾸지 않고 코디네이터에게 묻는다.

## 고치지 않는 파일

`apps/desktop/src-tauri/src/dictation/`, `crates/core/src/preview.rs`, `apps/desktop/ui/src/preview/`, `docs/guides/design/floating-ui.md`, `docs/guides/design/selection-context.md`(음성 트랙 몫). 이 계획은 `dictation/`을 고치지 않고 된다: 받아쓰기 흐름은 `assembly.stt_provider_name(profile)`(runtime)이 낸 문자열로 `SttSource::chain`을 부르고, `timed_chain`이 칸마다 `Assembly::stt_timeout(제공자 ID)`로 시간 제한을 다시 건다. 그 문자열을 프로필의 방식이 담긴 「STT 경로 이름」(`remote>local`)으로 넓히면 프로필별 방식과 여러 칸 체인이 그대로 돈다. `stt_provider_name`의 시그니처(`&'a str` 반환)를 바꾸지 않는다 — 경로 이름은 `Assembly`가 구성을 만들 때 미리 만들어 둔다. 고쳐야 할 것이 나오면 멈추고 「음성 트랙 넘김」으로 보고한다.

## 작업 순서

| # | 작업 | 고칠 파일(예상) |
| --- | --- | --- |
| 1 | 설정: `SttProviderType::OpenaiCompatible`, STT 제공자 필드(`base_url`·`api_key`·`vocabulary`), `stt.mode`(`SttMode`, 기본 `local`)·`stt.remote`, 프로필 `stt.mode`(선택). 검증(종류별 필드, `stt.default`·프로필 `stt.provider`는 `transcribe_cpp`, `stt.remote`는 원격 종류, 기기나 어느 프로필이 원격 방식인데 `stt.remote` 없음, 원격 경로 이름이 STT 제공자 ID와 같음, 평문 키 거부는 지금 규칙). JSON Schema. 기본 YAML에 config.md와 같은 주석 줄(값은 그대로). 진단 사본·`config.snapshot.yaml`의 URL 가림이 STT 제공자 주소에도 걸리는지 | `crates/config/src/config_file.rs`, `validate*.rs`, `crates/config/defaults/*.yaml`, `crates/config/tests/` |
| 2 | 원격 STT 제공자 `OpenAiCompatibleStt`: 메모리 WAV 인코딩, multipart 요청, `prompt` 조립(용어 100자 앞에서·문맥 끝 120자·낱말 경계), 실은 용어 수, 용어 덤프 지우기(`", "`), 오류 분류(`http.rs` 공유), 연결 3초, 키 헤더, 루프백 프록시 끔. 연결 확인 함수(무음 1초, 20초 제한, 결과 분류). `reqwest`의 `multipart` 기능이 워크스페이스 의존에 없으면 루트 `Cargo.toml`에서 켠다(규칙 16) | `crates/llm/src/stt.rs`(새), `crates/llm/src/http.rs`, `crates/llm/src/lib.rs`, `crates/llm/tests/stt.rs`(새), `Cargo.toml` |
| 3 | core: `SttResult::vocabulary_sent`와 체인이 실은 용어를 그만큼 자름. `StreamingTranscriber`가 세션 안에서 실패한 칸을 건너뜀(`SttChain::transcribe`에 건너뛸 제공자 ID 집합). 트레이스 `failed_attempts`의 `chunk` | `crates/core/src/stt.rs`, `chain.rs`, `transcriber.rs`, `trace.rs`, 각 `tests` |
| 4 | runtime: `Assembly`가 원격 STT 제공자를 만든다(기기나 어느 프로필이 원격 방식일 때만 키를 읽고 키 문제 목록에 넣음). 구성을 만들 때 기본·프로필마다 STT 경로 이름을 만들어 두고 `stt_provider_name`이 그것을 빌려 줌(시그니처 그대로). 경로 해석 `Assembly::stt_route(경로 이름)`(그 이름의 제공자 먼저, 없으면 `>`로 나눠 원격 + `transcribe_cpp`). 기본 경로의 방식(시작 때 올리기·되돌리기·준비 상태가 씀). `stt_timeout`의 종류별 기본값(`DEFAULT_REMOTE_STT_TIMEOUT` 10초). `SystemInfo`의 STT 줄 | `crates/runtime/src/assembly.rs`, `stt.rs`, `diagnostics`·`system_info` 쪽 |
| 5 | 데스크톱 셸: `EngineStt::chain(경로 이름)`이 `stt_route`로 풀어 체인(원격 + 지연 올리기 `LazyStt` / 원격만 / 지금처럼). `remote_first`에서 이 기기 모델을 쓸 수 없으면 원격만. `load_default`는 기본 방식이 `local`일 때만, 설정이 바뀌면 기본 방식도 비교. 기본 방식이 원격이면 되돌리기 = 내리기, 기본 방식을 원격으로 바꾸면 쓰는 녹음이 없을 때 바로 내림. 준비 상태는 기본 경로로(`ModelState`에 「필요할 때 올림」, 할 일 판정) | `apps/desktop/src-tauri/src/shell/ports.rs`, `shell/mod.rs`, `shell/idle.rs`, `readiness.rs` |
| 6 | 설정 화면 백엔드: 「음성 인식(STT) 방식」 값·쓰기(기본 `stt.mode` 지움·씀, 자기 방식 프로필 목록, 원격 제공자 만들기, 칸별 쓰기, 키 사용), 연결 확인 명령, API 키 칸에 `stt.remote` 참조. 프로필 편집의 STT 방식 칸(「기본 방식 따름」은 지움, 셋은 값, 원격 서버 없으면 화면 단계 오류). 「정리 방식」의 메모리 경고·전송 표시를 주소로 가름 | `apps/desktop/src-tauri/src/settings_screen/stt.rs`(새), `profiles.rs`, `llm.rs`, `commands.rs`, `lib.rs`, 바인딩 재생성 |
| 7 | 설정 화면 UI: STT 방식 묶음(기본 방식과 자기 방식 프로필 목록), 전송 표시, 연결 확인 결과 문구, 「원격만」·「원격 먼저」 안내, 프로필 편집의 STT 방식 칸과 모델 칸 안내, 「정리 방식」 문구 | `apps/desktop/ui/src/settings/`(새 `SpeechInput.tsx` 등, `Cleanup.tsx`, `Profiles.tsx`, `logic.ts`, 시험) |
| 8 | 평가: `--stt <원격 ID>`, 프로필 체인(원격 + 지연 올리기), 실패 칸 건너뛰기(core가 함), 캐시 키(첫 칸, 원격 키 칸), 폴백이 섞인 전사는 넣지 않음, `items.jsonl`의 조각별 제공자·실패 시도, `summary.md` 머리의 STT 체인 | `crates/eval/src/pipeline.rs`, `cache.rs`, `record.rs`, `apps/cli/src/eval/pipeline.rs` |
| 9 | 문서 대조: 구현이 설계와 갈린 곳이 있으면 설계를 고치지 말고 보고한다. `eval/README.md`에 원격 STT로 돌리는 법 | `eval/README.md` |

1~4는 순서대로, 5~8은 4 뒤에 서로 겹쳐도 된다(같은 파일을 만지지 않는다).

## 시험 계획

가짜 HTTP 서버는 `wiremock`(이미 `talkloft-llm` 개발 의존)이다.

| 대상 | 시험이 보는 것 |
| --- | --- |
| 요청 모양 | `POST {base_url}/audio/transcriptions`, multipart 필드 `file`(이름 `audio.wav`, `audio/wav`, RIFF 헤더·16 kHz·모노·16비트·샘플 수), `model`, `language`(있을 때만), `prompt`(비었으면 없음), `response_format=json` |
| WAV 인코딩 | 알려진 PCM(0, 0.5, -1, 1.5 클립)이 기대 바이트가 된다. 디스크에 쓰지 않는다(임시 폴더를 감시하지 않고, 인코더가 `Vec<u8>`만 내는 꼴로 못 박는다) |
| `prompt` 조립 | 용어만·문맥만·둘 다, 용어 100자 경계(통째 단위, 앞 우선), 문맥 끝 120자와 낱말 경계·공백 없는 문맥, 빈 용어 제외, `vocabulary: false`면 용어 없음, `vocabulary_sent` |
| 응답 | `{"text": "…"}` 성공, 빈 `text`는 성공·빈 조각, `text` 없음·문자열 아님·JSON 아님은 `InvalidOutput`, 1 MiB 넘음 |
| 오류 분류 | 401·403 `Auth`, 404·413·429·5xx·3xx `Unavailable`(리다이렉트를 따라가지 않음), 연결 거부 `Unavailable`, 응답하지 않는 서버는 체인 시간 제한에 `Timeout`, 오류 본문을 읽지 않음 |
| 키 | 참조 없으면 `Authorization` 없음, 있으면 `Bearer`, 참조가 있는데 키가 없으면 요청 없이 `Auth` |
| 덤프 지우기 | 실은 용어 3개 이상의 `", "` 꼴만 맨 앞에서 지움, D-43의 지우지 않는 꼴 |
| 체인 | `[remote, local]`에서 원격 5xx → 그 조각이 local로, 다음 조각은 원격을 부르지 않음(가짜 서버의 받은 요청 수), 다음 세션은 다시 원격부터. 원격 시간 제한 → local. 모두 실패 → 입력 안 함. 취소는 건너뛰기에 넣지 않음. 트레이스 `chunks_json`의 조각별 제공자, `failed_attempts`의 `chunk`, 실은 용어가 `vocabulary_sent`만큼 |
| 설정 | 새 필드 읽기·검증 오류(키 경로), 기기나 프로필(꺼진 프로필 포함)이 원격 방식인데 `stt.remote` 없음, 원격 경로 이름이 STT 제공자 ID와 같음, `stt.default`가 원격 종류, 원격 종류에 `quant`, 내보내기·가져오기 왕복, 기존 설정 DB 값이 그대로 읽힘 |
| runtime | 기본·프로필의 경로 이름(`local` → 이 기기 ID 그대로, `remote_first` → `remote>local-x`, `remote_only` → `remote`, 프로필 `stt.mode`가 기본을 덮어씀, 프로필 `stt.provider`가 이 기기 쪽), `stt_route`가 경로 이름을 칸으로 풂(`>`가 든 제공자 ID는 그 이름이 먼저), 기기나 어느 프로필이 원격 방식일 때만 원격 키를 읽음(키 읽기 횟수), 종류별 시간 제한 기본값 |
| 데스크톱 셸 | 받아쓰기 시험(`dictation/tests.rs`)이 고치지 않은 채 통과(기본 설정의 경로 이름은 지금 이름과 같다). `EngineStt::chain`: `local`은 지금과 같음(모델 없으면 `NotStarted`), `remote_first`+모델 있음 → 두 칸이고 이 기기 칸은 부르기 전 올리지 않음, `remote_first`+모델 없음 → 원격 한 칸이고 `NotStarted`가 아님, `remote_only` → 원격 한 칸. 기본이 `local`이고 한 프로필만 원격 먼저일 때 그 프로필 녹음은 두 칸이고 기본 모델은 그대로 올라가 있음. 기본이 원격이고 한 프로필만 `local`일 때 그 프로필 녹음은 첫 전사에서 모델을 올림. `load_default`가 기본 원격 방식에서 아무것도 올리지 않음. 되돌리기가 기본 원격 방식에서 내림. 준비 상태 할 일 판정(기본 경로만) |
| 설정 화면 | 기본 방식 ↔ `stt.mode`(「이 기기만」은 키 지움), 자기 방식 프로필 목록, 프로필 방식 ↔ 프로필 `stt.mode`(「기본 방식 따름」은 지움, 「이 기기만」은 `local`을 씀), 원격 제공자 만들기(이름 겹치면 `remote-2`), 원격 없이 원격 방식 고르기는 화면 단계 오류, 키 사용 켜고 끄기, 연결 확인 결과 분류(가짜 서버), 「정리 방식」 메모리 경고·전송 표시가 주소의 루프백 여부를 따름. UI는 상태 → 문구 로직 시험 |
| 평가 | 원격 제공자로 도는 파이프라인(가짜 `PipelineEnv`), 캐시 키 원격 칸, 폴백이 섞인 전사를 넣지 않음, 첫 칸만 쓴 전사는 넣고 다시 적중 |
| 누출 | runtime 조립 카나리아(`pipeline_canary.rs`)에 원격 STT 가짜 서버를 넣어, 카나리아가 든 문맥이 `prompt`로 나가도 로그 파일에 없음 |

## 구분력 실증 대상

수정을 되돌리면 시험이 떨어지는지 구현자와 리뷰어가 각각 보인다.

- 실패 칸 건너뛰기를 빼면 「다음 조각은 원격을 부르지 않음」이 떨어진다.
- `prompt`에서 문맥을 앞에 두거나 용어를 뒤에서 자르면 조립 시험이 떨어진다.
- 루프백에서 프록시를 끄지 않으면 프록시 시험(`HTTP_PROXY`를 가짜로 둔 시험, LLM 쪽에 있는 꼴)이 떨어진다.
- 리다이렉트를 따라가면 3xx 시험이 떨어진다.
- `remote_first`에서 모델 없음을 `NotStarted`로 두면 셸 시험이 떨어진다.
- `stt_provider_name`이 프로필 `stt.mode`를 보지 않으면(기본 방식만 쓰면) runtime 경로 이름 시험이 떨어진다.
- `stt_route`가 정확한 제공자 ID를 먼저 찾지 않으면 `>`가 든 ID 시험이 떨어진다.
- 원격 방식에서 `load_default`가 모델을 올리면 셸 시험이 떨어진다.
- 폴백이 섞인 전사를 캐시에 넣으면 평가 캐시 시험이 떨어진다.
- `vocabulary_sent`를 무시하면 트레이스의 실은 용어 시험이 떨어진다.

## 실제 원격 서버로 평가하기

평가 오디오는 `~/talkloft-eval-audio`(저장소 밖)다. 검증 서버는 사용자 결정으로 이 맥의 whisper.cpp `whisper-server`(`brew install whisper-cpp`, 모델은 저장소 밖 `~/talkloft-remote-stt`)다. 후보와 비교:

| 후보 | 설치 | 비고 |
| --- | --- | --- |
| whisper.cpp `whisper-server` (권장) | `brew install whisper-cpp` 뒤 `which whisper-server`로 확인. 없으면 소스 빌드: `git clone https://github.com/ggml-org/whisper.cpp && cmake -S whisper.cpp -B whisper.cpp/build && cmake --build whisper.cpp/build -j --config Release`(바이너리 `build/bin/whisper-server`). 모델 `ggml-large-v3-turbo-q8_0.bin`(약 874 MB)을 `https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q8_0.bin`에서 저장소 밖(예: `~/talkloft-remote-stt/`)에 받는다 | Metal로 돈다. 기본 경로가 `/inference`라 `--inference-path /v1/audio/transcriptions`를 준다. `model` 필드는 무시한다. 요청을 하나씩 처리한다 |
| faster-whisper 기반 서버(speaches) | Docker `ghcr.io/speaches-ai/speaches:latest-cpu` | 맥에서는 CPU만 써 느리다(조각 10초 시간 제한에 걸릴 수 있다). 프로토콜 확인용 보조 |

실행(포트는 이 워크트리 전용으로 고른다. 띄우기 전에 `lsof -nP -iTCP:<포트> -sTCP:LISTEN`으로 비었는지 본다):

```bash
whisper-server -m ~/talkloft-remote-stt/ggml-large-v3-turbo-q8_0.bin \
  --host 127.0.0.1 --port 18178 --inference-path /v1/audio/transcriptions -l ko
```

- 루프백 서버라 `audio_leaves_device`는 거짓이다. 프로토콜·`prompt`·폴백·지연은 그대로 확인된다.
- 설정 폴더: 실제 데이터 폴더에 쓰지 않는다(D-53). `talkloft settings export --output <scratchpad>/eval-config`는 읽기만 하므로 된다. 그 폴더 `config.yaml`에 `stt.providers.remote`(`type: openai_compatible`, `base_url: http://127.0.0.1:18178/v1`, `model: whisper-large-v3-turbo`)를 더하고, 조건마다 폴더를 나눈다: 「용어 실음」(`vocabulary: true`), 「용어 뺌」(`vocabulary: false`). `llm.chain`과 프로필 `llm.chain`은 비운다(STT만 본다).
- 서버가 `language` 필드를 따르는지 먼저 한 번 본다(`-l ko`를 빼고 `language=ko`로만 보내 한국어가 나오는지).
- 돌리기(번들 밖 CLI면 `TALKLOFT_SILERO_MODEL`을 준다):

```bash
export TALKLOFT_EVAL_AUDIO=~/talkloft-eval-audio
for cond in vocab-on vocab-off; do
  for i in 1 2 3; do
    cargo run -p talkloft -- eval --split dev --stt remote --config-dir <scratchpad>/$cond --no-cache --run-id remote-$cond-$i
  done
done
cargo run -p talkloft -- eval --split dev --stt local-whisper --config-dir <scratchpad>/vocab-on --run-id local-whisper-baseline
```

- 보는 것(D-39와 같은 세는 법): 사전 단어 끼어듦, 한국어 발화 깨짐(정규화 CER 0.5 이상), 실행마다 바뀐 항목, STT CER, STT 용어 정확도, 덤프를 지운 조각 수. 이 기기 whisper-large-v3-turbo(용어를 받지 않음, D-39)와 같은 모델이라 차이는 원격 경로와 `prompt` 꼴에서 온다. 해가 보이면 `vocabulary` 기본값을 새 결정으로 바꾸자고 보고한다.
- 서버 로그에서 `prompt`가 잘렸다는 경고가 나는지 본다(100·120자 판단값의 확인).
- 폴백: `stt.mode: remote_first`인 폴더로 서버를 끈 채 `--realtime` 몇 발화를 돌려 모든 발화가 이 기기 모델로 끝나고 첫 조각만 모델 올리기만큼 늦은지, `items.jsonl`의 조각별 제공자·실패 시도를 본다.
- 결과 요약은 판단 기록에 적고, 결정에 쓴 실행이면 `summary.md`를 `eval/reports/`에 커밋한다.

## dev 평가(D-47·D-53)

하지 않는다. 기본 설정을 바꾸지 않는다: `stt.mode`의 내장 기본값은 `local`이고 기본 YAML에는 주석 줄만 더한다(저장되는 값이 같다). 그래서 기본 설정의 받아쓰기·정리 결과는 바뀌지 않는다. 바뀌는 코드 경로 중 기본 설정에서 도는 것은 core의 실패 칸 건너뛰기와 `vocabulary_sent`인데, 칸이 하나인 체인에서는 건너뛸 다음 조각이 같은 칸뿐이다 — 이 기기 칸이 실패한 조각은 지금도 발화를 끝내므로 결과가 같다. 기본 설정의 STT 경로 이름은 이 기기 모델 ID 그대로라 받아쓰기 흐름에 넘어가는 이름도 같다. 이 판단과 근거를 판단 기록에 적는다.

## 음성 확인 묶음(음성 트랙에 넘길 것)

- 기본은 이 기기만, 한 프로필만 원격 먼저로 둔 채 두 프로필로 번갈아 받아써 각 발화의 조각별 제공자가 맞는지(`talkloft traces show`).
- 원격 먼저 방식으로 받아쓰다 원격 서버를 끄면 첫 조각이 이 기기 모델로 입력되는지, 알약에 「모델 준비 중」이 뜨지 않는지, 트레이 준비 상태.
- 원격만 방식에서 모델을 받지 않은 기기의 첫 실행·트레이 상태.
- 설정 화면 「음성 인식(STT) 방식」의 연결 확인·전송 표시(소리 없이 되는 부분은 무음 트랙에서 개발 서버로 본다, 앱 화면 확인은 사용자에게 먼저 묻는다).

## 열린 것

- 프로필마다 다른 원격 서버는 이번 범위 밖이다(`stt.remote`는 기기에 하나, D-55 「대가」).
- 원격 시간 제한 10초·연결 3초·`prompt` 100·120자·연결 확인 20초는 판단값이다. 실제 사용 트레이스와 위 평가로 다시 잰다.
