# D-67 가장 큰 30 ms RMS 가 -60 dBFS 미만인 조각은 STT 에 보내지 않는다

- 상태: 확정 (2026-11-21). 사용자 결정. [D-13](d-13-chunking.md)(조각 나누기 기준)을 보완한다. [진단 기록](../superpowers/reports/2026-11-17-context-term-dump.md) 「첫 조각 원인 조사 (2026-11-21)」 「고칠 안」의 안 1에서 확률 조건을 뺀 것이다.
- 설계: [docs/guides/design/providers.md](../guides/design/providers.md) 「오디오 입력」·「구성 요소」 `StreamingTranscriber`, [docs/guides/design/config.md](../guides/design/config.md) `vad`, [docs/guides/design/playground.md](../guides/design/playground.md) 「저장소 변경 (D-10 확장)」, [docs/guides/design/evaluation.md](../guides/design/evaluation.md) 「채점 도구」

녹음을 시작하며 마이크 스트림을 열 때 아주 작은 과도음(-75~-118 dBFS)이 생긴다. Silero 는 음량을 거의 보지 않아 그 직후 확률이 문턱 0.3 을 넘고, 프리롤·말끝 유지가 붙어 말소리 앞에 0~750..930 ms 가짜 조각이 생긴다. Qwen3-ASR 은 이런 조각에 용어 목록을 쏟았다([D-65](d-65-vocabulary-echo-with-selection-terms.md)가 지우는 덤프의 씨앗).

## 결정

- `ChunkSegmenter`(`talkloft-audio`)가 조각을 낼 때 그 조각의 가장 큰 30 ms RMS 를 잰다. -60 dBFS **미만**이면 그 조각을 약한 조각으로 표시한다(`SpeechChunk::weak`, core `AudioChunk::weak`).
    - 창은 조각 첫 샘플부터 480 샘플(30 ms, Silero 프레임과 같은 길이)씩이고, 끝의 모자란 창은 있는 샘플로 잰다. dBFS 는 `20·log10(RMS)`(샘플 1.0 이 0 dBFS)이고 디지털 무음은 -200 이다.
    - -60 dBFS 그대로는 버리지 않는다.
    - VAD 확률은 보지 않는다(아래 「검토한 대안」).
    - 쉼으로 자른 조각, 최대 길이로 자른 조각, 녹음 끝 조각 모두 같은 판정을 거친다.
- 기준값은 앱 내장값(`WEAK_CHUNK_MIN_PEAK_DBFS`)이고 설정 키를 두지 않는다. [D-29](d-29-llm-params-guard.md)가 기준값을 앱 내장값으로만 둔 선례를 따른다. 사용자가 고칠 값이 아니라 마이크 과도음과 말소리를 가르는 값이기 때문이다.
- 판정은 조각 나누기가 하고, 보내지 않는 것은 core 의 `StreamingTranscriber` 가 한다. 약한 조각은
    - STT 에 보내지 않고 다음 조각의 문맥도 만들지 않는다.
    - `chunks_json` 에 넣지 않는다. 조각 번호(`chunks_json` 의 순서, `failed_attempts` 의 `chunk`)는 STT 에 보낸 조각만 센다.
    - 트레이스 `stt_params_json` 의 `weak_chunks` 에 조각마다 `{start_ms, end_ms, reason: "quiet", peak_rms_dbfs}` 를 남긴다. 받아쓰지 않았으므로 텍스트는 없다. 로그는 조각마다 `debug` 한 줄(시각·수치)이다([D-42](d-42-stt-dropped-field-log-level.md)).
- 녹음 전체가 약한 조각뿐이면 받아쓴 조각이 없는 녹음과 같다. 전사는 `Complete` 에 빈 텍스트이고 발화는 무음 녹음처럼 빈 발화(`Outcome::Empty`)로 끝난다. 녹음 길이(`audio_ms`)는 약한 조각까지 센다.
- 같은 판정을 거치는 경로: 녹음(`RecordingSource`), 다시 말하기(새 녹음), `retry_last`(`ReplaySource`), `replay --from stt`(runtime `AssemblyStt::chunks`, 결과의 `stt.weak_chunks`), 평가(CLI `VadSegmenter`, `items.jsonl` 의 `run.stt.weak_chunks`). 모두 `ChunkSegmenter` 와 `StreamingTranscriber` 를 쓴다.
- 평가 STT 캐시 형식을 7로 올린다. VAD 설정(`VadKey`)이 같아도 이 결정 전 빌드의 전사에는 약한 조각을 받아쓴 것이 들어 있기 때문이다. 캐시 항목에 약한 조각도 넣는다.
- 사용자 설정은 바꾸지 않는다(구현 안내 규칙 6).

## 근거

- 진단(2026-11-21, 진단 기록 「첫 조각 원인 조사」): 보관 녹음 21개 중 20개에서 녹음 시작 약 210~240 ms 에 -75~-118 dBFS 의 짧은 덩어리가 있었다. 조각마다 잰 값:

    | 조각 | 가장 큰 30 ms RMS | 최대 확률 | 확률 0.5 초과 프레임 |
    | --- | --- | --- | --- |
    | 가짜 조각 1 | -90.5 dB | 0.33 | 0 |
    | 가짜 조각 2 | -98.7 dB | 0.42 | 0 |
    | 말소리 조각 | -29~-30 dB | 0.99 이상 | 116 이상 |

    -60 dBFS 는 가짜 조각보다 30 dB 넘게 크고 말소리보다 30 dB 작다.
- dev 평가(2026-11-21): `talkloft eval --split dev --stt local --no-cache`, fast, STT Qwen3-ASR-1.7B Q8_0, LLM 없음, Silero(`pause_ms` 400, `max_chunk_ms` 12000), 용어 5개. 셋을 견줬다.

    | 판정 | 버린 조각 | STT 에 보낸 조각 | 정답에 말이 있던 버린 조각 | STT CER |
    | --- | --- | --- | --- | --- |
    | 없음 | 0 | 95 | - | 23.3% |
    | RMS -60 dBFS 또는 확률 0.5 (처음 안) | 2 | 93 | 1 | 23.3% |
    | **RMS -60 dBFS 만 (이 결정)** | **0** | 95 | 0 | 23.3% |

    - 처음 안이 버린 두 조각은 모두 확률 조건으로 걸렸다. long-002 42120–43110 ms(가장 큰 RMS -40.8 dBFS, 최대 확률 0.438)는 판정이 없으면 「어.」로 받아써지고 정답(`verbatim`)의 그 자리에 필러 「음...」이 있다. 말한 소리를 버린 것이다. term-004 0–660 ms(-41.8 dBFS, 0.436)는 판정이 없어도 받아쓰기가 같았다(D-43 덤프가 났던 조각, 지운 뒤 빈 조각).
    - 이 결정의 빌드는 dev 40발화 모두 판정이 없는 빌드와 STT 원문이 같다. 평가 녹음은 녹음 앱으로 만든 WAV 라 앱의 스트림 시작 과도음이 없다. 그래서 이 평가는 「말소리를 잃지 않는다」만 보이고, 가짜 조각을 버리는 것은 진단의 수치와 시험이 보인다.
    - 직전 기준 [`preview-b-dev-rt`](../../eval/reports/preview-b-dev-rt.md)와 1단계 마감 [`final-dev-rt`](../../eval/reports/final-dev-rt.md)(둘 다 realtime, 같은 STT)의 STT CER 도 23.3% 다. 요약은 [`eval/reports/d67-dev-fast-rms.md`](../../eval/reports/d67-dev-fast-rms.md).
- 다시 재는 법:
    - 조각의 수치: 진단에 쓴 조사 도구(`vadprobe`, 코디네이터의 작업 폴더 `first-chunk/` 에 있던 것으로 저장소에 넣지 않았다)는 `ChunkSegmenter::from_config` 로 조각을 내고 30 ms 프레임마다 Silero 확률과 RMS(`20·log10`)를 찍는 작은 Rust 프로그램이다(`vadprobe <silero.onnx> <16 kHz 모노 WAV> [pause_ms]`). 출력을 `chunkstats.py` 에 넣으면 조각마다 가장 큰 RMS, 확률 0.3·0.5 초과 프레임 수, 최대 확률을 낸다. 녹음은 `history.keep_recent_audio` 로 보관한 것을 쓰고, 다 본 뒤 보관을 끄고 `purge-audio` 로 지운다. 이 결정 뒤에는 트레이스 `stt_params_json.weak_chunks` 의 `peak_rms_dbfs` 로 버린 조각의 값을 바로 본다.
    - 평가: `talkloft settings export --output <폴더> --db <실제 설정 DB> --data-dir <임시 폴더>` 로 내보내고 `config.yaml`·`profiles.yaml` 의 `llm.chain` 을 비운다. 임시 `HOME` 의 데이터 폴더에 `Qwen3-ASR-1.7B` 모델을 링크하고(`eval/README.md`), `TALKLOFT_SILERO_MODEL` 을 주고 `talkloft eval --split dev --stt local --config-dir <폴더> --no-cache` 로 돌린다. 버린 조각은 `items.jsonl` 의 `run.stt.weak_chunks` 다. 판정이 없는 빌드와 STT 원문(`texts.stt`)을 발화마다 견주고, 달라진 발화의 차이를 정답과 대 본다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| RMS 조건에 「확률 0.5 를 넘는 프레임이 없으면 버림」을 더한다(진단 안 1 그대로) | dev 평가에서 정답에 있는 필러(long-002, -40.8 dBFS, 최대 확률 0.438)를 버렸다. 진단의 가짜 조각 둘은 RMS 조건만으로 걸린다(-90.5·-98.7 dB). 사용자 결정 |
| 녹음 시작 뒤 약 300 ms 를 VAD 판정에서 뺀다(진단 안 2) | 장치마다 과도음 시각이 달라 상한이 불확실하다. 녹음 끝 무음 사이의 -99 dB 덩어리도 조각이 됐는데(진단) 그것은 잡지 못한다 |
| Silero 문턱 0.3 → 0.5(진단 안 3) | 모든 조각 경계가 바뀌어 D-13 평가를 다시 해야 한다. 작게 말한 말소리의 시작을 늦게 잡을 수 있다 |
| 기준값을 설정 키(`vad.*`)로 연다 | 사용자가 정할 값이 아니다. D-29 처럼 기준값은 앱 내장값만 둔다. 바꿀 근거가 생기면 새 결정으로 바꾼다 |

## 대가

- 아주 작게 말한 말소리(가장 큰 30 ms RMS 가 -60 dBFS 미만)를 잃는다. 조각 전체에서 한 창이라도 -60 dBFS 이상이면 남으므로 잃는 것은 조각 내내 -60 dBFS 아래인 소리다. 평가 세트에서 가장 작은 말소리 조각은 -40.8 dBFS 로 20 dB 여유가 있었지만, 마이크가 멀거나 입력 음량을 낮춘 환경은 재지 않았다.
- -60 dBFS 이상인 가짜 조각(키보드 소리, 큰 과도음 등)은 거르지 못한다. 그 조각은 지금처럼 STT 에 가고, 쏟은 덤프는 D-43·D-65 가 지운다.
- 버린 조각의 소리는 STT 결과에 없고 트레이스에는 수치만 남아, 무엇을 버렸는지는 보관 녹음(`history.keep_recent_audio`)이 있어야 다시 들을 수 있다.
- 평가 STT 캐시가 형식 판 하나만큼 무효가 된다.

## 확인할 것

- 실제 사용 트레이스에서 `stt_params_json.weak_chunks` 가 있는 발화의 빈도와 `peak_rms_dbfs` 분포를 본다(`talkloft traces`). -60 에 가까운 값이 자주 나오면 보관 녹음으로 그 조각을 다시 듣고 기준을 다시 잰다.
- 앱에서 말소리 앞 가짜 첫 조각이 저절로 나는 조건(진단 「확정하지 못한 것」)에서 그 조각이 `weak_chunks` 로 빠지는지 본다.
- 시험이 보증하는 것: 스트림 시작 과도음 꼴(디지털 0, -90.5 dBFS 30 ms, 디지털 0)을 약한 조각으로 표시하는 것(`talkloft-audio` 의 `a_stream_start_transient_is_weak`), -30·-45 dBFS 1초 말소리를 남기고 -61 dBFS 를 버리는 것(`soft_speech_is_kept_and_below_minus_60_dbfs_is_dropped`), 경계 -60 dBFS(`the_boundary_is_minus_60_dbfs`), 진단·평가에서 잰 값(`measured_fake_and_speech_chunks_are_told_apart`), 최대 길이로 자른 조각을 따로 가르는 것(`chunks_cut_at_the_max_length_are_judged_one_by_one`), 30 ms 창 RMS(`peak_rms_is_the_loudest_30ms_window`), 약한 조각을 STT 에 보내지 않고 기록하는 것(`talkloft-core` 의 `a_weak_chunk_is_not_sent_to_stt_and_is_counted`, `failed_attempt_chunk_numbers_skip_weak_chunks`), 약한 조각뿐인 녹음이 빈 발화인 것(`a_recording_of_only_weak_chunks_ends_empty_like_silence`, `a_recording_of_only_weak_chunks_is_empty`), 트레이스에 수치만 남는 것(`weak_chunks_are_recorded_in_stt_params_without_content`), 평가 캐시가 약한 조각을 되살리는 것(`talkloft-eval` 의 `round_trip_keeps_text_chunks_and_provenance`).
