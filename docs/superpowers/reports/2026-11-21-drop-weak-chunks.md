# 판단 기록: 약한 조각을 STT 에 보내지 않기 (D-67)

브랜치 `feat/drop-weak-chunks`, 기준 main `beedf99`. 결정은 [D-67](../../adr/d-67-drop-weak-chunks.md).

## 만든 것

- `talkloft-audio` `ChunkSegmenter`: 조각을 낼 때 가장 큰 30 ms RMS(`peak_rms_dbfs`, 조각 첫 샘플부터 480 샘플 창)를 재고, -60 dBFS 미만이면 `SpeechChunk::weak` 에 판정(`judge_chunk`)을 단다. 기준값은 `WEAK_CHUNK_MIN_PEAK_DBFS`(앱 내장값). `SpeechChunk` → core `AudioChunk` 변환을 `From` 하나로 모았다(녹음·`retry_last`·`replay --from stt`·평가에 네 벌 있던 `to_core_chunk`).
- `talkloft-core`: `AudioChunk::weak`(`WeakChunk { peak_rms_dbfs }`). `StreamingTranscriber` 는 약한 조각을 STT 에 보내지 않고 문맥도 만들지 않으며 `Transcript::weak_chunks` 에 시각·수치를 남긴다. 조각 번호는 보낸 조각만 센다. 트레이스 `stt_params_json.weak_chunks`(`{start_ms, end_ms, reason: "quiet", peak_rms_dbfs}`), `replay` 결과의 `stt.weak_chunks`.
- `talkloft-eval`: `items.jsonl` 의 `run.stt.weak_chunks`, 캐시 항목의 약한 조각, 캐시 형식 6 → 7.
- 설계 문서: config.md `vad` 검증 절, providers.md 「구성 요소」 `StreamingTranscriber`·「오디오 입력」, playground.md `stt_params_json` 칸(빠져 있던 `context_terms`·`context_echo_chunks` 도 채움)과 `--from stt` 결과, evaluation.md 출력·캐시, workspace.md `talkloft-audio` 줄. D-13 상태 줄·결정 로그 표.

## 판단

- **설정 키로 열지 않았다.** config.md 의 `vad` 키는 D-13 이 평가로 정하는 쉼·최대 길이뿐이고, 판정 문턱(Silero 0.3 등)은 이미 내장값이다(`vad.rs` 주석). D-29 가 기준값을 앱 내장값으로만 둔 선례도 있다.
- **판정은 조각 나누기, 건너뛰기는 전사기.** 판정을 `ChunkSegmenter` 에 두고(브리프) 조각은 그대로 내보낸다. 버린 사실을 트레이스까지 나르려면 조각이 core 까지 가야 하기 때문이다. 녹음·다시 말하기·`retry_last`·`replay --from stt`·평가가 모두 `ChunkSegmenter` → `StreamingTranscriber` 를 지나므로 경로마다 따로 손대지 않았다.
- **빈 발화 경로.** 약한 조각뿐이면 받아쓴 조각이 없는 녹음과 같아 `Outcome::Empty` 다(무음 녹음과 같은 길). `audio_ms` 는 약한 조각까지 센다(녹음 길이이므로).
- **확률 조건은 뺐다(사용자 결정 「나」).** 처음엔 브리프대로 「RMS -60 dBFS 미만 또는 확률 0.5 초과 프레임 없음」으로 만들었다(Handy VAD 에 `last_probability` 를 더해 프리롤까지 프레임 확률을 맞췄다). dev 평가에서 확률 조건이 정답에 있는 필러 조각을 버려 멈추고 물었고, 「RMS 조건만」으로 결정됐다. 확률 관련 코드(Handy VAD 변경 포함)와 시험은 걷어 냈다. Handy 디렉터리는 main 과 같다.
- **최대 길이로 자른 조각도 따로 판정한다.** 자른 뒤 말끝 유지의 무음만 남은 조각은 약한 조각으로 버려진다. 말소리가 없는 조각이라 맞다고 보고 시험(`chunks_cut_at_the_max_length_are_judged_one_by_one`)으로 못 박았다.

## 평가 수치

dev 40발화, `talkloft eval --split dev --stt local --no-cache`, fast, Qwen3-ASR-1.7B Q8_0, LLM 없음(설정을 내보내 `llm.chain` 을 비움), Silero `pause_ms` 400·`max_chunk_ms` 12000. 임시 `HOME`(모델 링크, `.verified` 복사), `TALKLOFT_SILERO_MODEL`. 실제 데이터 폴더는 설정 DB 를 읽기 전용으로 내보낸 것 말고 건드리지 않았다.

| 실행 | 판정 | 버린 조각 | 보낸 조각 | 잘못 버림 | STT CER |
| --- | --- | --- | --- | --- | --- |
| `d67-dev-fast-nogate` | 없음(시험 빌드) | 0 | 95 | - | 23.3% |
| `d67-dev-fast` | RMS 또는 확률 0.5 | 2 | 93 | 1 | 23.3% |
| `d67-dev-fast-rms` | **RMS 만(결정)** | **0** | 95 | **0** | 23.3% |

- 확률 조건이 버린 것: long-002 42120–43110 ms(-40.8 dBFS, 최대 확률 0.438, 판정 없으면 「어.」, 정답에 필러 「음...」), term-004 0–660 ms(-41.8 dBFS, 0.436, 판정 없어도 받아쓰기 같음).
- 결정 빌드는 40발화 모두 판정 없는 빌드와 STT 원문이 같다. 직전 기준 `preview-b-dev-rt`(realtime)와 1단계 마감 `final-dev-rt`(realtime, 같은 STT `local-qwen`)의 STT CER 23.3% 와도 같다. 두 보고는 LLM 을 돌린 실행이라 최종 지표는 견주지 않았다(이번 실행은 STT 만).
- 평가 WAV 에는 앱 스트림 시작 과도음이 없어, 가짜 조각을 버리는 효과는 이 평가에 드러나지 않는다(진단 수치와 시험이 본다).
- 요약은 [`eval/reports/d67-dev-fast-rms.md`](../../../eval/reports/d67-dev-fast-rms.md)(입력 경로를 `~/…` 로 고쳤다. 임시 `HOME` 이라 절대 경로로 찍혔다).

## 검증

- `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 통과.
- `cargo test --workspace --no-fail-fast`: 69 묶음, 1753 통과, 0 실패, 56 무시(`paste::macos` 포함).
- UI `pnpm test` 158 통과, `typecheck`·`lint` 통과. 바인딩은 바뀌지 않았다.
- 구분력(되돌린 뒤 파일을 복사본으로 되돌리고 `cmp` 로 같음을 확인, `git status` 에 남은 것 없음):
    - RMS 판정을 늘 `None` 으로: `weak_tests` 5개 실패(`a_stream_start_transient_is_weak`, `soft_speech_is_kept_and_below_minus_60_dbfs_is_dropped`, `the_boundary_is_minus_60_dbfs`, `measured_fake_and_speech_chunks_are_told_apart`, `chunks_cut_at_the_max_length_are_judged_one_by_one`).
    - 전사기가 기록을 남기지 않음: core 5개 실패. 약한 조각을 STT 에 보냄: core 5개 실패. 트레이스 JSON 에서 `weak_chunks` 를 뺌: core 2개 실패.
    - 확률 0.5 판정 항목은 결정으로 조건이 없어져 하지 않았다.

## 남은 것

- `AGENTS.md`(`.ruler/AGENTS.md`)의 「그 전에 남은 것은 첫 조각 원인 조사」 문장은 고치지 않았다. 병합 때 코디네이터가 정리할 몫으로 남긴다.
- -60 dBFS 이상의 가짜 조각(키보드 소리 등)은 거르지 못한다(D-67 대가).

## 앱 확인에서 볼 것

- 녹음을 여러 번 시작해 말소리 앞 가짜 첫 조각이 났을 때, 그 발화 트레이스의 `stt_params_json.weak_chunks` 에 0 ms 부근 조각이 `peak_rms_dbfs` -75~-118 로 남고 `chunks_json` 첫 조각이 말소리인지(`talkloft traces show <id> --json`).
- 작게 말한 짧은 발화(「네」, 필러)가 사라지지 않는지. `weak_chunks` 의 `peak_rms_dbfs` 가 -60 에 가까운 값이면 보관 녹음으로 다시 듣는다.
- 아무 말 없이 녹음했다 멈추면 빈 발화(입력 없음)로 끝나는지.

## 병합 판정 (코디네이터)

리뷰 판정 「병합」. 리뷰어가 남긴 사소한 셋은 이월한다: 평가 `run.stt.weak_chunks`·`replay` 의 `stt.weak_chunks` 를 직접 보는 시험이 없다, `items.jsonl` 수치의 반올림이 보고서와 한 자리 다르다, 조사 도구(`vadprobe`)가 저장소 밖에 있다. 앱 확인은 다음 음성 트랙 확인 때 묶어서 한다.
