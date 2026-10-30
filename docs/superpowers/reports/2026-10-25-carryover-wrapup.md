# 이월 정리 판단 기록

앞 판단 기록 여섯 개([구현 1단계](2026-10-14-phase1-implementation.md), [앱·eval](2026-10-14-phase1-app-and-eval.md), [1단계 후속](2026-10-15-phase1-followups.md), [사용자 결정 반영 묶음](2026-10-17-user-decisions-impl.md), [설정 DB 묶음](2026-10-17-settings-db.md), [설정 DB 후속 묶음](2026-10-17-settings-db-followups.md)과 그 덧붙임들)의 이월 표에 열려 있던 행 131개를 나눠 정리한 판정이다. 사용자(2026-10-25)가 「40개 모두. 추천대로」로 정했다.

이월 조사(코디네이터가 띄운 조사 에이전트)는 131행을 다섯 갈래로 나눴다.

| 갈래 | 수 | 이번에 |
| --- | --- | --- |
| A 결정 없이 고칠 것 | 40 | 네 묶음(W1~W4)이 모두 처리했다. 항목 번호 #1~#40 |
| C 사용자 결정이 필요한 것 | 6 | 결정 1·2·4는 정했고 결정 3은 미뤘다(B로 옮김). 사용자 결정 22·23은 다음 수동 확인에서 정한다 |
| X 이미 풀린 것 | 12 | 닫힘 기록만 남긴다. 근거는 지금 `main`에서 다시 확인했다 |
| W Windows에서만 볼 것 | 11 | [D-40](../../adr/d-40-defer-windows-support.md)(Windows 지원 단계)으로 미룬다 |
| B 조건이 오면 다시 볼 것 | 62 | 그대로 열려 있다 |

위 여섯 기록의 이월 표는 이 기록이 정리한다(옛 기록은 고치지 않는다). 닫은 것과 열린 것은 아래 「앞 기록의 이월 항목 중 이번에 닫은 것」·「그대로 열린 것」이다. 출처는 「약어 L줄」로 적는다: I=구현 1단계, AE=앱·eval, F15=1단계 후속, UDI=사용자 결정 반영 묶음, SD=설정 DB 묶음, SDF=설정 DB 후속 묶음(L98 뒤는 그 파일 끝의 덧붙임들).

## 무엇을 했나

묶음마다 항목 번호, 출처, 결과다. 「고침」 뒤 괄호는 커밋이다.

### W1 — config·eval·traces (병합 `dac87a1`)

| # | 출처 | 결과 |
| --- | --- | --- |
| 1 | I L51 | 고침(`35d73af`). 단축키 겹침 검사가 handy-keys 별칭(`win`·`super`·`meta`=`cmd`, `return`=`enter` 등)과 좌우 없는 수정 키를 같은 키로 본다. 함께 눌리는 겹침은 오류, 수정 키 단독이 다른 조합의 앞부분이면 경고다 |
| 2 | I L52 | 고침(`35d73af`). `ctrl+plus`·`right_fn`·수정 키 밖 키 둘(`ctrl+a+b`)을 설정 검증이 거부한다. Windows `fn` 경고는 D-40 단계로 미뤘다 |
| 3 | I L53 | 고침(`35d73af`, `3c3e657`). 맵 키에 붙인 비밀을 참조 오류 문구·키 경로·YAML 파싱 진단에서 가린다. `-`·`_`·`.`로 끊긴 토큰도 가리고, 낱말 조각만으로 된 제공자 ID(`openrouter-claude-sonnet-4-5-20250929`)는 보인다 |
| 4 | I L54 | 고침(`35d73af`). 정규식이 틀린 사전 규칙도 config가 값에서 뺀다(파일 경로 `dictionary`, 설정 DB 경로 `drop_unusable_rules`). core `replace.rs`의 건너뛰기는 검증을 거치지 않은 값의 방어로 남는다 |
| 5 | I L56 | 고침(`35d73af`). `vad.pause_ms`·`vad.max_chunk_ms` 0과 보낼 수 없는 `paste_keys`는 오류, RFC 3339로 못 읽는 `logging.content_debug_until`은 경고다. config.md·logging.md의 「아직 보지 않는다」를 고쳤다 |
| 6 | I L57 | 고침(`35d73af`). 「handy-keys 표기」 주석 세 곳과 기본 파일 주석을 원문이 준 문장으로 바꿨다 |
| 7 | I L73 | 고침(`d9007bc`). `eval compare`가 두 실행의 발화 집합이 다르면, `--split all`이 dev·holdout을 섞으면 경고한다 |
| 8 | I L74 | 고침(`d9007bc`). 실행 이름은 결과 폴더를 먼저 찾고, `summary.md`의 홈 경로는 `~`로, 분모 0 발화는 발화 수에서 빼고, 쓰다 실패하면 실행 폴더를 지운다 |
| 9 | I L85 | 고침(`819ebf8`). 쓰기 권한 없는 폴더의 `traces` 오류가 무엇을 하면 되는지 말하고, `diff`의 「-개」는 「재지 않음」이다 |
| 10 | AE L40 | 이미 풀림. `apps/cli/tests/eval_pipeline.rs` `eval_logs_in_the_data_folder_carry_no_content`(`166d528`) |
| 11 | F15 L40 | 고침(`d9007bc`). `model_key_of` 칸별 표 시험 `model_key_changes_with_each_part_of_the_model`. AE L35와 같은 일이다 |
| 39 | F15 L41 | 고침(`d9007bc`). eval 캐시 키에 Silero 파일은 내용 sha256, `model_path`는 크기·수정 시각(나노초)·ctime·inode를 넣는다. evaluation.md 「키가 보지 않는 것」에는 Windows의 `model_path`만 남았다 |
| 결정 4 | I L55 | 고침(`d91b8ae`). 아래 「새 결정」 |

리뷰 R1이 잡아 병합 전에 고친 것(`3c3e657`): 「이어진 영숫자 20자」 조건이 끊긴 토큰의 가림을 기준보다 약하게 만든 후퇴, YAML 파싱 진단(같은 키 두 번 등)이 가림을 거치지 않던 것.

### W2 — core·llm·audio·engine (`main`에 빨리 감기로 들어감, 끝 `bc73150`)

| # | 출처 | 결과 |
| --- | --- | --- |
| 12 | I L62 | 고침(`5534c0c`). 체인 `select!`의 `biased`에 시험 `cancel_wins_when_ready_with_the_response` |
| 13 | I L70 | 고침(`cd69428`). llm 성공 응답 본문 1 MiB 상한, 키 헤더 `set_sensitive` 시험. 추론 설정은 이미 풀림(D-29, `crates/llm/src/openai.rs`의 `reasoning_effort`, `anthropic.rs`의 `effort`) |
| 14 | I L77 | 고침(`14f9908`). VAD 오류는 첫 오류 `warn` 한 번과 녹음 끝 합계로 남기고(샘플 없음), 실패한 프레임은 다음 프리롤에 다시 들어가지 않는다 |
| 15 | I L78 | 고침(`84e4e73`). `first_audio`가 `tokio::sync::oneshot`이다. Handy 주석(`dcdf86c`, `smoothed.rs` 머리)과 PCM 버림(`source.rs` `stop_and_take`)은 이미 풀림 |
| 16 | I L81 | 고침(`78b5320`, `12f676f`). 모델 받기는 잠금을 먼저 잡고 받은 파일을 그 안에서 보며, 잠금 파일은 지우지 않는다. 빠져 있던 `Busy` 시험을 채웠다 |
| 17 | I L82 | 고침(`0605309`). 블로킹 작업이 시작하자마자 요청표를 잡고 취소 토큰을 본다. 시작 전 취소면 전사를 보내지 않는다 |
| 18 | UDI L31 | 다섯 건 처리. ① 준비 운전 직후 취소 틈은 #17의 표로 함께 풀림(`0605309`, 전용 시험 없음) ② 재로드 준비 운전 시간을 `info`로(`0a3ad97`) ③ 손 `tauri build`는 manual-check 경고 단락(`0a3ad97`, distribution.md에는 이미 있었다) ④ `replace_file` 오류가 고른 경로를 가리킨다(`a526d9c`) ⑤ 처리 작업이 패닉해도 발화를 정산한다(`2582b1d`, `SettleIfUnfinished`) |
| 35 | I L68 | 고침(`d3514be`, `6c0ebf0`). `SttSettings.vocabulary: Sensitive<Vec<String>>`. eval 캐시 키·`Entry`는 그대로 `Vec<String>`이라 캐시 형식 판은 올리지 않았다 |
| 36 | F15 L53 | 고침(`0605309`). STT 핸들이 자기 `LoadSpec`을 싣고, 엔진에 다른 모델이 올라가 있으면 핸들의 모델로 바꿔 올린 뒤 전사한다(`runs_another_model`, 경로로 비교) |
| 40 | I L76 | 고침(`61780d4`). 백엔드가 스트림 오류를 알렸으면 정지 때 2초를 기다리지 않고, 녹음 중 끊기면 끊기기 전 녹음과 `Device("input stream lost during recording")`를 낸다(core의 `audio_error`, D-30) |
| 결정 2 | SDF L155 | 고침(`9d0b2bf`). 아래 「새 결정」 |

리뷰 R2가 잡아 병합 전에 고친 것: 새 로그 시험 4개(core `dropped_fields_are_logged_at_debug`, engine `the_reload_warm_up_time_is_logged`·`unused_request_fields_are_logged_once_at_load`, audio `vad_errors_are_logged_once_and_counted_at_stop`)가 범위 구독자로 로그를 봐 병렬 실행에서 300회 중 2회 줄을 놓쳤다. 자식 프로세스와 전역 구독자 꼴로 바꿨다(`1538d47`, 각 300회 0 실패). 실모델 시험 `chain_timeout_stops_the_hung_worker`는 시험 구조 문제였다(타임아웃 뒤 다음 전사가 모델 다시 올리기와 준비 운전으로 3.1~3.9초인데 체인 제한이 2초). 다음 전사만 30초 제한 체인으로 보낸다(`bc73150`).

### W3 — platform·runtime (`main`에 빨리 감기로 들어감, 끝 `be7c3e0`)

| # | 출처 | 결과 |
| --- | --- | --- |
| 19 | SDF L118 | 고침(`9a1ad18`). macOS 붙여넣기 `on_main`이 메인 스레드를 5초(`MAIN_THREAD_LIMIT`)까지만 기다린다. 시작하지 않은 작업은 거둬 버리고 클립보드에만 남기기로, 시작했지만 못 끝낸 것은 정산 대기 뒤 「입력 확인 안 됨」으로 간다 |
| 20 | SDF L119 | 고침(`9a1ad18`). `after_an_unsettled_paste_the_next_one_takes_the_gate`가 다른 스레드에서 5초 제한으로 기다린다 |
| 21 | SDF L120 | 고침(`9a1ad18`). Enter를 보낸 뒤 복원 직전에 `changeCount`를 다시 본다(`KeptNewerCopy`) |
| 22 | SDF L121 | 고침(`9a1ad18`). 정산 대기 스레드의 잠금 독 조기 반환 두 곳에 `warn` 한 줄(내용 없음). 시험 없음 |
| 23 | SDF L122 | 고침(`9a1ad18`). `PasteInFlight::with_limit`을 `cfg(any(test, feature = "test-support"))`로 |
| 24 | F15 L36 | 고침(`eac4c44`). macOS 접근성 FFI를 `crates/platform/src/ax.rs` 한 모듈로 |
| 25 | F15 L55 | 고침(`955be97`). Secure Input 대체 등록을 누름 횟수로 세고 마지막 뗌에 내린다 |
| 26 | F15 L56 | 고침(`322c1d9`). 켜진 동안 쥔 프로세스를 다시 찾아 이름을 갱신하고(`HolderChanged`), 못 찾으면 「이미 끝난 프로세스」다. 로그는 pid만 |
| 27 | SDF L106 | 고침(`be7c3e0`). `TALKLOFT_LOG=4`처럼 숫자로 쓴 전역 수준(0~5)도 `ort` 상한으로 읽는다 |

리뷰 R3는 차단·고칠 것 없이 병합 가능으로 봤다.

### W4 — 앱·store·CI (병합 `4742e25`)

| # | 출처 | 결과 |
| --- | --- | --- |
| 28 | I L50 | 고침(`997425d`). `scripts/check-forbidden-deps.sh`가 `cargo tree --target all -e normal,build`로 core·platform의 금지 의존을 보고, CI `rust-linux` 잡이 돌린다. 시험 전용 의존과 목록 밖 크레이트는 보지 않는다(스크립트 머리 주석, workspace.md 「테스트와 CI」) |
| 29 | SD L54 | 고침(`7d1ed58`). `open_read_only`는 `ReadOnlySettingsStore`(`Deref`만, `DerefMut` 없음)를 돌려줘 `write`가 컴파일되지 않는다 |
| 30 | F15 L61 | 고침(`774a0fc`). 권한 폴링은 언마운트 뒤 결과를 버리고, 늦게 온 진행 기록은 아직 그 단계일 때만 다음으로 넘긴다(`recordThenAdvance`) |
| 31 | UDI L29 | 고침(`bec7db4`). 끊김 + 빈 텍스트 시험 `audio_cut_with_only_silent_chunks_is_empty`, `shell/ports.rs`의 낡은 주석. 모델을 늦게 올리는 60초 문제는 D-05를 기다린다 |
| 32 | I L94 | 이미 풀림. `ContentLog`는 runtime `logging/content.rs`에 있고 앱이 받아쓰기 맥락(`dictation/mod.rs`의 `content: Option<ContentLog>`)에 넣는다. `system.txt`는 runtime `logging::SystemInfo`를 CLI·앱이 같이 쓴다 |
| 33 | UDI L32 | 고침(`a730886`). 기본 `dictionary.yaml`의 `particles` 주석에 「들」·「하다」 활용형 |
| 34 | SDF L139·L140 | 고침(`ad55ad9`). `lib.rs`는 `cfg_attr(not(target_os = "macos"), allow(unused_mut))`, `open_main` 새 창 `set_focus`는 macOS에서만. Windows 교차 검사는 돌리지 못했다 |
| 37 | F15 L60 | 일부 고침(`504c254`, `15f6b06`). 알약 「녹음할 수 없어요: …」가 까닭 코드(`NotReadyReason`)를 받아 UI가 「~어요」체 문구를 고른다. 남은 경로는 아래 「새로 남긴 이월」 |
| 38 | F15 L62 | 고침(`2af10b7`). `HotkeyCommand.held`·`DictationFinished.record_style`로 단축키 연습이 실제로 누른 방식(길게·짧게)을 센다 |
| 결정 1 | SDF L52 | 고침(`8a4545b`, `15f6b06`). 아래 「새 결정」 |
| 결정 3 | I L59 | 미룸. 코드·문서 변경 없음 |

리뷰 R4가 잡아 병합 전에 고친 것(`15f6b06`): D-41 값 비교를 시험이 가리지 못했다(행 수가 같고 값만 바뀐 경우를 두 DB 시험에 더함), `Recorder`의 문서 주석이 `NotStarted`에 붙었다, workspace.md 「데스크톱 UI」의 남은 Rust 문장 경로 목록이 모자랐다.

## 새 결정

- **결정 1 → [D-41](../../adr/d-41-reuse-unchanged-upgrade-backup.md)**: 판 올리기 전 백업은 같은 판의 마지막 백업이 지금 원본과 내용이 같으면 새로 만들지 않고 그 백업을 쓴다. 내용은 `user_version`·스키마·모든 테이블 행을 값으로 비교하고, 읽지 못하면 다르다고 본다. 크기·수정 시각·`data_version`·파일 해시를 버린 이유는 D-41 「근거」. D-25를 보완하고, 백업 규칙 문장은 distribution.md 「버전과 호환」에 있다(storage.md는 거기를 가리킨다).
- **결정 2 → [D-42](../../adr/d-42-stt-dropped-field-log-level.md)**: `SttChain`이 제공자가 받지 않는 필드를 버리는 줄은 `debug`, 모델이 영구히 받지 않는 필드는 모델을 올릴 때 `info` 한 번이다. 엔진까지 온 필드(체인이 걸렀어야 할 것)는 `warn` 그대로다. `LazyStt`가 모델을 올리기 전에 버리는 경우도 `debug`다(D-42 「검토한 대안」). D-39를 보완한다.
- **결정 3(보존 정리 쿼리, 톰스톤과 수정 행의 관계)**: 보존 정리 기능을 만들 때 정한다(사용자 승인). B로 옮겨 열어 둔다.
- **결정 4(JSON Schema 자리)**: `talkloft settings schema --output <폴더>`가 스키마 파일을 쓰고(설정 DB·데이터 폴더를 열지 않는다, 같은 이름 파일이 있으면 아무것도 쓰지 않는다), 내보낸 YAML 맨 위 두 줄이 `# yaml-language-server: $schema=…`와 스키마 파일을 만드는 명령이다. 결정 문서는 따로 두지 않았다(config.md 「내보내기」와 CLI 표).

### 새로 거부하는 설정 값

W1로 설정 검증이 조여져, 이전 판에서 YAML 가져오기로 저장해 둔 아래 값이 있으면 판을 올린 뒤 설정 DB가 「읽지 못함(내용 오류)」이 된다(복구 길은 config.md 「시작할 때 설정 DB를 읽지 못하면」). 오류:

1. 단축키 표기에 수정 키 밖 키가 둘(`ctrl+a+b`)
2. `plus` 키 이름(`ctrl+plus`)
3. 좌우 `fn`(`left_fn`·`right_fn`)
4. 별칭으로 같아진 수정 키 반복(`cmd+win+a`)
5. 별칭·좌우 없는 수정 키까지 본 함께 눌리는 겹침(`cmd+e`↔`win+e`, `return`↔`enter`, `alt+space`↔`right_alt+space`), 전역 단축키끼리와 프로필↔전역
6. `vad.pause_ms`·`vad.max_chunk_ms` = 0
7. 보낼 수 없는 `profiles[].output.paste_keys`(`ctrl+f5`, `fn+v`, `ctrl+enter`, `ctrl` 단독 등)

경고(거부 아님): 수정 키 단독 단축키가 다른 단축키의 앞부분, 못 읽는 `logging.content_debug_until`, 정규식이 틀린 사전 규칙(값에서 뺀다).

이 기기의 사용자 설정 DB는 새 검증을 통과했다(F1이 읽기 전용으로 `settings export --json`, `valid: true`, 진단 0). 「판을 올리며 검증을 조이면 옛 DB가 읽지 못함이 된다」는 설계 문서에 적혀 있지 않다(R1). 배포 전이라 영향받는 사용자가 없어 이번에는 문서에 넣지 않았다.

## 합친 상태 검증

W1~W4가 모두 들어간 `main`(`bc73150`)에서 돌렸다.

| 검사 | 결과 |
| --- | --- |
| `cargo fmt --all --check` | 통과 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 경고 0 |
| `cargo test --workspace --no-fail-fast` | 결과 줄 60개, **1188 통과, 0 실패, 53 무시**. `... ok` 줄로 세면 1187이고, 한 줄(`killing_a_hung_worker_returns_promptly`)은 시험 출력과 섞여 줄 끝이 `ok`가 아니다 |
| `scripts/check-forbidden-deps.sh` | ok(core·platform에 금지 의존 없음) |
| `pnpm --dir apps/desktop/ui` `typecheck`·`lint`·`test` | 통과, 경고 0, 시험 55 통과·0 실패 |

실모델 시험(`--ignored`)은 이 검증에서 돌리지 않았다. 묶음 보고와 리뷰가 돌린 결과는 위 W2 절에 있다.

## 앞 기록의 이월 항목 중 이번에 닫은 것

### A — 고친 것(40항목, 위 「무엇을 했나」)

| 출처 | 행 | 항목 |
| --- | --- | --- |
| I | L50, L51, L52, L53, L54, L56, L57, L62, L68, L70, L73, L74, L76, L77, L78, L81, L82, L85, L94 | #28, #1, #2, #3, #4, #5, #6, #12, #35, #13, #7, #8, #40, #14, #15, #16, #17, #9, #32 |
| AE | L40 | #10 |
| F15 | L36, L40, L41, L53, L55, L56, L60, L61, L62 | #24, #11, #39, #36, #25, #26, #37, #30, #38 |
| UDI | L29, L31, L32 | #31, #18, #33 |
| SD | L54 | #29 |
| SDF | L106, L118, L119, L120, L121, L122, L139, L140 | #27, #19, #20, #21, #22, #23, #34, #34 |

I L52의 Windows `fn` 경고 부분은 D-40 단계로, F15 L60(#37)의 남은 화면 경로는 아래 「새로 남긴 이월」로 넘긴다. UDI L29의 「모델을 늦게 올리면 60초」 부분은 D-05를 기다린다.

### X — 이미 풀린 것(12항목)

근거는 지금 `main`에서 다시 봤다.

| 출처 | 무엇 | 근거 |
| --- | --- | --- |
| I L84 | engine 검증 기록 뒤 내용만 바뀐 파일 | 원문이 「그대로 둔다(models.md 에 적었다)」 |
| I L90 | 로그 `retention_days: 0`이 오늘 파일을 지움 | `crates/runtime/src/logging/retention.rs` `prune_logs` 문서 주석 「오늘 날짜 파일은 어느 기준으로도 지우지 않는다」 |
| AE L34 | `VadKey`를 손으로 채움, Silero 파일 | `apps/cli/src/eval/pipeline.rs`의 `let VadConfig {` 구조 분해, Silero 내용 해시는 #39 |
| AE L35 | 키 칸 표 시험 | F15 L40과 같은 일(#11) |
| AE L36 | 기본 경로가 작업 폴더 기준 | F15 L42 「의도한 동작 … 재검토 없음」 |
| AE L37 | snapshot `base_url` userinfo·쿼리 | `pipeline.rs` `config_snapshot`·`redact_url_secrets`, 시험 `snapshot_hides_url_userinfo_and_query_in_config` |
| AE L39 | eval이 `talkloft-store`를 직접 의존 | `crates/eval/Cargo.toml`에 없음 |
| AE L42 | 녹음 중 앞 발화 알림을 버림 | F15 ui-polish 「맡아 두었다가 그 녹음이 끝나면 차례로 보인다」 |
| AE L48 | 안내 모드 판정 기준 | onboarding.md 「상태 파일」 목록의 `Runtime::settings_created` 기준 |
| F15 L42 | `compare`·`run` 경로 | 원문 「재검토 없음」 |
| F15 L50 | `retry_last` 연타 | [D-31](../../adr/d-31-hotkeys-paste-behavior.md)로 정해지고 UDI에서 구현 |
| SD L59 | `is_empty` 재확인 시험 | 원문의 다시 볼 때가 「—」(받아들임) |

### 결정으로 닫힌 것(3항목)

| 출처 | 무엇 | 닫은 것 |
| --- | --- | --- |
| SDF L52 | 판 올리기가 계속 실패하면 백업이 쌓임(「D-38 후보」, 덧붙임에서 D-39·D-40 후보로 밀림) | D-41 |
| SDF L155 | Whisper + 용어면 조각마다 `provider ignores vocabulary; dropped` 경고 | D-42 |
| I L55 | JSON Schema를 에디터가 찾는 자리 | 결정 4 |

닫은 것은 A 40 + X 12 + 결정 3 = 55항목이다. 출처 행으로는 56행이다 — #34가 SDF L139·L140 두 행을 맡는다.

## 이번에 새로 남긴 이월

| 영역 | 무엇 | 다시 볼 때 |
| --- | --- | --- |
| platform | Secure Input이 켜진 동안 1초마다 `ioreg -d 1 -l -w 0`과 `ps`를 띄운다(`lookup_culprit`, 한 번 20~30ms). 「보안 키보드 입력」을 늘 켜 두는 사용자는 몇 시간씩 매초 fork/exec가 이어진다 | Secure Input 감시를 고칠 때. pid가 바뀔 때만 `ps`, 또는 IOKit으로 `IOConsoleUsers`를 직접 읽는다 |
| platform | 메인 스레드가 5초 넘게 걸려 클립보드에만 남기기를 늦게 끝내면, 사용자에게는 「잃음」으로 보고됐는데 텍스트가 클립보드에 오르고 다음 붙여넣기가 그것을 원래 클립보드로 저장한다. 결과는 텍스트가 클립보드에 남는 쪽이다 | 붙여넣기 경로를 고칠 때 |
| platform | 시작 뒤 5초를 넘긴 붙여넣기가 결국 `Withdrawn`으로 끝나도 그 결과는 버려져 「입력 확인 안 됨」으로 보인다(「클립보드에만 남겼어요」가 아님) | 같은 때 |
| 문서 | text-insertion.md 「붙여넣기」의 Enter 뒤 재확인(#21) 근거 문장이 실제로 막는 것보다 넓다. R3가 준 문장: 「macOS 는 Enter(켠 경우)를 보낸 뒤 복원 직전에 한 번 더 본다 — 처음 본 뒤 Enter 를 보내는 사이에 복사된 것을 덮지 않는다. Enter 에 대상 앱이 반응해 복사하는 것은 대개 복원 뒤라 그 복사가 남는다.」 | text-insertion.md를 고칠 때 |
| platform | #22의 잠금 독 `warn`, #26의 「이미 끝난 프로세스」 표시는 시험이 없다(독 든 잠금·끝난 채 남은 Secure Input을 만들 수단이 없음) | 그 수단이 생길 때 |
| 앱 | 단축키 연습 과제 문구가 hybrid 전용이라 `push_to_talk`는 둘째(탭), `toggle`·`double_tap`은 첫째(누른 채) 과제를 끝낼 수 없다. 「다음」·「건너뛰기」는 늘 눌려 진행은 막지 않는다 | 안내 화면을 다시 손볼 때. 방식별 과제 문구, 또는 onboarding.md 「단축키 연습」에 규칙 |
| 앱 | 화면에 Rust 「~다」체 문장이 그대로 붙는 경로(#37 남은 것): 준비 상태 할 일 `model_failed`·`hotkeys_not_started`·`hotkey_failed`, 모델 받기 실패와 모델 파일 `invalid`의 사유, 설정 창 명령의 오류 결과(`commands.rs`의 `map_err(|e| e.to_string())` 등). 목록은 workspace.md 「데스크톱 UI」 | 화면 문구를 다시 볼 때. 할 일 둘은 알약과 같은 방식(까닭 코드 + detail은 로그)으로 옮길 수 있고, 명령 오류는 명령마다 열거가 필요하다 |
| 앱 | 권한 단계의 `left` 플래그(언마운트 뒤 폴링 버림)는 컴포넌트 시험이 없다(순수 함수 `recordThenAdvance`는 시험함). 수동 확인 「권한」의 「겹침」이 본다 | UI 컴포넌트 시험을 들일 때 |
| config·runtime·앱 | `logging.content_debug_until`을 못 읽으면 같은 뜻의 경고가 화면에 두 줄 나온다(config 검증 경고와 runtime `parse_until`의 경고를 `reload.rs` `apply_outcome`이 둘 다 싣는다) | 앱 경고 표시를 고칠 때. `apply_outcome`에서 검증 진단에 그 키 경고가 있으면 runtime 쪽을 싣지 않는다 |
| config | 설정 DB 경로의 합친 사전(`settings/fill.rs`, `drop_unusable_rules`)은 시험이 없다. `print_result`·`compare --json`의 표준 오류 경고 줄도 시험이 없다(문구는 eval 시험이 본다) | config 사전 경로를 고칠 때 |
| eval | Silero 내용 해시의 구분력이 `starts_with("sha256:")` 단언 하나에 걸려 있다(`file_fingerprint`에도 ctime이 들어가 내용만 바꾼 단언은 통과한다). exFAT·네트워크 드라이브처럼 ctime을 따로 두지 않는 파일 시스템은 `model_path` 키에 Windows와 같은 구멍이 생길 수 있다 | eval 캐시 키를 다시 볼 때. evaluation.md 「키가 보지 않는 것」에 한 줄 더할지 |
| engine | 다른 STT 모델을 쓰는 두 프로필의 처리가 겹치면 조각마다 모델을 통째로 다시 올린다(#36, 준비 운전 없이 그 전사의 STT 시간 제한 안에서). 다시 올리기에 실패하면 엔진은 모델 없음이 되고 다음 요청이 다시 올린다 | 두 모델을 번갈아 쓰는 프로필이 생길 때 |
| engine | 앞 발화의 늦은 `engine.cancel()`이 그 사이 시작한 다음 발화를 멈출 수 있다(원래 있던 좁은 경합, 이번에 넓히지 않음) | 취소를 「이 요청표까지」로 겨누는 엔진 변경을 할 때 |
| core | `crates/core/src/session.rs`의 `cancel`·`finish_at`이 async 안에서 `AudioSource::stop`을 바로 부른다. providers.md는 「async 작업 안에서는 `spawn_blocking`」이라 한다. 오류 없이 콜백만 멈추는 경우 tokio 워커가 최대 2초 막힌다 | core 세션을 다시 손볼 때 |
| core | 트레이스의 `Transcript.vocabulary`는 평문 `Vec<String>`에 `derive(Debug)`다. 지금 `{:?}`로 찍는 곳은 없다 | 트레이스를 로그로 찍는 코드가 생길 때 |
| core | 카나리아 시험 `crates/core/src/trace/tests.rs` `canary_never_reaches_logs_or_debug_output`도 `set_default` 범위 구독자다. 병렬 실행에서 줄이 빠지면 실패하지 않고 약해진다 | core 시험을 다시 손볼 때. 자식 프로세스 꼴(`1538d47`)로 |
| store | 기록 DB `Store::open_read_only`는 아직 쓰기 메서드가 있는 `Store`를 돌려준다(쓰기 메서드가 `&self`라 #29의 방법이 먹지 않는다) | store를 다시 손볼 때 |
| CI | `scripts/check-forbidden-deps.sh`는 판이 여럿인 `windows`에서 `cargo tree -i`가 모호해 경로를 보이지 못한다(실패 판정은 그대로). 기본 기능만 본다 | core에 기능 플래그가 생길 때 |
| engine | 모델을 올릴 때 남기는 info 줄의 문구가 「model takes no vocabulary or context prompt」인데 필드는 `vocabulary=false context_prompt=true`다(Whisper는 문맥 프롬프트를 받는다). 동작은 맞고 문구만 「둘 다 안 받는다」로 읽힌다(`crates/engine/src/stt.rs` D-42 줄) | 다음 엔진 작업 때. 실제로 빼는 필드만 문구에 넣는다 |

## 그대로 열린 것

- **B 63항목**: 조사가 B로 나눈 62행과 결정 3(I L59)이다. 각 행의 「다시 볼 때」 조건이 오면 다시 본다. 이 기록에 다시 옮기지 않는다.
- **W 11항목**: Windows에서만 볼 것이라 D-40(Windows 지원 단계)에서 본다.
- **C 2항목**: F15 L45(키 직전 재확인과 `frontmostApplication` 낡음, 사용자 결정 22), F15 L54(Secure Input 중 누른 채 끄기, 사용자 결정 23)는 다음 수동 확인에서 정한다.

열린 것은 63 + 11 + 2 = 76항목이다. 닫은 55항목과 합쳐 조사의 131이다.

## 사람이 확인할 것

`docs/guides/manual-check.md`에 이번에 더해지거나 바뀐 것이다(`git log 3f13ca1..bc73150 -- docs/guides/manual-check.md`와 이 기록의 커밋).

- 「3. 빌드와 서명」: `pnpm tauri build`를 손으로 부르지 않는다는 단락(#18③, `0a3ad97`).
- 「권한」 끝의 **겹침**: 접근성을 켜고 돌아오자마자 「다음」 두 번으로 4단계에 가도 3단계로 되돌아가지 않는다(#30, `5f5e66c`).
- 「단축키 연습」 끝의 **방식**: 누른 채만 두 번 하면 첫째 과제만 ✓, 탭으로 켜고 끈 뒤에야 둘째 ✓(#38, `5f5e66c`).
- 새 행 「녹음 중 마이크 뽑기」: 뽑은 뒤 2초 멈춤 없이 「정리 중…」, 뽑기 전 말이 입력되고 `input stream lost during recording` 줄과 `audio_error`가 남는다(#40, `61780d4`).
- 새 행 「Secure Input 쥔 앱 바뀜」: 켜진 채 경고 줄의 이름이 새 앱으로 바뀌고 로그에는 pid만(#26, `322c1d9`). 이 기록과 같은 커밋에서 통과 조건에 「경고 줄이 잠깐 사라졌다가 새 이름으로 다시 뜨면 한 번 꺼졌다 켜진 것이다 — 실패로 적지 않고 다시 해 본다」를 더했다(R3).

그 밖에 사람이 볼 것:

- 사용자 결정 22·23(위 「그대로 열린 것」의 C 2행)은 다음 수동 확인에서 정한다.
- #25의 「Carbon 단축키는 자동 반복하지 않는다」는 런타임으로 확인하지 않았다. 「Secure Input 중 누른 채 끄기」 행의 「한 번 더 녹음해 평소처럼」이 덮는다.

## 지침 문제

- **결정 문서 형식에 「대가」 절이 없었다**(W4). D-40·D-41은 「대가」 절을 둔다. 구현 안내 「결정을 바꿀 때」 3번 형식 줄에 「대가(있으면)」를 이 기록과 같은 커밋에서 넣었다.
- **OS 가드 블록 안에서만 바뀌는 변수가 Windows CI에서만 깨졌다**(병합 뒤 push, 실행 40205376792). `apps/cli/src/eval/pipeline.rs` `file_fingerprint`의 `let mut`이 `#[cfg(unix)]` 블록에서만 쓰여 Windows `check only` 잡이 `unused_mut`(`-D warnings`)로 실패했다. 묶음 리뷰와 합친 상태 검증이 모두 macOS에서만 돌아 잡지 못했다. `6ab8804`에서 `#[cfg_attr(not(unix), allow(unused_mut))]`로 고쳐 CI 네 잡이 통과했고, 구현 안내 「구현 중 확인할 것」에 한 줄을 넣었다(`8e18fa2`).
- **로그 줄을 보는 시험의 범위 구독자 함정이 시험 파일 주석에만 있었다**(R2). 그래서 새 시험 4개가 같은 함정을 밟았다. 구현 안내 「구현 중 확인할 것」 표에 R2가 준 문장으로 한 줄을 넣었고, 「「로그에 없어야 한다」만 보는 시험(카나리아)도 같다」를 덧붙였다(F2가 찾은 core 카나리아).
- **CLI 목록에 `models`·`diagnostics`가 빠져 있었다**(W1). workspace.md 「실행 파일」 표의 `talkloft` 행에 w1-report의 문장대로 더했다.
- **브리프가 없는 명령과 틀린 문서 자리를 가리켰다**: W1 브리프의 「이미 있는 `talkloft config schema --out`」은 없었고(새로 `settings schema --output`을 만듦), W4 브리프의 「storage.md 의 백업 규칙 문장」은 distribution.md 「버전과 호환」에 있었다. 브리프를 쓰기 전에 가리키는 명령·절이 지금 있는지 본다.
- 결정 로그 첫 문단의 결정 수, `.ruler/AGENTS.md`·구현 안내 「결정을 바꿀 때」의 다음 ID(D-43…), 구현 안내 머리말의 기준일·결정 수를 이 기록과 같은 커밋에서 맞췄다.
- 공용 지침 사본(`docs/guideline/`, `.ruler/<스택>/`)은 고치지 않았다.

## 덧붙임: 사용자 결정 22 수동 확인 (2026-10-30)

`manual-check.md` 「키 직전 포커스 재확인」 행을 사람이 확인했다. **통과했다.** 사용자 결정 22는 「지금 구현(키를 보내기 직전에 대상 앱을 다시 본다)으로 충분하고 따로 고치지 않는다」로 닫고, 위 「그대로 열린 것」의 C 행 F15 L45도 함께 닫는다. 열린 것은 76에서 75항목이 된다.

- **확인한 경우:** 붙여넣기를 읽지 않는 앱(활성 상태 보기)에 첫 받아쓰기를 넣어 8초 정산 대기를 만들고, 그 대기 안에 둘째 받아쓰기를 마친 뒤 곧바로 다른 앱으로 옮겼다. 세 번 해서 세 번 모두 둘째 붙여넣기가 앞 정산을 기다린 뒤 `[reliable-paste] target changed before the chord; leaving the text` 줄을 남기고 키를 보내지 않았다(`clipboard_only`, `reason=FocusChanged`). 옮겨 간 앱에는 아무것도 입력되지 않았고, 둘째 텍스트는 클립보드에 남았고, 알약에 다른 앱으로 옮겨 갔다는 알림이 보였다.
- **첫 시도는 판정에서 뺐다.** 「Finder 바탕화면」에서 했는데, 이 맥은 Finder 대신 QSpace Pro(`com.jinghaoshe.qspace.pro`)가 바탕화면을 맡아 붙여넣기를 읽었다. 그래서 정산 대기가 거의 생기지 않았고, 결과는 「통과」로 보였지만 잡힌 것은 대기 없는 평소의 키 직전 확인이었다. `manual-check.md` 절차를 이 기록과 같은 커밋에서 「활성 상태 보기」로 바꾸고, 대기 중에 잡혔는지 보는 로그 줄을 통과 조건에 더했다.
- QSpace Pro와 활성 상태 보기가 「메신저」 프로필로 잡힌 것(`profile="messenger"`)은 설계대로다. 앱 매칭이 안 되면 `profiles.yaml`의 `default: messenger`로 간다.

## 덧붙임: 사용자 결정 23 수동 확인 (2026-10-30)

`manual-check.md` 「Secure Input 중 누른 채 끄기」 행을 사람이 확인했다. **통과했다.** 사용자 결정 23은 「대체 등록 남기기 방식이 그 순서에서도 듣는다 — 따로 고치지 않는다」로 닫고, 위 「그대로 열린 것」의 C 행 F15 L54도 함께 닫는다. 열린 것은 75에서 74항목이 된다.

- **확인한 경우:** 녹음 단축키를 `ctrl+option+space`(`push_to_talk`)로 바꾸고, 터미널의 「보안 키보드 입력」을 켜 3초 뒤 대체 등록이 켜진 것(`SecureInput fallback active`)을 본 다음 녹음을 시작했다. 키를 누른 채 보안 입력을 끄고(`SecureInput DISABLED`) 몇 초 뒤 키를 떼자 녹음이 끝나고 터미널에 입력됐다(`inserted`). 이어 같은 단축키로 한 번 더 받아써 평소처럼 입력됐다. 「뗌을 handy-keys 이벤트 탭이 Carbon보다 먼저 막는다」는 실패 꼴은 나오지 않았다.
- **곁에서 본 것:** 보안 입력을 켜기 전에 시작한 녹음 도중에 보안 입력이 켜졌다 꺼진 경우도 한 번 있었다. 이때도 키를 떼자 녹음이 끝났다(대상 앱이 바뀌어 `clipboard_only`).
- `manual-check.md` 행에 터미널 메뉴의 자리와, 비밀번호 칸으로 보안 입력을 켜고 끄는 다른 방법을 이 기록과 같은 커밋에서 더했다.

## 덧붙임: 사용자 결정 26 수동 확인 (2026-10-30)

`manual-check.md` 「녹음 알약 (캐럿 위치)」 행의 앱별 확인을 사람이 했다. 사용자 결정 26은 **(a) 대응하지 않고 대체 위치만 쓴다**로 닫는다. 선택지 (c) `AXManualAccessibility`는 대상 앱의 상태를 바꾸므로 쓰지 않고, (b) Windows UIA `TextPattern`은 D-40에 따라 Windows 단계에서 본다.

- **본 것:** TextEdit은 커서 아래에 떴다. Chrome(웹 페이지 입력 칸), Claude 데스크톱(메시지 칸), Orca는 화면 아래 가운데(대체 위치)에 떴다. VS Code는 확인하지 않았다. 알약 위치는 로그에 남지 않으므로(floating-ui.md 「위치」) 사람이 눈으로 본 것이 근거다.
- floating-ui.md 「위치」의 녹음 알약 항목에 앱별 한계와 「대상 앱의 접근성 상태를 바꾸지 않는다」를 이 기록과 같은 커밋에서 더했다. 이것으로 B 행 F15 L37(floating-ui.md 앱별 한계 문장, 「수동 확인 결과가 나온 뒤」)도 닫는다. 열린 것은 74에서 73항목(B 62, W 11)이 된다.
- 사용자 결정 표(2026-10-16 기록)의 「기다림」 4건(18·22·23·26)이 모두 닫혔다. 18은 D-38, 22·23·26은 이 기록의 덧붙임 절들이 닫았다.

## 덧붙임: 녹음 없이 한 정리 (2026-10-31)

사용자가 평가 세트를 녹음하는 동안 「확인 없이 병렬로 처리 가능한 항목」을 네 묶음으로 나눠 처리했다(사용자 2026-10-31 「확인 없이 병렬로 처리 가능한 항목들 진행해줘」). 묶음마다 구현 워커와 독립 리뷰어가 따로 실증했고, 네 묶음을 합친 `main`을 따로 검사했다.

### 위 「이번에 새로 남긴 이월」 표에서 닫은 것

- platform · Secure Input이 켜진 동안 1초마다 `ioreg`·`ps`를 띄운다 → IOKit(`IOConsoleUsers`)·`proc_pidpath` 직접 읽기. 리뷰어가 프로세스 띄우기를 가로채 세어 조회당 2개 → 0개를 확인했다.
- 문서 · text-insertion.md 「붙여넣기」의 Enter 뒤 재확인 근거 문장(R3 문장으로, `crates/platform/UPSTREAM.md`·`paste/macos.rs` 주석도 맞춤).
- 앱 · 단축키 연습 과제가 hybrid 전용 → 녹음 방식마다 끝낼 수 있는 과제(onboarding.md 「단축키 연습」).
- 앱 · 화면에 Rust 「~다」체 문장이 붙는 경로(#37 남은 것) → 준비 상태 할 일, 모델 받기·모델 파일 오류, 설정 창의 모든 명령 오류를 종류 코드로 넘기고 화면이 문구를 고른다. 남은 넷은 아래 새 이월.
- config·runtime·앱 · `content_debug_until` 경고 두 줄 → 한 줄(`apps/desktop/src-tauri/src/reload.rs` `apply_outcome`).
- core · `session.rs`의 `cancel`·`finish_at`이 async 안에서 `AudioSource::stop`을 바로 부른다 → `spawn_blocking`.
- core · 트레이스 `Transcript.vocabulary`의 `derive(Debug)` → 손으로 쓴 `Debug`가 용어 개수만 보인다(타입은 아래 새 이월).
- core · 카나리아 시험의 범위 구독자 → 자식 프로세스 꼴.
- store · 기록 DB `Store::open_read_only` → 쓰기 메서드가 없는 `ReadOnlyStore`.
- engine · 모델을 올릴 때의 info 줄 문구 → 필드 값에 맞는 문구. 확정된 [D-42](../../adr/d-42-stt-dropped-field-log-level.md) 본문은 옛 문구를 인용한 채 둔다(결정 문서는 고쳐 쓰지 않는다).

평가 준비로 `talkloft eval`에 출력 검사 기준값 인자(`--guard-*`, 구현 안내 「평가 결정 순서」 4번이 「이 평가 전에 인자를 더한다」로 미뤄 둔 것), 녹음 파일 길이를 매니페스트에 채우는 `talkloft eval durations`를 더했고, 저장소 매니페스트 시험이 정답을 채워도 깨지지 않게 바꿨다(code-001 `usb` 줄을 지움). Qwen3-ASR-1.7B 모델을 받아 검증했다(D-05 비교용).

### 리뷰에서 고친 것

- ui · 「기본값으로 초기화」 실패 문장(데이터 폴더 경로가 들 수 있다)을 이번 코드화가 로그로 옮겼다 → 원문은 화면 `detail`로만, 로그는 고정 문구. `.logged(e)` 25곳 중 같은 꼴은 이것뿐이었다.
- eval · 매니페스트 시험의 `read_cards`가 빈 칸을 버려 칸이 밀렸다(카드에 빈 칸이 생기면 거짓 패닉).
- platform · `UPSTREAM.md` 두 행(옛 넓은 근거, 이름이 `ps`와 다른 경우).

### 이번에 새로 남긴 이월

| 영역 | 무엇 | 다시 볼 때 |
| --- | --- | --- |
| 앱 | 아직 Rust 「~다」 문장이 화면에 붙는 넷: 시작 실패 사유(`startup_error`), 설정 DB를 읽지 못한 화면의 가져오기 실패 한 줄과 초기화 실패 까닭(`ImportFailed::one`·`CommandError::SettingsReset`의 `detail`), 설정 반영의 구성 오류 줄(`AssemblyError`), API 키 「읽지 못함」의 이유(`KeyState::Unreadable`의 `reason`). 목록은 workspace.md 「데스크톱 UI」 | 화면 문구를 다시 볼 때 |
| 앱 | `shell/ports.rs`의 `stt not loaded` 경고가 `SttError::MissingModelFile`의 `Display`를 남겨 `model_path`가 로그에 든다(logging.md 파일 경로 줄 위반, 이번 변경 전부터) | 로그 가림을 다시 볼 때. `ModelProblem`의 종류만 남기면 된다 |
| 앱 | 단축키 연습의 `practice_info`를 읽지 못하면 과제 목록이 통째로 안 보이고 안내도 없다(진행은 막히지 않는다) | 안내 화면을 다시 손볼 때 |
| 앱 | `Shell::services()`의 `Starting`/`StartFailed` 나눔과 음량 확인의 마이크 오류는 시험이 없다 | UI·명령 시험 틀을 들일 때 |
| core | `RecordingSession::cancel`은 tokio 런타임 맥락이면(블로킹 풀 스레드 포함) 정지를 기다리지 않고 넘긴다. 「취소가 돌아오면 마이크가 멈춰 있다」가 「멈추는 중일 수 있다」로 약해졌다(`AlreadyRecording`은 아주 좁은 틈에서만). 넘긴 정지의 패닉은 로그 없이 삼켜진다 | 앱 종료·연속 녹음 경로를 볼 때, 또는 취소 직후 `AlreadyRecording`이 보고될 때 |
| core | 런타임이 내려가는 중의 `cancel`은 정지 작업이 돌지 않을 수 있다(소스를 버리는 것으로 취소된다) | 앱 종료 경로를 볼 때 |
| eval | `Transcript.vocabulary`는 여전히 평문 `Vec<String>`이다(`Debug`만 가렸다). `Sensitive`로 바꾸려면 `crates/eval/src/cache.rs`를 함께 고친다 | eval 캐시를 다시 손볼 때 |
| eval | `talkloft eval compare`는 두 실행의 출력 검사 기준이 다른지 알리지 않는다(기준은 `summary.md` 머리에만 있다) | D-12 기준값 평가를 시작할 때 |
| platform | `the_lookup_agrees_with_ioreg_and_ps`는 `#[ignore]`라 CI에서 돌지 않는다. IOKit 조회가 실제와 맞는지는 손으로 돌릴 때만 확인된다(`cargo test -p talkloft-platform --lib secure_input -- --include-ignored`) | Secure Input 조회를 다시 고칠 때 |
| CLI | `talkloft models download`는 모델 이름의 대소문자를 가린다(카탈로그 `Qwen3-ASR-1.7B`). 앱의 `find_model`은 가리지 않고, 기본 설정 `stt.providers.local-qwen.model`은 `qwen3-asr-1.7b`라 CLI에 그 이름을 그대로 넘기면 「unknown model」이다 | CLI `models`를 다시 손볼 때. 앱과 같게 `eq_ignore_ascii_case` |

### 지침 문제

- **맥에서 교차 대상 clippy가 돌지 않는다**(eval·core 리뷰어). 공통 계약이 「Windows·Linux 대상 clippy」를 요구했지만 C 의존의 빌드 스크립트가 교차 C 툴체인을 찾지 못해 멈춘다. 구현 안내 「구현 중 확인할 것」의 OS 가드 행에 대신 할 일을 이 기록과 같은 커밋에서 넣었다.
- **Rust 모듈 루트 파일이 브리프 범위 글롭에 들지 않는다**(eval 구현자). `apps/cli/src/eval/**`는 `apps/cli/src/eval.rs`를 덮지 않는다. `base` 스택 `09-worker-brief.md` 「병합 전에 `git diff --name-only` 를 브리프의 파일 목록과 대조한다」 절에 「Rust 모듈은 `foo.rs`와 `foo/**`가 한 모듈이다. 범위에 둘 다 적는다」를 더할 만하다(사본이라 `guideline propose` 대상).
- 구현 안내 「평가 결정 순서」 4번과 cleanup-prompt.md 「기준값」 문단을 `--guard-*` 인자 이름으로 고쳤고, manual-check.md 「단축키 연습」에 다른 녹음 방식의 확인을 더했다(이 기록과 같은 커밋).
