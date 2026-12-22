# 평가 세트

설계: [docs/guides/design/evaluation.md](../docs/guides/design/evaluation.md)

## 파일

| 파일 | 내용 |
| --- | --- |
| [`cards.md`](cards.md) | 녹음할 때 보는 의도 카드 50장 |
| `manifest.yaml` | 발화별 정답과 메타데이터. 저장소에 없다(아래 「매니페스트」) |
| [`manifest.example.yaml`](manifest.example.yaml) | 매니페스트 형식을 보이는 합성 예시 |
| [`fixtures/synthetic-manifest.yaml`](fixtures/synthetic-manifest.yaml) | 동등 시험(ffi·host)이 읽는 합성 픽스처. 평가 세트가 아니다 |
| `reports/` | 결정에 쓴 실행 요약(발화 ID 와 지표만) |

오디오(WAV)는 저장소에 넣지 않는다. 별도 개인 저장 공간에 두고 `TALKLOFT_EVAL_AUDIO` 환경 변수로 경로를 지정한다.

## 매니페스트

정답이 든 매니페스트 `eval/manifest.yaml` 도 저장소에 넣지 않는다. 녹음한 사람이 말한 글이기 때문이다([D-83](../docs/adr/d-83-private-eval-manifest.md)). 그 경로는 `.gitignore` 에 있어 그 자리에 두고 써도 커밋 대상에 뜨지 않는다.

1. [`manifest.example.yaml`](manifest.example.yaml) 을 `eval/manifest.yaml` 로 복사한다. 예시의 문장은 형식을 보이려고 지은 것이다.
2. 예시 항목을 지우고 `cards.md` 의 카드마다 항목을 하나씩 카드 순서대로 둔다. `id`·`category`·`profile`·`split` 은 카드를 따르고, `audio.builtin` 은 `<id>.builtin.wav` 다.
3. 녹음한 뒤 아래 「정답 작성」대로 채운다. 별도 개인 저장 공간에 오디오와 함께 백업한다.
4. 카드와 맞는지 `cargo test -p talkloft-eval --test manifest -- --ignored private_manifest` 로 본다.

다른 자리에 두면 `--manifest <경로>` 로 준다. 기본 자리에도 없고 `--manifest` 도 주지 않으면 `talkloft eval` 은 이 안내를 가리키며 멈춘다.

## 녹음

1. 평소 작업 자리에서 맥북 프로 내장 마이크로 녹음한다(기준). 독에 USB 마이크가 연결돼 있으면 동시에 녹음해 참고용으로 둔다. 맥북 덮개는 연 상태로 둔다(닫으면 내장 마이크가 꺼진다).
2. `cards.md`의 카드를 하나씩 보고, 문장을 미리 만들지 말고 평소처럼 말한다. 필러나 말 바꾸기가 나와도 다시 녹음하지 않는다.
3. 파일 이름은 카드 ID + 마이크로 한다(`code-001.builtin.wav`, 선택으로 `code-001.usb.wav`). 형식은 16 kHz 모노 16비트 PCM WAV.
4. 말을 끝내면 바로 녹음을 멈춘다. 평가는 녹음 끝을 키를 뗀 순간으로 보므로, 끝에 무음이 길면 꼬리 지연이 실제보다 작게 나온다([D-34](../docs/adr/d-34-eval-tail-latency.md)).
5. 녹음한 뒤 앞뒤 무음을 잘라 내지 않는다.

## 정답 작성

녹음을 들으며 `eval/manifest.yaml`(저장소 밖 개인 파일)에 발화마다 적는다.

- `verbatim`: 말한 그대로. 필러, 반복, 고치기 전 표현 모두 포함. 영어 용어는 영어 철자로 적는다(말한 "리액트" → `React`).
- `expected`: 그 프로필 스타일로 실제로 입력되길 원하는 최종 텍스트.
- `terms`: 정확한 철자와 대소문자로 나와야 하는 영어 용어.
- `keep_korean`: 한글로 남아야 하는 외래어(서버, 로그인 등).
- `duration_ms`: 오디오 길이. 손으로 재지 않고 `cargo run -p talkloft -- eval durations`로 채운다(아래 「실행」).

## 실행

저장소 루트에서 돌린다. 매니페스트 기본 경로 `eval/manifest.yaml`은 작업 폴더 기준이고, 결과·캐시는 매니페스트 옆(`eval/results/`, `eval/cache/`)에 생긴다. 다른 폴더에서는 `--manifest`로 매니페스트를 주면 된다. 결과·캐시 폴더 최상위에는 `.gitignore`(`*`)가 없으면 생기므로, 매니페스트를 하위 폴더에 두거나 `--results-dir`·`--cache-dir`로 다른 자리를 줘도 받아쓴 텍스트가 커밋 대상에 뜨지 않는다. `eval compare`는 실행 이름을 작업 폴더의 `eval/results/`에서 찾는다(`--results-dir`로 바꾼다).

준비:

- 설정: 기본으로 데이터 폴더의 설정 DB(앱이 쓰는 설정)를 읽기 전용으로 읽는다. 앱이 켜져 있어도 된다. 설정 DB가 없으면(앱을 아직 띄우지 않음) 그 OS 기본 설정으로 돌고 경고한다. 평가용으로 설정을 바꿀 때는 앱 설정을 건드리지 않게 내보낸 몫 파일 폴더를 `--config-dir`로 준다. 그 폴더는 가져오기와 같은 읽기·검증으로 읽고 설정 DB에는 넣지 않는다(없는 몫은 그 OS 기본 설정).

    ```bash
    cargo run -p talkloft -- settings export --output eval-config      # 지금 앱 설정을 몫 파일로. 같은 이름 파일이 있으면 아무것도 쓰지 않는다
    # eval-config/config.yaml 을 고친다. 저장하지 않은 기본값은 주석 줄(`# pause_ms: 400  # 기본값`)이라 `#`을 풀고 값을 바꾼다
    cargo run -p talkloft -- eval --config-dir eval-config
    ```

    앱 설정 자체를 바꾸려면 고친 파일을 `cargo run -p talkloft -- settings import eval-config/config.yaml --yes`로 넣는다(`--yes` 없이는 바뀌는 키만 보인다, 되돌리기는 `settings history`·`settings undo`).
- STT 모델: `cargo run -p talkloft -- models download Qwen3-ASR-1.7B`(기본 설정의 모델. 다른 모델로 돌리면 그 모델의 카탈로그 ID). 이 OS의 데이터 폴더에 받는다.
- VAD 모델: 기본 설정(`vad.backend: silero`)은 `silero_vad_v4.onnx`가 필요하다. 앱 번들 밖에서 돌리므로 환경 변수 `TALKLOFT_SILERO_MODEL`에 파일 경로를 준다. 파일이 없으면 `config.yaml`의 `vad.backend`를 `earshot`으로 바꿔야 돈다(위 「설정」 절차). D-13 조각 기준 비교는 앱과 같은 Silero로 한다.
- LLM 단계: `config.yaml`의 `llm.chain`(프로필 `llm.chain`이 있으면 그것)을 부른다. 로컬 서버를 쓰면 서버를 띄우고 `llm.providers.<id>.base_url`을 맞춘다. 체인이 비면 LLM 단계 없이 사전 치환까지만 채점한다. 체인의 제공자에는 추론 매개변수를 그 모델이 받는 가장 낮은 값으로 명시한다(`anthropic` 은 `effort`, `openai_compatible` 은 `reasoning_effort`). 생략하면 모델 기본값으로 추론해 지연 비교가 무의미해진다(D-35).

```bash
export TALKLOFT_EVAL_AUDIO=/개인/저장/위치/eval-audio
cargo run -p talkloft -- eval                          # fast: 정확도. STT 결과를 캐시에서 다시 쓴다
cargo run -p talkloft -- eval --realtime               # 실제 속도로 재생해 꼬리 지연까지 잰다(캐시를 읽지 않음)
cargo run -p talkloft -- eval --realtime --vad-pause-ms 300 --run-id pause-300   # D-13 비교
cargo run -p talkloft -- eval --llm anthropic-fast     # LLM 제공자만 바꿔 STT 캐시를 다시 쓴다
cargo run -p talkloft -- eval --guard-casual 0.3..1.6 --guard-max-term-loss 0.2 --run-id guard-a   # D-12 기준값 비교
cargo run -p talkloft -- eval compare <run-a> <run-b>  # 두 실행 비교
cargo run -p talkloft -- eval score <items.jsonl>      # STT·LLM 없이 단계별 텍스트만 다시 채점
cargo run -p talkloft -- eval durations                # 녹음 길이로 채울 duration_ms 미리보기
cargo run -p talkloft -- eval durations --write        # 매니페스트에 쓴다
```

- `eval durations`는 오디오 폴더(`TALKLOFT_EVAL_AUDIO` 또는 `--audio-dir`)에서 발화마다 `audio.builtin` 녹음(`<id>.builtin.wav`)의 길이를 읽어 `duration_ms`와 견준다. 기본은 미리보기(바뀔 발화 ID와 값)이고 `--write`를 줘야 쓴다. 쓸 때는 각 항목의 `duration_ms:` 줄 값만 바꾸고 주석·줄 순서·다른 줄은 그대로 둔다. 녹음 파일이 없는 발화는 건너뛰고 개수를 알린다. 형식이 틀린 녹음(16 kHz 모노 16비트 PCM이 아님)이 있거나 바꿀 항목에 `duration_ms:` 줄이 없으면 아무것도 쓰지 않고 멈춘다. 이미 값이 있어도 녹음 길이와 다르면 녹음 길이로 바꾼다.

- 결과는 `eval/results/<run-id>/`에 생긴다: `items.jsonl`(발화별 텍스트·지표·실행 기록), `summary.md`(수치만, 발화 내용 없음), `config.snapshot.yaml`(실행에 쓴 설정. 설정 DB면 앱 기본값까지 채운 몫별 YAML, `--config-dir`이면 그 폴더의 원문. 맨 위 `source:`가 출처다). 결정에 쓴 실행은 `summary.md`만 `reports/`로 옮겨 커밋한다. `config.snapshot.yaml`은 `base_url`의 userinfo·쿼리를 가리지만 설정 원문이 그대로 들어 있으니 결과 폴더를 통째로 공유하지 않는다.
- 앞 실행과 같은 설정으로 다시 돌릴 때는 그 실행의 `config.snapshot.yaml`(`files`의 몫별 YAML을 `--config-dir` 폴더로, `overrides`를 같은 명령줄 옵션으로)을 쓴다. 그사이 없어진 옵션(D-45에서 없앤 `--guard-min-term-chars` 등)은 빼고, 뺀 것을 보고에 적는다.
- 언어 팩(D-76): `--pack <팩>`(내장 팩 `id`·`pack.yaml`·팩 디렉터리)은 그 팩을 이 실행에만 주 언어 팩으로 쓴다(모든 프로필, 설정 DB 에 쓰지 않음). `--mixed <코드,…>` 로 혼용 언어를 고른다. 말투 방식이 `none` 인 팩은 말투 지표가 「해당 없음」, 붙는 꼴이 `none` 인 팩은 WER 을 더한다. 영어 팩은 `packs/en/README.md` 「평가」의 명령을 쓴다.
- 출력 검사 기준값(D-12)은 설정에 없고 명령줄로만 바꾼다: `--guard-minimal`·`--guard-casual`·`--guard-polished`(스타일별 길이 비율 범위 `MIN..MAX`, 양 끝 포함), `--guard-max-term-loss`(사전 용어 손실 비율이 이 값을 넘으면 실패, 0~1). `--guard-min-term-chars`는 D-45로 없앴다. 주지 않은 값은 앱 내장값이다. STT 캐시 키에 들지 않아 기준값만 바꾼 실행은 STT를 다시 돌리지 않는다. 쓴 값은 `summary.md` 머리(「출력 검사 기준」 줄)와 `config.snapshot.yaml`의 `guard:`에 남는다.
- STT 캐시는 `eval/cache/stt/`이고 `fast`만 읽는다. `--no-cache`는 캐시를 읽지도 쓰지도 않는다. Silero 모델 파일은 내용의 sha256으로, 카탈로그 밖 STT 모델(`model_path`)은 크기·수정 시각과 파일의 변경 시각(ctime)·inode로 키에 들어가 내용을 바꾸면 다시 전사한다. Windows에서 `model_path` 파일의 크기·수정 시각을 그대로 둔 채 내용만 바꿨으면 `--no-cache`로 돌린다. 키 구성은 [평가 설계](../docs/guides/design/evaluation.md) 「채점 도구」에 있다.
- 처음 돌리면 이 OS의 데이터 폴더에 기록 DB와 `device_id`가 생긴다(앱과 같은 조립 코드를 쓴다). 평가는 트레이스를 기록하지 않는다.
- 실제 데이터 폴더에 쓰지 않고 돌리기([D-53](../docs/adr/d-53-two-track-roadmap.md) 무음 트랙): CLI 로그는 명령이 받은 데이터 폴더(`--data-dir`, 없으면 이 OS의 기본 위치)의 `logs/`에 쓰이고, 로그를 걸 때 그 폴더의 오래된 로그를 지운다(폴더가 없으면 로그를 걸지 않는다).
    - `settings export`는 `--db <실제 설정 DB>`(읽기 전용)와 `--data-dir <임시 폴더>`를 함께 주면 실제 데이터 폴더에 아무것도 쓰지 않는다.
    - `talkloft eval`에는 `--data-dir`이 없다. 늘 기본 데이터 폴더의 기록 DB를 열고(없으면 `device_id`와 함께 만든다) 그 `logs/`에 쓰고 모델도 거기서 읽는다. 실제 데이터 폴더를 건드리지 않으려면 `HOME`(Windows는 `LOCALAPPDATA`)을 임시 폴더로 바꿔 돌리고, 쓸 모델은 그 아래 데이터 폴더의 `models/<모델>/`에 링크하고 `.verified` 기록을 복사한다. macOS 에서 `HOME`을 바꾸면 보안 저장소가 기본 키체인을 찾지 못해 `keychain:` 키를 쓰는 LLM 제공자가 실패하고 체인이 조용히 다음 칸(로컬)으로 넘어간다. 임시 `HOME`의 `Library/Keychains`를 실제 `~/Library/Keychains`에 링크한다(읽기만 한다).

    ```bash
    cargo run -p talkloft -- settings export --output eval-config \
      --db ~/Library/Application\ Support/talkloft/data/settings.db --data-dir "$TMPDIR/talkloft-data"
    HOME="$TMPDIR/talkloft-home" cargo run -p talkloft -- eval --split dev --config-dir eval-config
    ```
- 원격 STT(D-55)로 돌리기: 설정 폴더의 `config.yaml`에 `stt.providers.<id>`(`type: openai_compatible`, `base_url`, `model`)를 더하고 `--stt <id>`로 그 제공자 하나를 고르거나, `stt.mode`(`remote_first`·`remote_only`)와 `stt.remote`를 적어 앱과 같은 체인으로 돌린다. 사전 용어는 그 제공자에 `vocabulary: true`를 적어야 `prompt`에 싣는다(생략하면 싣지 않는다). 원격 먼저면 이 기기 모델은 원격이 실패해 처음 필요할 때 올린다. 평가는 STT 시간 제한을 두지 않는다. 캐시 키의 모델 칸은 체인 첫 칸의 것이고(원격이면 서버 모델 이름·주소(userinfo·쿼리 제거)·`openai_compatible prompt-v1`, 용어를 싣지 않는 제공자면 뒤에 ` no-vocab`), 첫 칸만으로 끝난 전사만 캐시에 넣는다. 서버가 같은 이름으로 모델을 바꾸면 키가 모르므로 `--no-cache`로 돌린다. `items.jsonl`의 `run.stt.chunks[].provider`가 조각마다 처리한 제공자, `run.stt.failed_attempts`가 실패한 시도와 그 조각 번호다.

    ```bash
    # 이 맥의 whisper.cpp 서버(모델은 저장소 밖). 요청의 `language` 칸을 따르지 않으므로 `-l ko`로 띄운다(whisper.cpp 1.9.5 에서 확인)
    whisper-server -m ~/talkloft-remote-stt/ggml-large-v3-turbo-q8_0.bin \
      --host 127.0.0.1 --port 18178 --inference-path /v1/audio/transcriptions -l ko
    cargo run -p talkloft -- eval --split dev --stt remote --config-dir eval-config --no-cache
    ```

- `--json`이면 표준 출력에 JSON 값 하나만 쓴다. 진행 안내(발화 ID·상태·지연)는 표준 오류에 나온다.
