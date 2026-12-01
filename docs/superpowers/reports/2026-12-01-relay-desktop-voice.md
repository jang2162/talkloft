# D-74 작업 E(음성 부분: 데스크톱 받아쓰기의 통합 처리) 판단 기록

[D-74](../../adr/d-74-model-relay-and-integrated-pipeline.md) 「구현 나누기」의 E 가운데 음성 트랙 몫을 하며 내린 판단과 실제 앱 확인 결과를 남긴다. 설계의 원본은 [모델 릴레이와 통합 처리](../../guides/design/relay.md)(「녹음 세션」·「데스크톱 받아쓰기(작업 E 음성)」·「선택 텍스트 맥락」)와 [플로팅 UI](../../guides/design/floating-ui.md)(「상태와 화면」)다. 앞 기록은 [relay-d](2026-11-26-relay-d.md)·[relay-ffi-f](2026-11-28-relay-ffi-f.md)·[relay-screen-e](2026-11-28-relay-screen-e.md)다.

이 브랜치는 D-70 C(`feat/ui-i18n-c`, 알약·미리보기 문구 사전)의 커밋 셋을 main 위에 옮긴 뒤 그 위에서 했다(코디네이터 결정 — 병합 순서는 D-70 C 먼저). 알약 문구는 그 사전(`i18n/{ko,en}/pill.ts`·`notice.ts`)에 더했다.

## 한 것

- **core:** `RecordingSession::abandon_integrated()` — 통합 처리 녹음의 릴레이 세션을 버리고 그 발화를 단계별로 처음부터 한다. 결과 `PipelineResult::ContextRemoved`, 트레이스 `stt_params_json.pipeline.outcome = fallback_context_removed`. 키를 떼기 직전에 불렀으면 `finish` 를 보내지 않는다. 시험 2.
- **host:** `relay::record_integrated_prompt(trace, bundle, profile, prompts)` — 기기 정리기(`device_cleaner`)와 프롬프트 출처(`dictation::prompt_source`)를 묶은 것. ffi 세션이 이것을 부르게 바꿨고(같은 동작) 데스크톱도 같은 함수를 쓴다. runtime 이 `host::dictation` 을 다시 내보내 데스크톱의 `profile_defaults`·`prompt_source` 사본을 걷었다(D-72 작업 C 리뷰가 남긴 일).
- **데스크톱 `dictation/`:**
  - 받아쓰기 방식이면 `LlmSource::integrated`(기본 `Assembly::integrated_pipeline`, ffi 와 같은 고르기)로 `start_integrated` 를 연다. 만들지 못하면 `warn` 한 줄 뒤 단계별. 명령 방식은 늘 단계별. `retry_last` 도 남은 녹음에 새 세션을 연다. 미리보기 패널의 다시 말하기는 단계별.
  - 통합 처리면 기기 STT 가 없어도(모델 없음) 빈 체인으로 녹음한다(ffi 와 같다). 기기 준비 운전(`warm`)은 부르지 않는다.
  - 세션 열기를 선택 텍스트가 정해질 때까지 미루는 래퍼 `RelayOpen`(아래 판단). 열린 뒤 `Backspace` 면 `abandon_integrated`.
  - 릴레이 결과는 기기에서 다시 정리하지 않고, 기록 전에 `record_integrated_prompt`(실제로 실은 묶음).
  - 폴백 알림 `Notice::RelayFallback { reason, inserted }`, `RelayFallbackReason`.
  - 알약: `PillState::Recording.warming`, `PillStage::Relay { loading_model }`. `RecordingSession::warming()` 을 알약으로 옮기는 작업(`spawn_relay_warming`).
  - 시험 11(가짜 릴레이 `FakeRelay`).
- **UI:** 알약 view(녹음 줄의 「모델을 올리는 중」, 「릴레이에서 처리 중」, 진행선 1단계), 폴백 알림 문구·색, ko/en. 시험 2.
- **「아직 단계별」 걷기:** `DESKTOP_USES_INTEGRATED`·`desktopNotice`·`DesktopNotice` 부품·`desktopNotYet`·`now*` 문구와 그 시험 단언을 걷고, 전송 표시·intro·통합 처리 hint·부작용 ① 두 문장·프로필 `pipelineHint` 를 efad7e0 앞의 현재형으로 되돌렸다. `RelayScreenView.steps_disclosure` 도 쓰는 곳이 없어져 걷었다(바인딩 재생성). 렌더 시험은 「경고가 없고 현재형 문장이 있다」로 바꿨다.
- **문서:** relay.md(「지금 코드에 있는 것」, 녹음 세션의 맥락 폴백, 결과·트레이스 값, host 표, 「데스크톱 화면」의 경고 문단, 새 절 「데스크톱 받아쓰기(작업 E 음성)」·「선택 텍스트 맥락」), floating-ui.md(녹음·처리 줄, 폴백 알림), config.md(프로필 처리 방식 줄의 경고 문장), relay-screen-e 판단 기록 「남은 것」에 이은 날짜 한 줄.

## 브리프·결정에 없던 판단

| 자리 | 고른 것 | 까닭 |
| --- | --- | --- |
| 선택 텍스트 맥락과 통합 처리 | **코디네이터 결정(2026-12-01):** 세션 열기를 선택이 정해질 때까지(접근성은 즉시, 복사 키는 `SELECTION_WAIT` 1초까지) 미루고 그때의 맥락을 싣는다. 열린 뒤 `Backspace` 로 빼면 릴레이 세션을 버리고 단계별로 처음부터(`fallback_context_removed`) | 단계별은 선택이 정리 때 나가 녹음 중 뺄 수 있는데, 통합 처리 묶음은 열 때 한 번 실리고 고칠 길이 없다. 대가: `Backspace` 전에 선택이 이미 사용자의 릴레이로 갔다(릴레이는 내용을 저장·로그하지 않는다) — relay.md 「선택 텍스트 맥락」 |
| 미루는 자리 | core 를 고치지 않고 앱 쪽 `PipelineProvider` 래퍼(`RelayOpen`)의 `open` 에서 기다린다 | core 의 열기는 이미 작업 안에서 돌고 조각은 큐에 쌓인다 — 미뤄도 오디오를 잃지 않는다. 열기 시간 제한(10초) 안이다 |
| 「실었다」와 「뺐다」의 엇갈림 | `SelectionSlot` 에 `read`·`sent_to_relay` 를 두고, 열기(`for_relay`)와 `Backspace`(`drop_selection`)가 같은 잠금 안에서 읽고 적는다 | 열기가 맥락을 읽은 직후 `Backspace` 가 오면 「뺐는데 실림」이 된다. 같은 잠금이면 둘 중 하나가 다른 쪽을 본다 |
| 열기가 읽기를 기다리는 신호 | 녹음 시작의 읽기 뒤 `mark_read()`(읽지 않기로 했어도) | 세션은 선택을 읽기 전에 만들어진다(마이크가 먼저 열려야 말 앞부분을 잃지 않는다). 신호 없이 `settled` 만 보면 읽기 전에 열려 맥락이 빠질 수 있다 |
| 맥락 폴백의 기록 값 | core 에 `PipelineResult::ContextRemoved` 하나를 더했다 | 코디네이터: 기존 값을 억지로 쓰지 않는다. 기록 DB 스키마는 그대로(JSON 칸 안). 이 값은 `stt_params_json` 째 기록 동기화(D-71 작업 D)에 실린다 — 종단간 암호화이고 내용이 없으며, 그 값을 읽어 갈래를 나누는 코드는 없다(`playground/query.rs` 는 LLM 시도의 `outcome` 만 본다) |
| 폴백 알림 | 글이 들어갔으면 「… 이 기기에서 처리했어요」(경고 색), 받아쓰지 못했으면 「… 받아쓰지 못했어요」(오류 색, `TranscriptionFailed` 를 바꿈). 다른 알림(클립보드에만·입력 실패·무음)이 있으면 그것을 둔다. 맥락 폴백·취소는 알리지 않는다 | 폴백하면 처리한 곳이 사람이 고른 릴레이가 아니라 이 기기의 STT·정리 체인이다 — 정리 체인에 클라우드가 있으면 글이 거기로 간다. 알려야 한다. 그래도 글이 어디 있는지(클립보드)가 먼저다 |
| 키를 뗀 뒤의 알약 | 새 단계 `Relay`(진행선 1단계). 폴백하면 기기 정리 단계(2단계)로 이어진다 | 릴레이는 꼬리 전사와 정리를 한 번에 해 기기가 둘을 가르지 못한다. 단계 수는 2 그대로라 폴백해도 진행선이 넘치지 않는다 |
| 녹음 중 warming 표시 | 녹음 줄 아래(조각 글 자리)에 「모델을 올리는 중」. 우선순위는 조각 글 > 선택 공유 안내 > 「모델을 올리는 중」 > 「듣고 있어요」 | 통합 처리 녹음은 조각 글을 받지 않아(릴레이 답에 내용 없음) 그 줄이 늘 비어 있다. 선택 공유 안내는 한 번뿐인 개인정보 안내라 위에 둔다 |
| 첫 공유 안내(D-20)의 보낼 곳 | 통합 처리면 릴레이 ID, 문장은 「선택 텍스트를 받아쓰는 동안 릴레이(<ID>)에 보내요 · Backspace 로 결과에서 빼기」(영어 「Sends the selection to the relay (<ID>) as you speak · Backspace drops it from the result」) | 맥락이 정리 체인이 아니라 세션을 열 때 릴레이로 가고, Backspace 는 이미 간 것을 되돌리지 못하고 결과에서만 뺀다. 첫 판은 단계별 문장 「정리할 때 X에 보내요」를 그대로 썼고(실제 앱 `d1` 스크린샷) rebase 때 `PillSelection.relay` 로 갈랐다 |
| 다시 말하기(D-61) | 단계별 | 패널의 조각 하나를 다시 받아쓰는 작업이고, 릴레이 세션은 발화 하나를 처리해 결과의 꼴이 맞지 않는다 |
| `retry_last` | 통합 처리 프로필이면 새 릴레이 세션 | D-74 「다시 처리는 남은 PCM 으로 새 세션」 |

## 구분력

수정을 커밋(`aa2d877`·`3f69f6d`·`c59d26e`·`d1b4241`)한 뒤 프로덕션 코드를 하나씩 되돌려 해당 시험을 돌리고 `git checkout HEAD -- <파일>` 로 복구했다(매번 `git status` 깨끗).

| 되돌린 것 | 실패한 시험 |
| --- | --- |
| M1 `abandon_integrated` 가 아무것도 하지 않음 | core `abandoning_after_the_open_…`, `abandoning_before_the_release_…` |
| M2 데스크톱이 통합 처리로 시작하지 않음 | 데스크톱 통합 처리 시험 8(삽입·폴백 둘·Backspace·취소·retry·맥락 묶음·warming) |
| M3 `Backspace` 가 릴레이를 버리지 않음 | `backspace_after_the_open_drops_the_relay_…` |
| M4 열기가 녹음 시작의 읽기를 기다리지 않음 | `the_relay_open_and_backspace_agree_on_what_was_sent` |
| M5 릴레이 결과를 기기에서 다시 정리 | `an_integrated_dictation_inserts_the_relay_text_once_…` |
| M6 기기 프롬프트를 기록하지 않음 | 같은 시험(`prompt_version_id` 열) |
| M7 폴백 알림을 내지 않음 | 폴백 시험 셋 |
| M8 warming 을 알약으로 옮기지 않음 | `warming_shows_on_the_recording_pill_and_the_relay_stage` |
| M9 `retry_last` 를 단계별로 | `retry_last_opens_a_new_relay_session` |
| U1 릴레이 단계를 「받아쓰는 중」으로 | `view.test.ts` 통합 처리·폴백 알림 |
| U2 폴백 알림 색을 `info` 로 | `view.test.ts` 폴백 알림 |
| U3 전송 표시를 조건형으로 되돌림 | `render.test.ts` 릴레이 화면, `relayLogic.test.ts` 전송 표시 |
| U4 녹음 `warming` 을 view 로 넘기지 않음 | `view.test.ts` 통합 처리 |

M4 는 흐름 시험(`the_selection_context_rides_in_the_bundle_of_the_deferred_open`)으로는 잡히지 않는다 — 시험 런타임에서는 `start()` 가 읽기를 마친 뒤에야 열기 작업이 돈다. 그래서 `SelectionSlot` 을 직접 보는 시험을 따로 두었다.

## 검증

- `cargo fmt --all --check`: 통과.
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 없음.
- `cargo test --workspace --no-fail-fast`: 시험 묶음 106개, 통과 2457·실패 0·무시 66(마지막 트리에서 다시 돌려 같은 수). 바인딩을 다시 만들어도 diff 없음. 새 시험: core 2, 데스크톱 받아쓰기 11.
- 데스크톱 바인딩(`cargo run -p talkloft-app --example export_bindings`): diff 를 커밋했다(`Notice::RelayFallback`·`RelayFallbackReason`·`PillStage::Relay`·`PillState::Recording.warming`, `steps_disclosure` 걷음). ffi 겉면은 그대로다(바인딩 재생성 대상 아님).
- UI(CI 와 같은 명령): `typecheck`·`lint` 통과, `test` 378개 통과·실패 0, `build` 성공(청크 크기 경고는 앞부터 있던 것).

## 실제 앱 확인 (음성)

이 워크트리에서 `scripts/macos-dev-build.sh`(Developer ID 서명)로 번들을 빌드해 띄우고, `say -v Yuna` 를 스피커로 틀어 내장 마이크로 받았다. 붙여넣기 대상은 워커가 연 TextEdit 의 빈 `.txt`(scratchpad)였다.

- **데이터:** 실제 `settings.db`(판 1)·`talkloft.db` 를 `VACUUM INTO` 로 가짜 `HOME` 의 데이터 폴더에 복사하고 `onboarding.json`·`device_id` 를 두고 모델 폴더만 링크했다(D-70 C 와 같은 방법). 사본에만 가져오기로 녹음 키 `ctrl+option+shift+r`(토글)과 `pipeline: { mode: integrated, relay: vtest, relays.vtest: { base_url: http://127.0.0.1:47812, token: keychain:relay-vtest } }` 를 넣었다.
- **릴레이:** 이 워크트리의 `talkloft-relay` 를 `127.0.0.1:47812`(데이터 폴더 scratchpad, `token create --name mac-voice-test`), 업스트림은 파이썬 가짜 HTTP 서버 `127.0.0.1:47811`(STT 는 고정 글, LLM 준비 운전 `max_tokens: 1` 은 6초 늦게 답함, 본문을 남기지 않음).
- **키체인(겪은 것):** 처음에 토큰을 실제 로그인 키체인(`talkloft`/`relay-vtest`, `-A`)에 넣고 가짜 `HOME` 에 실제 `~/Library/Keychains` 를 링크했더니 CLI 가 「로그인 키체인 암호」를 묻는 대화상자를 띄웠다. 암호를 넣지 않고 「거부」로 닫고(두 번), 실제 키체인의 그 항목을 지우고 링크를 걷었다. 대신 가짜 `HOME` 안에 시험 키체인(`vtest.keychain-db`, 암호 아는 것)을 만들고 `login.keychain-db` 로 링크해 기본 키체인으로 잡고, 항목의 부분 목록에 서명 팀 ID(`teamid:7M5CDA7V54`)를 넣자 대화상자 없이 읽혔다(`talkloft relay check vtest`: 연결됨, 업스트림 둘 up). 실제 사용자 키체인 목록·기본 키체인은 처음과 같다(끝에 확인).

스크린샷(알약 둘레만 잘라 남김, 사람의 다른 창이 든 전체 화면은 지웠다)은 `/private/tmp/claude-501/-Users-jang2162-Projects-Personal--worktrees-talkloft-relay-desktop-voice/d34b3e31-9baf-404b-a88e-3411f25325fd/scratchpad/shots/` 에 있다.

| 확인 | 본 것 | 파일 |
| --- | --- | --- |
| (c) 녹음 중 warming | 「메신저」·녹음 점·0:05, 조각 줄 「모델을 올리는 중」 | `a2-recording-crop.png` |
| 키를 뗀 뒤 | 「메신저 · 릴레이에서 처리 중」, 진행선 첫 칸 | `a3-processing-crop.png` |
| (a) 통합 처리 입력 | TextEdit 에 릴레이 STT 글 「릴레이가 받아 적은 말」(가짜 업스트림 글, 말한 내용과 다름 — 릴레이 결과라는 표시). 짧은 발화라 릴레이가 정리를 건너뜀(`short_utterance`). 두 번째 회차(긴 글)는 릴레이가 정리를 불렀고 가짜 LLM 답이 출력 검사에 걸려 릴레이 안에서 `raw` 로 끝남(`fallback_invalid_output`, 규칙 10 — 기기 폴백 아님) | — |
| (d) 기록·트레이스 | `stt_params_json.pipeline = { relay: vtest, outcome: ok, prompt_version_id: sha256:0295…, stt_failed_attempts: [] }`, STT 모델 `fake-whisper`. 정리를 부른 회차는 행의 `prompt_version_id` 가 릴레이 값과 같았다(기기가 같은 묶음으로 조립한 판이 일치) | 사본 DB 조회 |
| (b) 릴레이를 끈 폴백 | 릴레이를 끄고 받아쓰니 이 기기 STT(Qwen3-ASR-1.7B)의 「릴레이가 꺼져 있어도 받아쓰기는 됩니다.」가 한 번만 들어감, 알림 「릴레이에 닿지 않아 이 기기에서 처리했어요」(경고 아이콘), 기록 `outcome: fallback_unavailable` | `c1-notice-crop.png` |
| 맥락과 Backspace | TextEdit 글 전체(129자)를 고른 채 녹음: 알약에 「129자」 칩과 「선택 텍스트를 정리할 때 vtest에 보내요 · Backspace 로 빼기」, 로그 `integrated session opens selection_chars=129`. `Backspace` 뒤 로그 `integrated pipeline abandoned` → `selection context removed; transcribing in steps`, 알약은 「듣고 있어요」, 이 기기 STT 글 「맥락을 빼고 다시 받았습니다.」 한 번, 알림 없음, 기록 `mode: dictate`·`outcome: fallback_context_removed` | `d1-recording-selection-crop.png`, `d2-after-backspace-crop.png` |

- **보지 못한 것:** 릴레이가 정리한 글(LLM 결과)이 들어가는 회차 — 가짜 LLM 답이 출력 검사의 비율 범위를 벗어났다. 그 길은 Rust 시험(가짜 릴레이)과 ffi 루프백 시험이 본다. 「릴레이」 설정 화면에서 경고가 사라진 것은 렌더 시험으로만 봤다(설정 창은 띄우지 않았다). 영어 화면은 UI 시험만.
- **관찰:** 첫 Backspace 회차는 osascript 의 Cmd+A 가 TextEdit 에 먹지 않아 선택이 없었고(`read=Nothing`), `Backspace` 는 녹음 단축키가 아니라 TextEdit 로 가 시험 문서의 「.」 하나를 지웠다. 메뉴 「모두 선택」으로 다시 했다.

### 띄운 것 / 끈 것, 바꾼 것 / 되돌린 것

- 띄운 것: 이 워크트리 번들의 `talkloft-app`(가짜 `HOME`), `talkloft-relay`(`127.0.0.1:47812`, 회차 사이에 한 번 끄고 다시 띄움), 가짜 업스트림(`127.0.0.1:47811`), TextEdit(시험 `.txt` 하나). 모두 껐고 두 포트가 비었다.
- 실제 데이터 폴더: 쓰지 않았다. 끝에 실제 `settings.db`·`talkloft.db` 의 `.dump` 해시가 시작 때와 같았고 설정 DB 판은 1 그대로다.
- 실제 키체인: `talkloft`/`relay-vtest` 항목을 잠깐 넣었다가 지웠다(남지 않음 확인). 그 사이 SecurityAgent 대화상자가 두 번 떴고 둘 다 암호 없이 「거부」로 닫았다. 사용자 키체인 목록·기본 키체인은 그대로다. 시험 키체인은 `security delete-keychain` 으로 지웠다.
- 클립보드: 앱의 붙여넣기가 매번 앞 클립보드를 되돌렸다(로그 `restored previous clipboard`). 따로 저장·복원하지 않았다.
- 가짜 데이터 폴더·DB 사본·릴레이 토큰 DB·시험 `.txt` 는 지웠다. 남긴 것: 알약 자른 스크린샷 5장, 앱 로그 사본(내용 없음), 릴레이·가짜 서버 로그, 시험 스크립트.

## 사람이 확인할 것

- 실제 릴레이(실제 업스트림 STT·LLM)로 통합 처리 받아쓰기를 해 릴레이가 정리한 글이 들어가는지, 준비 운전이 긴 서버에서 「모델을 올리는 중」이 녹음 중·키를 뗀 뒤 자연스러운지.
- 「릴레이」 설정 화면과 프로필 「처리 방식」 칸에 경고가 없고 전송 표시가 현재형인지(영어 화면 포함).
- 폴백 알림 문구(특히 「릴레이가 이 기기의 토큰을 받지 않아 …」)가 읽히는지.

## 남은 것

- 가짜 HOME 으로 앱을 띄우는 실제 앱 확인은 키체인이 HOME 에서 정해져, 키를 쓰는 확인이면 시험 키체인(부분 목록에 서명 팀 ID)이 필요하다 — 다음 음성 트랙 확인이 참고할 것.

## rebase 와 첫 공유 문구 (2026-12-01)

D-70 C 가 리뷰 수정(`bcdf6c8`·`84f325f`)을 더해 main 에 병합됐다(`1726999`). 이 브랜치의 D-70 C 사본 커밋 셋을 버리고 이 작업의 커밋 다섯을 `1726999` 위로 옮겼다 — 충돌은 없었다(알약 `view.ts`·`pill.ts` 는 main 의 짧아진 선택 칩·영어 머리를 그대로 두고 이 작업의 릴레이 단계·폴백 알림만 더한 꼴이다). 실제 앱은 다시 띄우지 않았다.

첫 공유 안내를 통합 처리용으로 갈랐다(위 판단 표). `PillSelection` 에 `relay` 칸을 더하고(바인딩 재생성) 알약이 문장을 고른다. 시험: `view.test.ts` 「통합 처리 녹음의 첫 공유 안내…」(ko/en, 단계별 문장 그대로, 처음이 아니면 없음), Rust `the_selection_context_rides_in_the_bundle_of_the_deferred_open` 에 선택 칩의 `relay` 단언. 구분력: 문장 고르기를 단계별로 되돌리면 그 UI 시험이, 칩의 `relay` 를 늘 거짓으로 두면 그 Rust 시험이 실패했다(커밋 뒤 되돌리고 `git checkout HEAD --` 로 복구, `git status` 깨끗).

검증(합친 트리, main `1726999` + 이 작업 여섯 커밋): `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 없음, `cargo test --workspace --no-fail-fast` 시험 묶음 106개 통과 2457·실패 0·무시 66, 데스크톱 바인딩 다시 만들어도 diff 없음. UI: `typecheck`·`lint` 통과, `test` 380개 통과·실패 0, `build` 성공.

## 리뷰 반영 (2026-12-01, 리뷰 판정 「고친 뒤 병합」)

main `1726999` 위 그대로다. 실제 앱은 띄우지 않았다.

| 지적 | 반영 |
| --- | --- |
| 1. `for_relay` 의 `settled(SELECTION_WAIT)` 를 지워도 받아쓰기 시험이 모두 통과한다 | 복사 키 대체 시험 둘: `a_copied_selection_within_the_wait_rides_in_the_bundle`(200 ms 뒤 온 선택이 묶음에 실리고 기록은 `dictate_with_context` — 복사로 읽은 선택이라 미리보기를 지나 넣는다), `a_copied_selection_after_the_wait_is_dropped_and_the_session_opens_without_it`(1.5초 뒤 온 선택: 맥락 없이 열리고, 녹음 중에 온 늦은 결과는 알약·기록·입력 어디에도 없다). 둘째 시험의 첫 판은 키를 바로 떼 늦은 결과가 처리 뒤에 와서 「버림」을 되돌려도 통과했다 — 녹음을 늦은 결과가 온 뒤까지 끌게 고쳤다 |
| 2. core `abandoning_before_the_release_…` 설명이 실제로 지나는 길과 다르다 | 설명을 「조각 큐가 열린 동안 작업의 `biased` `select!` 버림 갈래가 받는다」로 고치고, 큐가 닫힌 뒤의 검사는 이 시험이 지나지 않는다고 적었다 |
| 3. runtime 의 새 `pub use dictation` 이 「동기화 구동」 doc 주석에 붙었다 | `dictation`·`relay`·`sync` 다시 내보내기가 각자 doc 을 갖는다(`relay` 위에 있던 「동기화 구동」 주석은 원래 `sync` 몫이라 그 자리로 옮겼다) |
| 4. 릴레이를 만들지 못해 단계별로 연 녹음도 첫 공유 안내가 릴레이 ID 를 고른다 | `first_share` 가 설정(`integrated_relay`) 대신 이 녹음이 실제로 연 릴레이 ID 를 받는다(`read_selection`·`spawn_copy_selection` 을 거쳐 넘김. 인자가 8개가 돼 clippy `too_many_arguments` 가 걸려 `read_selection` 은 `profile` 을 `choice` 로 구한다). 시험 `a_relay_that_cannot_be_built_does_not_name_the_relay_in_the_first_share_notice`(설정은 통합 처리·릴레이 `home`, 고르기는 실패 → 안내는 `anthropic-fast`, 칩 `relay: false`, 기록에 `pipeline` 없음) |

구분력(수정을 커밋 `ff3e7db`·`2e6a39e` 한 뒤 되돌리고 `git checkout HEAD --` 로 복구, 매번 `git status` 깨끗):

| 되돌림 | 실패한 시험 |
| --- | --- |
| `for_relay` 에서 `settled` 를 뺌 | `a_copied_selection_within_the_wait_rides_in_the_bundle` |
| `settled` 가 시간을 넘겨도 「뺌」으로 적지 않음(늦은 결과 받음) | `a_copied_selection_after_the_wait_is_dropped_…` |
| 첫 공유 안내가 설정의 릴레이를 고름 | `a_relay_that_cannot_be_built_does_not_name_the_relay_…` |

검증(리뷰 반영 트리): `cargo fmt --all --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 경고 없음, `cargo test --workspace --no-fail-fast` 시험 묶음 106개 통과 2460·실패 0·무시 66(데스크톱 받아쓰기 191), 데스크톱 바인딩 다시 만들어도 diff 없음. UI: `typecheck`·`lint` 통과, `test` 380개 통과·실패 0, `build` 성공.
