# 모델 관리 (D-22)

- 상태: 확정 (2026-10-10)
- 관련 결정: [D-22](../decisions/D-22-models.md), [D-04 Handy 부품](../decisions/D-04-handy-reuse.md), [D-05 STT 모델(미결)](../decisions/README.md), [D-21 크레이트 구조](workspace.md)
- 참고: Handy `catalog/catalog.json`(버전 2, 2026-08-17 생성), transcribe.cpp `catalog/*.json` (main, 2026-10-08)

STT 모델 목록은 앱 안에 넣어 두고(카탈로그), 모델 파일은 사용자가 고를 때만 Hugging Face의 고정된 리비전에서 받아 sha256으로 검증한다. 앱이 몰래 네트워크로 목록을 받아 오지 않고, 같은 앱 버전이면 같은 모델 파일을 쓰므로 평가 결과도 재현된다. 로컬 LLM은 Ollama 같은 서버가 관리하므로 앱은 연결과 모델 존재만 확인한다.

## 카탈로그

빌드할 때 스크립트로 만들어 실행 파일에 넣는다(`talkloft-engine`). 앱 업데이트 때만 바뀐다.

| 필드 | 예 (whisper-large-v3-turbo) | 설명 |
| --- | --- | --- |
| `id` | `whisper-large-v3-turbo` | 설정(D-09)의 `stt.providers.*.model`에 쓰는 이름 |
| `repo` | `handy-computer/whisper-large-v3-turbo-gguf` | Hugging Face 저장소 |
| `revision` | `5eaf945c79…`(커밋 해시 전체) | 받을 리비전. 브랜치 이름이 아니라 커밋으로 고정 |
| `files[]` | `{quant: Q8_0, filename, size_bytes: 886MB, sha256}` | 양자화별 파일 |
| `default_quant` | `Q8_0` | 기본 양자화 |
| `license` | `apache-2.0` | 설정 화면에 표시 |
| `languages`, `capabilities` | `ko` 포함, vocabulary·context prompt 지원 | 프로필 검증과 기능 표시 |
| `recommended` | 기본 / 저사양 / 실험 | 첫 실행 추천에 사용. D-05 결과로 정함 |

처음 넣을 모델(D-05 후보와 저사양용):

| 모델 | Q8_0 크기 | 용도 |
| --- | --- | --- |
| whisper-large-v3-turbo | 886 MB | 기본 후보 |
| Qwen3-ASR-1.7B | 2.19 GB | 기본 후보 (한국어 벤치마크 최상위) |
| whisper-small | 270 MB | 저사양·CPU 전용 대체 |

- 카탈로그 생성 스크립트는 Handy 카탈로그와 transcribe.cpp 카탈로그를 읽어 위 모델만 골라 우리 형식으로 바꾼다. Handy 카탈로그에는 Qwen3-ASR이 없어 transcribe.cpp 쪽을 함께 쓴다.
- sha256이 없는 파일은 카탈로그에 넣지 않는다. 생성 스크립트가 한 번 받아 해시를 계산해 넣는다.
- VAD 모델(Silero VAD v4, 약 1.8 MB, MIT)은 받지 않고 앱 리소스에 넣는다(Handy와 같음). Earshot은 모델 파일이 필요 없다.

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
- 이어받기: HTTP `Range`로 `.part` 파일에 이어 쓴다. 30초 동안 데이터가 없으면 끊고 다시 시도한다(최대 3회).
- 검증: 받은 뒤 크기와 sha256이 카탈로그와 같아야 쓴다. 다르면 지우고 한 번 다시 받고, 또 다르면 오류로 알린다.
- 대체 주소: 기본은 Hugging Face만 쓴다. Handy의 미러(`blob.handy.computer`)는 Handy가 운영하는 서버라 기본값으로 쓰지 않는다. 사용자가 `models.mirrors`에 직접 넣은 주소만 대체로 시도하고, 같은 sha256 검증을 거친다.
- 프록시는 OS 설정을 따른다.
- 받는 동안에도 앱의 다른 설정을 계속할 수 있다. 진행률은 설정 창과 트레이 메뉴에 보인다.

## 저장과 정리

| 항목 | 내용 |
| --- | --- |
| 위치 | 데이터 폴더(D-09)의 `models/<id>/<filename>`. 앱과 CLI가 같은 폴더를 쓴다 |
| 목록 | 설정 창 "모델" 탭: 받은 모델, 크기, 양자화, 사용 중인 프로필, 삭제 |
| 삭제 | 어느 프로필도 쓰지 않을 때만. 쓰는 프로필이 있으면 그 프로필 이름을 보여 주고 막음 |
| 직접 넣은 모델 | 설정에 `model_path`로 GGUF 파일 경로를 지정할 수 있다. 카탈로그 밖 모델은 sha256 검증 없이 쓰고, GGUF 헤더로 기능을 확인한다. 설정 화면에 "검증되지 않은 모델"로 표시 |

## 올리기와 준비 운전

- 앱이 시작되면 기본 STT 모델을 백그라운드로 올린다(`engine_supervisor`, D-16의 모델 교체 정책).
- 올린 뒤 1초짜리 무음으로 한 번 전사해 GPU 커널과 캐시를 준비한다. 첫 발화가 느려지는 것을 막기 위해서다.
- 모델을 올리는 중에 녹음하면 오디오를 버퍼에 쌓아 두고 올린 뒤 처리한다. 녹음 알약에 "모델 준비 중"을 표시한다.
- GPU 장치는 자동 선택한다. GPU에서 실패하면 엔진 워커가 CPU로 다시 시도한다(Handy 방식).

## 기록과 재현

- 트레이스(D-17)의 `stt_params_json`에 모델 `id`, `revision`, 양자화, sha256 앞 12자, 장치(GPU/CPU)를 남긴다.
- 평가 결과(`talkloft eval`, D-14)에도 같은 정보를 남겨, 어떤 파일로 낸 결과인지 알 수 있게 한다.

## 로컬 LLM

로컬 LLM 모델 파일은 앱이 받지 않는다. Ollama, LM Studio, llama.cpp 서버가 각자 관리한다. 앱은 다음만 한다.

- 첫 실행과 설정 저장 때 `base_url`의 `/v1/models`를 불러 서버가 응답하는지, 설정한 모델이 목록에 있는지 확인한다.
- 없으면 "Ollama에서 `ollama pull <모델>`을 실행하세요"처럼 서버별 안내를 보여 준다.
- 기본 주소(`localhost:11434` Ollama, `localhost:1234` LM Studio)를 첫 실행 때 찾아 본다(D-23).

## CLI

| 명령 | 하는 일 |
| --- | --- |
| `talkloft models list [--json]` | 카탈로그와 받은 상태, 크기 |
| `talkloft models download <id> [--quant Q8_0]` | 받기와 검증 |
| `talkloft models verify [<id>]` | 받은 파일의 sha256 다시 확인 |
| `talkloft models remove <id>` | 삭제 (쓰는 프로필이 있으면 거부) |
