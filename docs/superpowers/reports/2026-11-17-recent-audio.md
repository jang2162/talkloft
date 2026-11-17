# 최근 오디오 보관과 `replay --from stt` 판단 기록 (2026-11-17)

D-56 이 음성 트랙에 넘긴 「최근 오디오 보관과 `replay --from stt`」를 만들었다. 브랜치 `feat/recent-audio`, 기준 main `72ffb4b`. 계획은 [plans/2026-11-17-recent-audio.md](../plans/2026-11-17-recent-audio.md), 설계는 [playground](../../guides/design/playground.md) 「최근 오디오 보관 (선택)」·「CLI」다.

## 만든 것

| 자리 | 내용 |
| --- | --- |
| runtime `recent_audio` (새 파일) | 오디오를 디스크에 쓰는 유일한 곳. `keep`(꺼져 있으면 폴더도 만들지 않음), `prune`(꺼짐이면 모두, 켜짐이면 톰스톤·M시간·N개 밖), `purge`, `read`(`audio/recent/<ULID>.wav` 꼴만 읽음). 32비트 float WAV, 폴더 0700·파일 0600 |
| store `gone_utterances` | 받은 발화 ID 중 톰스톤(`deleted`)과 행 없음(`missing`)을 가른다. 정리가 쓴다 |
| core `Trace::audio_path` | 기록 행의 `audio_path` 로 간다 |
| core 플레이그라운드 | `SttReplay`·`VariantStt` trait, `Experiment::run_with_stt`(`run` 은 그대로 `None` 으로 부른다). `--from stt` 실행은 보관 조각을 앱과 같은 `StreamingTranscriber` → 지금 사전 치환 → `clean_text` 로 돈다. 결과에 `stt`(텍스트·상태·조각·용어 수·덤프 지운 조각 수·실패 시도), `original.raw_text`. `PlaygroundError::NoAudio` 를 걷고 `SttCompare`·`Stt` 를 더함 |
| runtime `replay_stt` (새 파일) | `AssemblySttReplay`: 변형 설정의 `Assembly` 로 앱·eval 과 같은 STT 경로(이 기기·원격 먼저·원격만, 원격 먼저인데 이 기기 모델을 못 쓰면 원격만), 지금 VAD 설정으로 다시 자르기 |
| 데스크톱 `dictation` | 녹음 중 취소하지 않았으면 명령 방식도 PCM 을 받아(`retry_last` 는 받아쓰기만) `Job::audio` 에 두고, 기록 직전에 보관 → `audio_path` → 기록 → 정리. `Dictation::prune_recent_audio` |
| 데스크톱 `shell` | 앱 시작 때와 1분마다 정리 |
| CLI | `replay --from stt`(STT 재료를 그때만 만든다, 엔진 워커는 CLI 자신), 사람용 출력에 「원래 STT」·「replay STT」 줄, `traces purge-audio [--db] [--json]`. `compare --from stt` 는 거부 |
| MCP | `from` 설명만 고침(`replay` 의 `from: "stt"` 가 같은 함수로 돈다) |
| 스킬 | `SKILL.md` 「STT 단계 문제」에 `--from stt` 한 줄(보관을 켜라고 권하지 않는다) |
| 문서 | playground.md(보관 세부·`purge-audio` 명령 행·`--from` 규칙·로드맵 음성 트랙 행·`audio_path` 열), selection-context.md 「기록」, config.md·기본 `config.yaml` 주석, manual-check.md 두 행 |

## 판단

- **어느 오디오를 보관하나: VAD 전 녹음 전체.** 이미 `FinishedRecording.pcm` 이 「최근 오디오 보관용」으로 메모리에 있었다. 다시 돌릴 때 지금 VAD 설정으로 다시 자른다(`retry_last` 와 같다) — STT 를 같은 조건으로 돌리려면 기록 당시 VAD 설정이 같으면 같은 조각이 나오고, VAD 설정을 바꾼 실험도 된다. 안 3(말소리 앞 가짜 첫 조각)은 VAD 가 자르기 전 소리가 있어야 조사할 수 있다.
- **형식: 32비트 float WAV.** 엔진에 넣는 값 그대로라 손실이 없다(16비트로 바꾸면 다시 돌린 STT 입력이 원래와 미세하게 다르다). 대가는 크기 두 배(초당 64,000바이트: 10초에 약 640 KB, 20개 × 10초면 13 MB 안팎).
- **자리: `<데이터 폴더>/audio/recent/<발화 ULID>.wav`, `audio_path` 는 상대 경로.** store 시험이 이미 `audio/recent/01.wav` 를 예로 쓰고 있었다. 데이터 폴더를 옮겨도 경로가 맞는다. `keep_audio`(디버그, 설계는 `data/audio/`, 아직 구현이 없다)와 하위 폴더를 나눠 정리·`purge-audio` 가 그쪽을 지우지 않는다.
- **암호화하지 않는다.** D-10 이 로컬 DB 를 암호화하지 않고 OS 디스크 암호화에 맡긴다. 같은 데이터 폴더의 받아쓴 텍스트(기록 DB)와 같은 대우다. 권한만 0700/0600(`playground/runs/` 와 같다).
- **무엇을 남기나.** 녹음 중 취소하지 않은 발화 모두(받아쓰기·맥락·명령, STT 실패·무음 포함). STT 실패·무음 발화가 STT 부터 다시 볼 가치가 가장 크다. 처리 중 취소는 `retry_last` 처럼 녹음을 버린 것으로 보지 않아 남긴다. 명령 방식은 `retry_last` 로는 남기지 않지만(받아쓰기로 다시 처리하게 되므로) 보관은 한다 — `replay --from stt` 는 명령 트레이스를 명령 프롬프트로 다시 돈다.
- **`retry_last`·다시 말하기.** `retry_last` 의 새 행은 같은 녹음을 제 ID 로 한 번 더 남긴다(행마다 제 파일이라 지우기 규칙이 단순하다). 다시 말하기(D-61)는 패널 안 작업이라 새 행이 없어 남기지 않는다.
- **기록 지우기와 보존 기간.** 앱에는 아직 기록을 지우는 길(톰스톤)도 `retention_days` 정리도 없다(코드 검색). 정리는 둘을 미리 받는다: 톰스톤인 발화의 파일은 바로, 행이 없는 파일(보존 기간 정리가 행을 실제로 지운 경우)은 쓴 지 5분 지나면 지운다. 5분 유예는 파일을 쓴 뒤 행을 기록하기 전에 다른 발화의 정리가 끼어드는 경쟁 때문이다.
- **끄면 모두 지운다.** 「켰을 때만 보관」이므로 끈 뒤 남은 오디오는 지운다(1분 안). 설정 값을 바꾸는 것이 아니라 데이터라 규칙 6 과 부딪히지 않는다.
- **정리 시점.** 앱 시작, 1분마다, 보관 직후. `hours` 는 시간 단위라 1분 간격이면 충분하다. 앱이 꺼져 있는 동안에는 지우지 않는다(CLI 는 `purge-audio` 말고는 지우지 않는다 — `replay` 의 부작용은 「없음」이다).
- **`--from stt` 의 STT 설정.** 변형을 얹은 설정의 STT 다. 지금 변형 키(`llm`·`model`·`style`·`rules`·`instructions`)는 STT 를 바꾸지 않으므로 실제로는 지금 설정의 STT 다. 맥락·명령 트레이스는 저장된 선택 텍스트에서 `selection::context_terms` 로 용어를 다시 뽑아 앞에 두고 수를 싣는다(D-65 덤프 지우기가 같게 걸린다). 선택을 저장하지 않았으면 용어 없이(`context: not_stored`). 명령 트레이스를 저장 선택 없이 돌리면 지금처럼 `no_selection` 으로 건너뛴다.
- **오디오 없는 트레이스.** 설계 「오디오가 없는 트레이스도 LLM 단계 다시 돌리기는 된다」와 기존 `no_input` 처럼 실행을 실패시키지 않고 `skipped`(`no_audio`)로 남기고, 경고(표준 오류·결과 `warnings`)로 수를 알린다. 파일이 깨졌으면 `audio_unreadable`.
- **STT 를 미리 만든다.** LLM 체인처럼 첫 호출 전에 STT 체인(이 기기 모델 올리기 포함)을 모두 만든다. 못 만들면 아무것도 부르지 않고 실행 기록도 열지 않는다.
- **결정 문서는 쓰지 않았다.** 설계와 어긋나는 것이 없고 설계가 정하지 않은 세부(위)만 정했다. `git fetch` 뒤 main 의 마지막 결정은 D-66 이다(D-67 은 비어 있다).

## 원본과 다르게 한 것

- 없다고 판단한다. 설계가 「그때까지 `--from stt` 는 오류다」라고 적어 둔 문장을 지금 규칙으로 고쳤다.
- `compare --from stt` 는 거부한다. 설계 표의 `compare` 는 `[--from replace|llm]` 이라 설계대로지만, 지금까지는 `stt` 를 받아 「오디오가 없다」 오류를 냈으니 오류 문구가 바뀐 것이다. MCP `compare_variants` 의 `from: "stt"` 도 같다.
- **설정 화면 자리는 만들지 않았다.** config.md 「1단계 설정 화면」이 「기록」을 화면 없는 설정(내보내 고친 뒤 가져옴)으로 둔다.

## 검증

- `cargo fmt --all --check` 통과.
- `cargo clippy --workspace --all-targets -- -D warnings` 통과.
- `cargo test --workspace --no-fail-fast`: 1739 통과, 0 실패, 56 ignored(`paste::macos` 5개 실행).
- UI(`apps/desktop/ui`): `pnpm test` 158 통과·0 실패, `typecheck`·`lint` 통과. 바인딩은 바뀌지 않았다(UI 로 가는 타입을 고치지 않았다).
- 새 시험: runtime `recent_audio` 8개, store 1개, core 플레이그라운드 5개(`compare_refuses_from_stt` 는 옛 `from_stt_is_refused_without_stored_audio` 를 바꾼 것), CLI `playground` 2개(`replay_from_stt_sends_the_kept_audio_to_stt` — 가짜 원격 STT·LLM, Earshot, 톤 WAV — 와 `purge_audio_removes_the_kept_audio`), 앱 `dictation` 4개. 고친 시험: CLI `failures_leave_stdout_empty`(`compare --from stt` 거부), CLI `mcp`(`from: "stt"` 가 `no_audio` 결과), `content_log`(새 `Context` 칸).

## 구분력

프로덕션 코드만 하나씩 바꿔 돌리고 `git checkout` 으로 되돌렸다. 끝에 `git status` 가 깨끗했다.

| 판정 | 되돌린 부분 | 실패한 시험 |
| --- | --- | --- |
| 꺼져 있으면 쓰지 않음 | runtime `keep` 의 꺼짐 검사 | `disabled_keeps_nothing_on_disk` |
| 〃 (앱 경로) | runtime `keep` 과 앱 `keep_recent_audio` 의 꺼짐 검사 둘 다 | `recent_audio_is_not_written_when_off` (하나만 빼면 다른 쪽이 막아 통과한다 — 두 겹이다) |
| N개 | `survivors >= count` | `prune_drops_oldest_beyond_count` |
| M시간 | `expired` | `prune_drops_older_than_hours` |
| 기록을 지운 발화 | 톰스톤 갈래 | `prune_drops_deleted_records_and_old_orphans_but_spares_files_just_written` |
| 끄면 모두 지움 | 꺼짐 갈래 | `disabled_prune_removes_everything`, `recent_audio_is_kept_with_its_trace_when_on` |
| `purge-audio` | `purge` 가 지우지 않음 | `purge_removes_only_recent_wavs`, `read_refuses_other_paths`, CLI `purge_audio_removes_the_kept_audio` |
| `--from stt` 가 보관 오디오로 STT 를 부름 | core 가 조각을 버림 | `replay_from_stt_transcribes_the_kept_audio`, `replay_from_stt_puts_the_stored_selection_terms_first` |
| 〃 | CLI 가 STT 를 넘기지 않음 | CLI `replay_from_stt_sends_the_kept_audio_to_stt` |
| 〃 | runtime 이 보관 파일을 읽지 않음 | CLI `replay_from_stt_sends_the_kept_audio_to_stt` |
| 선택 용어 | core 가 맥락 용어를 넣지 않음 | `replay_from_stt_puts_the_stored_selection_terms_first` |

## 남은 것

- **이 기기 모델(Qwen3-ASR·Whisper)로 `--from stt`** 는 시험하지 않았다(모델이 있어야 한다). CLI 시험은 원격 STT 경로만 돈다. 이 기기 경로는 `talkloft eval` 과 같은 `runtime::stt::load_stt` 를 부른다.
- 변형에 STT 키(`--stt`·모델·언어)가 없다. D-56 「대가」가 말한 「다른 STT 모델로 다시 받아쓰기」를 하려면 변형 키를 더하는 설계 보완이 필요하다(설계에 없어 만들지 않았다).
- 예상 호출 수는 받아쓰기 전에 세므로 `--from stt` 에서 짧은 발화 건너뛰기를 모른다(많게 센다). STT 호출 수(원격 STT 비용)는 세지 않는다.
- `keep_audio`(디버그)는 여전히 구현이 없다.
- 앱이 기록을 지우거나 `retention_days` 로 정리하는 길이 생기면, 그 길이 보관 오디오를 바로 지우게 할지(지금은 1분 안의 정리가 지운다) 그때 본다.
- AGENTS.md(생성물, 소스는 `.ruler/AGENTS.md`)·implementation-guide.md 의 「그 전에 남은 것은 … 최근 오디오 보관과 `replay --from stt`」 문장은 병합 뒤 코디네이터가 고친다(이 브랜치에서는 손대지 않았다). 다음은 안 3 원인 조사다.
- **디스크 용량 상한이 없다.** 개수 상한(`count`)만 있고 녹음 길이 상한이 없다. 초당 64,000바이트라 20개 × 1분이면 약 77 MB, 20개 × 5분이면 약 384 MB 다. 기본 꺼짐이라 두었다(리뷰 지적 4).
- **정리·`purge-audio` 뒤에도 기록의 `audio_path` 가 남는다.** 기록 DB 를 쓰지 않으려는 것이다(CLI 는 기록 DB 에 쓰지 않는다). `read` 가 `None` → `no_audio` 라 동작은 맞지만 `traces show` 는 없는 파일의 경로를 보인다(리뷰 지적 5).
- **MCP `--redact` 가 새 `stt` 칸을 통째로 가린다.** 허용 목록 방식이라 `results[].stt.*`·`original.raw_text` 가 기본으로 가려진다(개인정보 쪽은 안전). `stt.status`·`provider`·`model`·`language` 같은 메타데이터도 가려져 마스킹 모드에서 `--from stt` 결과를 판단하기 어렵다. 허용 목록(`crates/mcp/src/redact.rs`)에 넷을 더할지는 후속으로 정한다(리뷰 지적 6).
- 변형의 STT 키 부재(위 둘째 항목)와 예상 호출 수에 원격 STT 호출이 들지 않는 것은 함께 설계 보완(새 결정)으로 넘긴다(리뷰 지적 7).

## 앱 확인에서 볼 것

manual-check.md 「최근 오디오 보관」·「`replay --from stt`」 행이다. 요점:

- 기본(꺼짐)에서 받아써도 데이터 폴더에 `audio/` 가 생기지 않는다.
- 켜고 `count: 3` 으로 다섯 번 받아쓰면 새것 3개만 남는다(1분 안). 녹음 중 취소한 발화는 파일이 없다. 권한 0600/0700.
- 끄면 1분 안에 비고, `purge-audio` 가 바로 비운다.
- 이 기기 모델로 `replay <ID> --from stt --json` 의 `stt.text` 가 `original.raw_text` 와 거의 같다. 맥락 방식 발화면 `stt.context_terms` 가 선택 용어 수다.
- 로그에는 발화 ID·경로·개수만 있다.
- 안 3 조사: 보관 파일(`audio/recent/<ID>.wav`)로 말소리 앞 0~1.4초 조각을 듣고, `--from stt` 결과의 `stt.chunks` 로 VAD 가 무엇을 잘랐는지 본다.

## 리뷰 반영 1회차

리뷰 판정은 「고친 뒤 병합」(중간 1, 낮음 2, 참고 4)이었다. 코디네이터 판정대로 셋을 고치고 넷은 「남은 것」에 적었다.

| 지적 | 처리 |
| --- | --- |
| 중간 1: 녹음 중·미리보기 패널이 열린 동안 보관을 끄면, 녹음을 시작할 때의 구성(켬)으로 판정해 파일을 썼다가 정리가 지운다(규칙 4) | 고침. 앱 `keep_recent_audio` 가 녹음을 시작할 때의 구성과 지금 구성(`(self.ctx.assembly)()`)을 둘 다 보고 둘 다 켜졌을 때만 쓴다. 시험 `turning_recent_audio_off_while_recording_writes_nothing`(켠 채 녹음 시작 → 끔 → 끝냄: `audio_path` 없음, 데이터 폴더가 생기지 않음) |
| 낮음 2: `purge-audio` 와 앱 정리가 겹치면 이미 지워진 파일을 「지우지 못했다」로 보고한다 | 고침. `remove_all` 이 `NotFound` 를 지운 것으로 센다. 시험 `files_already_removed_count_as_removed` |
| 낮음 3: 쓴 시각이 미래인 고아 파일의 유예가 0 이 된다 | 고침. `older_than` 이 쓴 시각이 지금보다 뒤면 방금 쓴 것으로 본다(읽지 못하면 지금처럼 지난 것). 시험 `a_fresh_orphan_written_in_the_future_is_spared` |
| 참고 4~7 | 「남은 것」에 적음(용량 상한, 남는 `audio_path`, MCP redact, 변형의 STT 키) |

- 구분력: 세 시험을 먼저 더해 고치기 전 코드로 돌렸고 셋 다 실패했다(`turning_recent_audio_off_while_recording_writes_nothing`, `files_already_removed_count_as_removed`, `a_fresh_orphan_written_in_the_future_is_spared`). 고친 뒤 통과했다. 고치기 전 코드가 곧 고친 부분을 되돌린 상태다.
- 문서: playground.md 「최근 오디오 보관」(둘 다 켜졌을 때만 씀, 미래 시각, 이미 없는 파일), manual-check.md 「최근 오디오 보관」 행(⑤ 녹음 중 끄기, `purge-audio` 여러 번).
- 검증: 아래 「리뷰 반영 1회차 검증」.

### 리뷰 반영 1회차 검증

- `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 통과.
- `cargo test --workspace --no-fail-fast`: 1742 통과(1739 + 새 시험 3), 0 실패, 56 ignored(`paste::macos` 5개 실행).
- UI: `pnpm test` 158 통과·0 실패, `typecheck`·`lint` 통과. 바인딩 변화 없음.
