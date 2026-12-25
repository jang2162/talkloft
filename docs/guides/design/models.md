# 모델 관리 (D-22)

- 상태: 확정 (2026-10-10)
- 관련 결정: [D-22](../../adr/d-22-models.md), [D-32](../../adr/d-32-dev-build-silero.md), [D-30](../../adr/d-30-recording-pipeline.md), [D-04 Handy 부품](../../adr/d-04-handy-reuse.md), [D-05 STT 모델](../../adr/d-05-stt-model.md), [D-44 기본 STT 모델](../../adr/d-44-stt-default-qwen3-asr.md), [D-55 원격 STT](../../adr/d-55-remote-stt-and-stt-chain.md), [D-21 크레이트 구조](workspace.md)
- 참고: Handy `catalog/catalog.json`(버전 2, 2026-08-17 생성), transcribe.cpp `catalog/*.json` (main, 2026-10-08)

STT 모델 목록은 앱 안에 넣어 두고(카탈로그), 모델 파일은 사용자가 고를 때만 Hugging Face의 고정된 리비전에서 받아 sha256으로 검증한다. 앱이 몰래 네트워크로 목록을 받아 오지 않고, 같은 앱 버전이면 같은 모델 파일을 쓰므로 평가 결과도 재현된다. 로컬 LLM은 Ollama 같은 서버가 관리하므로 앱은 연결과 모델 존재만 확인한다.

## 카탈로그

개발자가 생성 스크립트(`crates/engine/catalog/generate.py`)로 `crates/engine/catalog/catalog.json`을 만들어 커밋하고, `talkloft-engine`이 그 파일을 실행 파일에 넣는다(`include_str!`). 빌드 때 만들지 않는다. 앱 업데이트 때만 바뀐다.

| 필드 | 예 (whisper-large-v3-turbo) | 설명 |
| --- | --- | --- |
| `id` | `whisper-large-v3-turbo` | 설정(D-09)의 `stt.providers.*.model`에 쓰는 이름 |
| `repo` | `handy-computer/whisper-large-v3-turbo-gguf` | Hugging Face 저장소 |
| `revision` | `5eaf945c79…`(커밋 해시 전체) | 받을 리비전. 브랜치 이름이 아니라 커밋으로 고정 |
| `files[]` | `{quant: Q8_0, filename, size_bytes: 886MB, sha256}` | 양자화별 파일 |
| `default_quant` | `Q8_0` | 기본 양자화 |
| `license` | `apache-2.0` | 설정 화면에 표시 |
| `languages`, `capabilities` | `ko` 포함, vocabulary·context prompt 지원 | 프로필 검증과 기능 표시. 엔진이 받는 기능 그대로다. Whisper는 `vocabulary`가 참이어도 STT에 용어 목록을 넘기지 않는다(D-39) |
| `recommended` | 기본 / 저사양 / 실험 | 첫 실행 추천에 사용. D-44로 Qwen3-ASR-1.7B가 기본, whisper-small이 저사양(`low_spec`)이고 whisper-large-v3-turbo는 비어 있다 |

카탈로그의 모델(D-05, 기본은 D-44):

| 모델 | Q8_0 크기 | 용도 |
| --- | --- | --- |
| Qwen3-ASR-1.7B | 2.19 GB | 기본 |
| whisper-large-v3-turbo | 886 MB | 고를 수 있는 선택지(추천 없음) |
| whisper-small | 270 MB | 저사양·CPU 전용 대체 |

- 카탈로그 생성 스크립트는 Handy 카탈로그(Handy 저장소의 `src-tauri/src/catalog/catalog.json`, 가져온 코드와 같은 커밋)에서 위 모델만 골라 우리 형식으로 바꾼다. 세 모델 모두 Handy 카탈로그에 리비전·sha256과 함께 있다. 스크립트는 네트워크를 쓰지 않는다. 입력은 `https://raw.githubusercontent.com/cjpais/Handy/<Handy 커밋>/src-tauri/src/catalog/catalog.json` 파일 하나만 받아 쓴다. 생성기를 고쳐 돌리기 전에 고치지 않은 생성기의 출력이 커밋된 `catalog.json`과 같은지 먼저 본다.
- sha256이 없는 파일은 카탈로그에 넣지 않는다. 해시는 Handy 카탈로그의 것을 그대로 옮긴다.
- 기본 양자화는 세 모델 모두 `Q8_0`이다(위 표의 크기 기준). Handy는 Qwen3-ASR-1.7B의 기본을 `Q5_K_M`으로 두지만 따르지 않는다.
- 설정의 `model`(카탈로그 ID)과 `quant`는 대소문자를 가리지 않고 카탈로그와 맞춘다(`qwen3-asr-1.7b` = `Qwen3-ASR-1.7B`, `q8_0` = `Q8_0`).
- VAD 모델(Silero VAD v4, 약 1.8 MB, MIT)은 앱이 실행 중에 받지 않는다. 앱 번들 빌드가 받아 앱 리소스에 넣는다(Handy와 같음). Earshot은 모델 파일이 필요 없다.
    - 파일은 `silero_vad_v4.onnx`(1,807,522 바이트, sha256 `a35ebf52fd3ce5f1469b2a36158dba761bc47b973ea3382b3186ca15b1f5af28`, Handy `src-tauri/resources/models/`)다. 모델 파일은 저장소에 커밋하지 않는다.
    - 받는 길은 하나다(D-32). `scripts/fetch-silero-vad.sh`가 고정 주소에서 받아 위 sha256을 확인한다. 이 파일을 요구하는 것은 앱 번들 빌드(`pnpm --dir apps/desktop/ui bundle`)뿐이다. 번들 빌드는 번들 전용 Tauri 설정 `apps/desktop/src-tauri/tauri.bundle.conf.json`으로 이 스크립트를 부르고, 받은 파일을 Tauri 리소스에 넣는다. 그래서 `cargo build`·`cargo test`·`tauri dev`는 이 파일 없이 돈다. 개발 빌드와 시험은 같은 스크립트로 받아 `TALKLOFT_SILERO_MODEL`로 준다(스크립트가 끝에 그 줄을 안내한다).
    - 스크립트는 `bash`로 돈다. Windows 번들 빌드에서는 PATH에서 Git Bash의 `bash`가 WSL의 `bash`보다 앞에 있어야 한다(WSL의 `bash`로는 돌리지 않는다). 출처·라이선스(MIT)·sha256은 `THIRD_PARTY_NOTICES.md`에도 적는다.
    - runtime은 환경 변수 `TALKLOFT_SILERO_MODEL` → 앱 리소스 폴더 → 실행 파일(링크를 따라간 실제 위치) 옆과 macOS 번들 `Contents/Resources/` 순으로 찾는다. CLI는 앱 번들 안 실행 파일의 심볼릭 링크라 셋째 길로 찾는다. 개발 빌드(`cargo run -p talkloft`)는 번들이 없으므로 환경 변수로 준다.
    - Silero 파일이 없으면 마이크를 열기 전에 `MissingSileroModel` 오류로 알린다. 앱은 이것을 트레이 준비 상태의 할 일로 세고, 녹음 단축키를 누르면 녹음 알약에 녹음할 수 없다는 알림을 보인다. `talkloft eval`은 첫 발화를 돌리기 전에 멈춘다. 모델 파일 없이 돌리려면 `vad.backend: earshot`으로 바꾼다.

## 받기

```mermaid
flowchart LR
    pick[사용자가 모델 선택] --> space{디스크 여유<br/>크기 × 1.1 이상?}
    space -- 아니오 --> warn[중단하고 알림]
    space -- 예 --> dl["HF에서 받기<br/>repo/resolve/revision/filename"]
    dl --> part["models/id/filename.part<br/>(이어받기 가능)"]
    part --> check{크기와 sha256 일치?}
    check -- 예 --> mv[원래 이름으로 바꿈] --> ready[사용 가능]
    check -- 아니오 --> del[.part 삭제, 한 번 다시 받기]
```

- 주소는 `https://huggingface.co/{repo}/resolve/{revision}/{filename}`이다. 리비전을 커밋으로 고정하므로 저장소가 바뀌어도 같은 파일을 받는다.
- 이어받기: HTTP `Range`로 `.part` 파일에 이어 쓴다. 30초 동안 데이터가 없으면 끊고 다시 시도한다(최대 3회). 「3회」는 데이터를 하나도 받지 못한 시도가 연달아 3번이면 그 주소를 포기한다는 뜻이고, 데이터를 받은 시도가 있으면 횟수를 처음부터 다시 센다. 4xx(429 제외)는 다시 시도해도 같으므로 바로 다음 주소로 간다. 서버가 `Range`를 무시하고 200을 주면 비우고 처음부터, 416이면 비우고 다시 받는다.
- 디스크 여유는 이어받기면 남은 크기 × 1.1로 잰다.
- 검증: 받은 뒤 크기와 sha256이 카탈로그와 같아야 쓴다. 다르면 지우고 한 번 다시 받고(`Range` 없이), 또 다르면 오류로 알리고 원래 이름 파일과 `.part`를 남기지 않는다.
- 같은 파일을 앱과 CLI가 동시에 받지 않게 `<filename>.lock`을 잠근다. 이미 받는 중이면 `Busy` 오류다. 받아 둔 파일 확인도 잠금을 잡은 뒤에 한다. 잠금 파일은 받은 뒤에도 지우지 않는다(지우면 그 파일을 이미 연 쪽과 새로 만든 쪽이 서로 다른 파일을 잠가 함께 받는다).
- 대체 주소: 기본은 Hugging Face만 쓴다. Handy의 미러(`blob.handy.computer`)는 Handy가 운영하는 서버라 기본값으로 쓰지 않는다. 사용자가 `models.mirrors`에 직접 넣은 주소만 Hugging Face가 실패한 뒤 차례로 시도하고, 같은 sha256 검증을 거친다. 파일 주소는 `{mirror}/{repo}/{revision}/{filename}`(Handy 미러와 같은 정적 배치)이다.
- 프록시는 OS 설정을 따른다.
- 받는 동안에도 앱의 다른 설정을 계속할 수 있다. 진행률은 설정 창과 트레이 메뉴에 보인다.
- 설정 창 모델 카드의 받기는 받기가 끝나 검증된 뒤에 쓰는 모델을 바꾼다. 실패·멈춤이면 바꾸지 않고, 받는 동안 다른 모델을 골랐으면 덮지 않는다([D-86](../../adr/d-86-download-then-switch-model.md)).

## 저장과 정리

| 항목 | 내용 |
| --- | --- |
| 위치 | 데이터 폴더(D-09)의 `models/<id>/<filename>`. 앱과 CLI가 같은 폴더를 쓴다 |
| 검증 기록 | 받기·검증이 sha256을 확인한 파일 옆에 `<filename>.verified`(sha256 전체와 크기)를 남긴다. 확인에 실패하거나 파일이 없으면 지운다 |
| 목록 | 설정 창 기본 설정 「음성 인식」 탭의 모델 카드 자리(D-68). 받은 모델, 크기, 양자화, 사용 중인 프로필, 삭제는 D-68 이 그리지 않은 칸이라 지금 설계대로 그 자리에 둔다 |
| 삭제 | 어느 프로필도 쓰지 않을 때만. 쓰는 프로필이 있으면 그 프로필 이름을 보여 주고 막음 |
| 직접 넣은 모델 | 설정에 `model_path`로 GGUF 파일 경로를 지정할 수 있다. 경로는 절대 경로로 저장한다: 설정 화면에서 고른 파일은 늘 절대 경로이고, 가져오는 YAML의 `~`는 홈 폴더로 펼치며 상대 경로는 거부한다([설정](config.md) 「config.yaml」). 그래서 앱과 CLI가 같은 파일을 본다. 카탈로그 밖 모델은 sha256 검증 없이 쓰고, GGUF 헤더로 기능을 확인한다. 설정 화면에 "검증되지 않은 모델"로 표시 |

## 올리기와 준비 운전

- 카탈로그 모델은 검증 기록이 지금 카탈로그의 sha256·크기와 같고 파일 크기도 같을 때만 올린다. 2 GB 파일을 올릴 때마다 해시하지 않으려는 것이고, 기록이 다르거나 없으면 올리지 않고 `talkloft models verify`나 다시 받기를 안내한다(리비전이 바뀐 카탈로그, 손으로 넣은 파일이 여기 걸린다). 검증 뒤 같은 이름·크기로 내용만 바뀐 파일은 이 확인이 잡지 못하고 `talkloft models verify`가 잡는다.
- 앱이 시작되면 기본 STT 모델을 백그라운드로 올린다(`engine_supervisor`, D-16의 모델 교체 정책). 기본 STT 방식(기기 설정 `stt.mode`, D-55)이 원격을 쓰면 시작 때 올리지 않는다. 프로필의 방식(프로필 `stt.mode`)은 시작 때 올리기를 바꾸지 않는다. 설정이 바뀌어 기본 모델이나 기본 방식이 달라졌을 때도 같은 규칙으로 올리거나 올리지 않는다.
- 원격을 쓰는 방식(그 발화의 프로필 `stt.mode`, 없으면 기기 설정)에서 이 기기 모델은 필요할 때 올린다. 「원격 우선」에서 원격이 실패해 이 기기 칸에 처음 오면 그때 그 발화의 이 기기 모델(프로필 `stt.provider`, 없으면 `stt.default`)을 올리고 아래 준비 운전을 한 뒤 전사한다. 올리기와 준비 운전은 그 칸의 시간 제한(`transcribe_cpp` 60초) 안에 들고, 첫 폴백 조각은 그만큼 늦다. 그 발화의 다음 조각과 다음 발화는 올라간 모델을 쓴다.
- 기본 방식이 원격이면 올라간 이 기기 모델(폴백으로 올린 것이든 `local` 프로필이 올린 것이든)은 그 모델을 쓴 녹음이 모두 끝나고 `stt.idle_unload_s` 동안 다시 쓰지 않으면 내린다(기본 방식이 `local`일 때 기본 모델로 되돌리는 것과 같은 타이머, [단축키와 프로필](hotkeys-profiles.md#프로필마다-다른-stt-모델을-쓸-때)). 기본 방식을 원격으로 바꿨을 때 그 모델을 쓰는 녹음이 없으면 바로 내린다. 기본 방식이 `local`이면 원격 프로필의 폴백으로 올린 다른 모델도 기본 모델로 되돌린다.
- 「원격 우선」에서 이 기기 모델을 쓸 수 없으면(받지 않음·검증 기록이 다름·파일 없음) 그 발화의 체인에서 이 기기 칸을 빼고 녹음을 시작한다. 트레이 준비 상태는 기본 경로(프로필 없음)로만 센다: 기본이 「원격 우선」인데 `stt.default` 모델이 없으면 할 일(원격이 실패하면 받아쓰지 못한다), 기본이 「원격만」이면 이 기기 모델을 세지 않고, 기본이 원격일 때 모델이 올라가 있지 않은 것은 할 일이 아니다([첫 실행 안내](onboarding.md) 「준비 상태와 다시 실행」). 프로필의 방식·모델 문제는 프로필 편집 화면이 보인다.
- 올린 뒤 1초짜리 무음으로 한 번 전사해 GPU 커널과 캐시를 준비한다. 첫 발화가 느려지는 것을 막기 위해서다.
- 로컬 STT 취소(세션 취소, 체인의 칸 시간 제한)로 엔진 워커를 끝낸 뒤 모델을 다시 올릴 때도 같은 준비 운전을 한다(D-30). 다시 올린 직후 첫 전사는 느리다(whisper-small Metal에서 0.3~0.9초, 큰 모델은 더 길다).
    - 준비 운전은 다음 전사 요청 안에서 그 전사 앞에 한 번 돈다. 그래서 그 발화의 STT 시간 제한(`timeout_ms`) 안에 들고, 다음 발화 하나가 준비 운전 시간만큼 늦어진다. 워커 요청은 줄을 서서 처리되므로 백그라운드로 미리 해도 다음 발화가 그 뒤에 기다린다.
    - 준비 운전이 취소되면 실제 전사를 보내지 않고 `Cancelled`로 끝내며, 다음 전사가 다시 준비 운전을 한다. 보내면 버려진 발화가 새 워커에서 끝까지 돌고 다음 발화가 그 뒤에 줄을 선다. 준비 운전이 다른 이유로 실패하면 경고만 남기고 전사를 보낸다.
    - 전사 요청이 엔진에 닿기 전(블로킹 작업이 시작되기 전)에 온 취소도 그 전사를 멈춘다. 블로킹 작업은 시작하자마자 취소 시점을 잡고 나서 취소 신호를 보고, 그 뒤의 취소는 엔진이 보내기 전에 막는다. 이 경우 준비 운전도 하지 않고 다음 전사의 몫으로 남긴다.
- 전사는 그 STT 핸들의 모델에서 돈다. 핸들을 만든 뒤 같은 엔진에 다른 모델이 올라갔으면(프로필 전환, 기본 모델로 되돌리기) 엔진이 핸들의 모델로 바꿔 올린 뒤 전사한다. 다른 모델로 전사되고 트레이스에는 핸들의 모델로 남는 일이 없다. 바꿔 올린 직후 첫 전사는 준비 운전 없이 느리다(드문 경합이다). 모델 비교는 파일 경로로 한다.
- 모델을 올리는 중에 녹음하면 오디오를 버퍼에 쌓아 두고 올린 뒤 처리한다. 녹음 알약에 "모델 준비 중"을 표시한다. 원격을 쓰는 방식의 폴백 올리기는 녹음 시작과 무관하게 조각 전사 안에서 일어나므로 이 표시를 하지 않는다.
- GPU 장치는 자동 선택한다. GPU에서 실패하면 엔진 워커가 CPU로 다시 시도한다(Handy 방식).

## 기록과 재현

- 트레이스(D-17)의 `stt_params_json`에 모델 `id`, `revision`, 양자화(소문자, `q8_0`), sha256 앞 12자(검증 기록의 값), 장치(`gpu`/`cpu`, 이번 전사를 실제로 처리한 쪽)를 남긴다. `model_path` 모델은 `revision`·양자화·sha256이 비어 있다. 원격 STT(D-55)는 서버의 모델 이름만 있고 나머지는 비어 있다(서버의 파일을 알 수 없다).
- 평가 결과(`talkloft eval`, D-14)에도 같은 정보를 남겨, 어떤 파일로 낸 결과인지 알 수 있게 한다.

## 로컬 LLM

로컬 LLM 모델 파일은 앱이 받지 않는다. Ollama, LM Studio, llama.cpp 서버가 각자 관리한다. 앱은 다음만 한다.

- 첫 실행과 설정 저장 때 `base_url`의 `/v1/models`를 불러 서버가 응답하는지, 설정한 모델이 목록에 있는지 확인한다.
- 없으면 "Ollama에서 `ollama pull <모델>`을 실행하세요"처럼 서버별 안내를 보여 준다.
- 기본 주소(`localhost:11434` Ollama, `localhost:1234` LM Studio)를 첫 실행 때 찾아 본다(D-23).

## CLI

| 명령 | 하는 일 |
| --- | --- |
| `talkloft models list [--json]` | 카탈로그와 받은 상태(`missing`, `partial`, `unverified`(검증 기록 없음), `downloaded`), 크기 |
| `talkloft models download <id> [--quant Q8_0]` | 받기와 검증 |
| `talkloft models verify [<id>]` | 받은 파일의 sha256 다시 확인 |
| `talkloft models remove <id>` | 삭제 (쓰는 프로필이 있으면 거부) |
