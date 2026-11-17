# 최근 오디오 보관과 `replay --from stt` 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `history.keep_recent_audio` 를 켰을 때만 녹음 전체를 데이터 폴더에 짧게 보관하고, `talkloft replay --from stt` 가 그 오디오로 STT 부터 다시 돌린다.

**Architecture:** 파일 다루기는 runtime `recent_audio`(쓰기·읽기·지우기·정리) 한 곳이다. 앱의 받아쓰기 흐름은 기록 직전에 보관하고(`utterance.audio_path`), 앱의 1초 틱이 1분마다 정리한다. core 플레이그라운드는 STT 를 trait(`SttReplay`·`VariantStt`)으로 받아 보관 오디오 조각을 앱과 같은 `StreamingTranscriber` → 사전 치환 → 정리 경로로 돌린다. CLI 는 runtime 구현을 넣는다.

**Tech Stack:** Rust(core·runtime·store·cli·desktop), hound(WAV), wiremock(CLI 시험의 원격 STT·LLM).

**Spec:** `docs/guides/design/playground.md` 「최근 오디오 보관 (선택)」·「CLI」, `docs/guides/design/config.md` `history`, `docs/guides/design/storage.md`, D-10·D-17·D-56, `docs/guides/design/selection-context.md` 「기록」.

## Global Constraints

- 오디오는 `keep_recent_audio.enabled` 가 거짓이면 디스크에 쓰지 않는다(구현 안내 규칙 4). 시험으로 지킨다.
- 기본값: 꺼짐, `count` 20, `hours` 24. 오래된 것부터 지운다.
- 로그에는 발화 ID·오디오 경로·개수만(규칙 3). 받아쓴 내용은 싣지 않는다.
- core 는 파일·네트워크·STT 엔진을 모른다(규칙 1).
- 암호화하지 않는다(D-10: OS 디스크 암호화에 맡긴다). unix 에서 폴더 0700, 파일 0600(`playground/runs/` 와 같다).
- 설정 화면은 만들지 않는다: config.md 「1단계 설정 화면」이 「기록」을 화면 없는 설정으로 둔다.

## 판단 (판단 기록에 옮긴다)

- **무엇을 보관하나:** VAD 전 녹음 전체(`FinishedRecording.pcm`, 16 kHz 모노 f32). 다시 돌릴 때 지금 VAD 설정으로 다시 자른다(`retry_last` 와 같다). 안 3(말소리 앞 가짜 첫 조각) 조사에 VAD 전 소리가 필요하다.
- **형식·자리:** `<데이터 폴더>/audio/recent/<발화 ULID>.wav`, 32비트 float WAV(엔진 입력과 같은 값, 손실 없음). `audio_path` 에는 데이터 폴더 기준 상대 경로 `audio/recent/<ULID>.wav`. `keep_audio`(디버그, 아직 구현 없음)의 `audio/` 와 하위 폴더로 나눠 정리·`purge-audio` 가 그쪽을 건드리지 않는다.
- **무엇을 남기나:** 녹음 중 취소하지 않은 발화(받아쓰기·맥락·명령, STT 실패·무음 포함). 기록 직전에 쓰고 성공해야 `audio_path` 를 채운다. `retry_last` 의 새 행은 같은 녹음을 제 ID 로 한 번 더 남긴다. 다시 말하기(D-61)는 새 행이 아니라 남기지 않는다.
- **정리:** 꺼져 있으면 모두 지운다. 켜져 있으면 ① 행이 톰스톤이거나 없음(없음은 파일이 5분 넘게 묵었을 때만 — 쓰기와 행 기록 사이 경쟁) ② ULID 시각이 `hours` 넘게 지남 ③ 새것부터 `count` 개 밖. 앱 시작, 보관 직후, 1분마다.
- **`replay --from stt`:** 보관 파일이 없거나(`audio_path` 없음·지워짐) 다른 꼴의 경로면 `skipped`(`no_audio`). STT 는 변형을 얹은 설정의 STT(프로필 경로·언어·용어)다 — 지금 변형에는 STT 키가 없어 지금 설정의 STT 다. 맥락·명령 트레이스는 저장된 선택 텍스트에서 STT 용어를 다시 뽑아 앞에 둔다(D-65 수 포함). `compare --from stt` 는 설계(`replace|llm`)대로 거부한다.

## Review Focus

1. 꺼진 채 녹음 → `audio/recent/` 가 생기지 않아야 한다(Task 1·3 시험).
2. DB 의 `audio_path` 가 `../` 등 다른 꼴 → 읽지 않고 `no_audio`(Task 1 `read` 시험).
3. 보관 직후 다른 발화의 정리가 끼어듦 → 방금 쓴 파일을 지우지 않는다(Task 1 유예 시험).
4. 명령 방식 녹음 → 보관은 하되 `retry_last` 로는 남지 않는다(Task 3 시험).
5. 선택 텍스트를 저장하지 않은 맥락 트레이스 `--from stt` → 용어 없이, `context = not_stored`(Task 2 시험).

---

### Task 1: runtime `recent_audio` + store `gone_utterances`

**Files:** Create `crates/runtime/src/recent_audio.rs`(+ `lib.rs` 공개). Modify `crates/store/src/store.rs`, `crates/store/src/read_only.rs`(있으면). Test 같은 파일 `#[cfg(test)]`, `crates/store/src/tests.rs`.

**Interfaces (Produces):**
- `pub const RECENT_AUDIO_DIR: &str = "audio/recent";`
- `pub struct RecentAudio { dir }` / `RecentAudio::in_data_dir(&Path) -> Self`
- `fn keep(&self, settings: &KeepRecentAudio, id: UtteranceId, pcm: &[f32]) -> io::Result<Option<String>>` — 꺼져 있으면 `Ok(None)`, 파일을 만들지 않는다.
- `fn prune(&self, settings: &KeepRecentAudio, now: UnixMillis, gone: impl FnOnce(&[UtteranceId]) -> HashSet<UtteranceId>) -> usize`
- `fn purge(&self) -> io::Result<usize>` — `<ULID>.wav` 만 지운다.
- `fn read(&self, audio_path: &str) -> Result<Option<Vec<f32>>, String>` — 꼴이 `audio/recent/<ULID>.wav` 가 아니거나 파일이 없으면 `Ok(None)`.
- store: `Store::gone_utterances(&self, ids: &[UtteranceId]) -> Result<HashSet<UtteranceId>>`(톰스톤·없는 행).

- [ ] 시험: `disabled_keeps_nothing_on_disk`(폴더도 없음), `kept_audio_round_trips_exactly`(f32 같음, 0600/0700), `prune_drops_oldest_beyond_count`, `prune_drops_older_than_hours`, `prune_drops_tombstoned_and_old_orphans_but_spares_fresh_orphans`, `disabled_prune_removes_everything`, `purge_removes_only_recent_wavs`, `read_refuses_other_paths`. store: `gone_utterances_reports_tombstoned_and_missing`.
- [ ] 실패 확인 → 구현 → 통과 → 커밋.

### Task 2: core 플레이그라운드 `--from stt`

**Files:** Modify `crates/core/src/playground/{experiment.rs,mod.rs,tests.rs}`.

**Interfaces (Produces):**
- `pub trait SttReplay: Send + Sync { fn prepare(&self, settings: Arc<ConfigSet>) -> Result<Arc<dyn VariantStt>, String>; }`
- `pub trait VariantStt: Send + Sync { fn stt(&self, profile: Option<&Profile>) -> Result<(Arc<SttChain>, SttSettings), String>; fn chunks(&self, audio_path: &str) -> Result<Option<Vec<AudioChunk>>, String>; }` — 둘 다 블로킹일 수 있어 core 가 `spawn_blocking` 으로 부른다.
- `Experiment::run(self, confirmed, chains: &dyn LlmChains, stt: Option<&dyn SttReplay>, sink)` — `--from stt` 인데 `None` 이면 `PlaygroundError::Chain`.
- `RunResult::stt: Option<SttRerun>`(JSON `stt`: `text`, `status`, `chunks[{start_ms,end_ms,text,provider,model}]`, `model`, `vocabulary_len`, `context_terms`, `vocabulary_echo_chunks`, `failed_attempts`), `Original::raw_text`.
- `PlaygroundError::NoAudio` 를 없애고 `PlaygroundError::SttCompare`(compare 는 stt 를 받지 않음).

- [ ] 시험: `replay_from_stt_transcribes_the_kept_audio`(가짜 STT 가 보관 조각을 받고 결과 텍스트가 치환·정리를 지남), `replay_from_stt_skips_traces_without_audio`(`no_audio`, 호출 0), `replay_from_stt_puts_the_stored_selection_terms_first`(맥락 트레이스: 요청 용어 앞에 선택 용어, `context_terms` 수), 선택을 저장하지 않으면 용어 없음 + `not_stored`, `compare_refuses_from_stt`.
- [ ] 실패 확인 → 구현 → 통과 → 커밋.

### Task 3: 앱 받아쓰기에서 보관·정리

**Files:** Modify `apps/desktop/src-tauri/src/dictation/mod.rs`(+tests), `apps/desktop/src-tauri/src/shell/mod.rs`.

**Interfaces:** `Context::recent_audio: RecentAudio`. `Job::audio: Option<Arc<[f32]>>`. `finish` 가 취소되지 않았으면 명령 방식도 PCM 을 받고(`retry_last` 는 받아쓰기만), `process` 가 `traces.record` 직전에 `spawn_blocking` 으로 `keep` → `trace.audio_path` → 기록 → `prune`. core `Trace` 에 `pub audio_path: Option<String>`(`to_new_utterance` 가 싣는다).

- [ ] 시험(dictation tests): `recent_audio_is_not_written_when_off`, `recent_audio_is_kept_with_its_trace_when_on`(파일·`audio_path`), `a_command_recording_is_kept_but_not_for_retry`, `a_cancelled_recording_is_not_kept`.
- [ ] 앱 시작·1분 틱 정리(`Services::tick`).
- [ ] 실패 확인 → 구현 → 통과 → 커밋.

### Task 4: CLI `--from stt`·`traces purge-audio`

**Files:** Create `crates/runtime/src/playground_stt.rs`(`AssemblySttReplay`). Modify `apps/cli/src/{playground.rs,traces.rs,mcp.rs}`, `apps/cli/tests/{playground.rs,traces.rs}`.

**Interfaces:** `AssemblySttReplay::new(data_dir, secrets, engine: EngineSupervisor, vad: VadResources)` 가 `SttReplay` 를 구현한다. 경로는 앱·eval 과 같다(`Local`·`RemoteOnly`·`RemoteFirst`, 이 기기 모델을 못 쓰면 원격만). `talkloft traces purge-audio [--db] [--json]` 은 기록 DB 폴더의 `audio/recent/` 를 비우고 지운 수를 낸다(DB 를 열지 않는다).

- [ ] 시험: `replay_from_stt_sends_the_kept_audio_to_stt`(가짜 원격 STT·LLM, Earshot, 톤 WAV: STT 요청 1회 이상, 결과 `stt.text`, 기록 DB 바이트 그대로), `replay_from_stt_skips_a_trace_without_audio`, `purge_audio_removes_kept_audio`.
- [ ] 실패 확인 → 구현 → 통과 → 커밋.

### Task 5: 문서·확인

- [ ] playground.md(「최근 오디오 보관」 세부, `--from` 규칙, 로드맵 음성 트랙 줄, 명령 표에 `purge-audio`), storage.md·config.md 주석, manual-check.md 행, 판단 기록 `docs/superpowers/reports/2026-11-17-recent-audio.md`, AGENTS.md·implementation-guide.md 「남은 것」.
- [ ] fmt·clippy·전체 시험·UI 시험, 구분력(네 판정), `git status` 깨끗함, 커밋.
