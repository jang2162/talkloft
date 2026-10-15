# 구현 1단계 후속 작업 판단 기록

1단계 판단 기록 두 개([구현 1단계 판단 기록](2026-10-14-phase1-implementation.md), [데스크톱 앱 셸과 eval 파이프라인](2026-10-14-phase1-app-and-eval.md)) 뒤에 병합된 후속 작업 여덟 개의 병합 판단, 이월 항목, 사용자 결정, 사람 확인 목록을 모은 시점 기록이다. 앞 두 기록은 고치지 않고, 이 문서의 「앞 기록에서 닫힌 행」으로 가리킨다. 지금 참인 규칙은 설계 문서(`docs/guides/`)가 원본이다.

- 대상: 캐럿 위치와 알약 배치(caret), 조립된 파이프라인 카나리아와 로그 후속(canary-logging), eval 이월 항목(eval-followups), 데스크톱 앱 다지기(app-hardening), 진단 내보내기와 내용 디버그 상태 화면(diagnostics), `retry_last`·`stt.idle_unload_s`(retry-idle), Secure Input 대체 등록(secure-input), 화면 다듬기(ui-polish).
- 설계 문서에 반영한 것은 각 설계 문서의 해당 절에 「지금 참인 규칙」으로 옮겼다. 확정된 결정을 바꾸는 것은 옮기지 않고 아래 「사용자 결정이 필요한 것」에 모았다.
- caret·canary-logging·eval-followups는 설계 문서 문장을 직접 반영해 병합했고 판단 보고서가 남아 있지 않다. 이 세 작업의 남은 것은 아래 항목이 원본이다.

## 작업별 한 일

- **caret**: 캐럿 위치(macOS `AXBoundsForRange`, Windows `GetGUIThreadInfo`)로 알약을 띄운다. 못 읽으면 활성 화면 아래 가운데 대체 위치를 쓴다. 남은 것은 아래 「이월」과 「사용자 결정」 26번이다.
- **canary-logging**: 내용 디버그 끝 시각 다시 읽기(`Logging::apply_config`), 오늘 날짜 로그를 지우지 않는 보존 규칙, 내용 로그를 마지막 쓰기 24시간 뒤 지우는 규칙, `system.txt` 조립(`logging::SystemInfo`)을 runtime 에 넣었다. 조립 파이프라인 카나리아(`crates/runtime/tests/pipeline_canary.rs`)도 들어갔다. 받아쓰기 흐름은 아직 앱에 있어서, 이 시험은 core 의 같은 단계를 같은 순서로 부른다.
- **eval-followups**: 파이프라인 키 조립과 결과·캐시 폴더의 `.gitignore`, 경로 문서가 맞다. 키 칸 시험은 이월이다.
- **app-hardening**: 붙여넣기 거래 직렬화(platform `Paster` 전역 잠금), 녹음 중 설정 다시 읽기 때 단축키 상태 보존, 키 직전 포커스 재확인, 동기 명령의 `async` 전환, `latency_ms` 시작 시점 수정, 입력 직전 취소 확인 세 겹.
- **diagnostics**: 설정 다시 읽기 때 내용 디버그 끝 시각 반영, 트레이 표시(메뉴 항목, 풍선, macOS 글자, 아이콘 빨간 점), 진단 zip 내보내기(같은 이름 파일은 덮어쓰지 않음), 화면 최소판.
- **retry-idle**: `RecordingSource::stop_and_take`와 `ReplaySource`로 녹음 전체를 돌려받아 `retry_last`로 다시 처리한다. 기록은 새 발화 행이다. `stt.idle_unload_s`는 앱의 `IdleRevert` 타이머와 `EngineStt` 임대로 기본 모델을 되돌린다.
- **ui-polish**: 녹음 알약에 조각 텍스트(STT 체인을 감싸 모으고, 텍스트 없는 이벤트 뒤 명령으로 읽는다)·프로필 표시·전용 단축키와 앱 매칭 구분을 넣었다. 녹음 중에 끝난 앞 발화의 `clipboard_only`·`failed` 알림을 맡아 두었다가 그 녹음이 끝나면 차례로 보인다. 설정 창을 한 탐색과 불러오는 중·빈·오류 상태로 정리했고, 첫 실행 안내 1~5·8단계를 설계 흐름대로 다시 만들었다(설정 파일 쓰기는 결정 17 대로 키 안내만). UI 순수 로직 시험은 새 의존 없이 `node --test` 로 돌고 CI UI 잡이 부른다. 경로 상수는 바인딩 한 곳(`events::route::ROUTES`)에서 나온다.
- **secure-input**: Tauri global-shortcut(macOS 대상 의존성)으로 Secure Input 동안 일반 조합 단축키를 대체 등록한다. 눌림·뗌은 같은 단축키 상태 기계로 들어간다. 트레이에 한 줄 경고를 보인다. 키 직전 재확인은 대상 pid만 읽는다.

## 병합 때 고친 것

| 작업 | 고친 것 |
| --- | --- |
| app-hardening | 등록이 거절된 단축키를 같은 목록으로 다시 시도하지 않던 퇴행을 고쳤다(라우터는 거절이 있으면 같은 목록도 처리하고, 앱은 그때 넘긴다). 「앱 다시 시작」이 `RunEvent::Exit`를 건너뛰던 것을 `request_restart`로 고쳤다. `Services::reload` 전체를 잠가 후처리 경합을 막았다. 잠금 대기 중 취소를 0.05초마다 본다 |
| diagnostics | `Cargo.lock` 이 범위 밖 기존 패키지 16개를 낮은 판으로 다시 해석한 것을 main 기준 최소 해석으로 되돌렸다. `system.txt` 줄 조립을 runtime 경로 누출 시험 대상으로 바꿨다. 트레이 아이콘에 빨간 점을 그려 Windows 에서도 켜진 것이 보이게 했다. 트레이 한 단계가 실패하면 1초 뒤 다시 시도한다 |
| retry-idle | 처리 중 취소한 발화의 오디오가 남는다는 시험을 더했다(리뷰 변이로 실패를 확인). 주석에서 「녹음 중이거나」를 뺐다 |
| secure-input | 리베이스 뒤 트레이의 내용 디버그 줄과 경고 줄 순서가 어긋나던 버그를 고쳤다(`warning_index`, 두 줄이 같은 잠금에서 움직인다). `Cargo.lock` 을 main 기준 최소 해석으로 다시 만들었다(새 패키지 4개, 기존 패키지 판 변화 0) |
| ui-polish | 「문제 해결」을 따로 떼면서 트레이 「내용 디버그 모드 켜짐」이 일반 화면으로 가던 회귀를 고쳤다(경로 상수를 바인딩으로 내보내 UI 라우터와 같은 원천을 쓴다). 무음·전사 실패 알림이 맡아 둔 클립보드 알림을 버리던 것을 차례로 보이게 고쳤다(뒤 발화가 클립보드에 남을 때만 앞 클립보드 알림을 버린다). 알림 닫기 타이머가 새 녹음 알약을 숨길 수 있던 경합도 함께 닫혔다 |

## 이월한 리뷰 항목

| 작업 | 무엇 | 왜 이월 | 언제 다룰지 |
| --- | --- | --- | --- |
| caret | macOS 대체 위치를 대상 모니터 배율로 만든 물리 좌표로 주는데 창 라이브러리가 창이 있는 모니터 배율로 바꿔, 배율이 다른 모니터 사이에서 엉뚱한 자리에 갈 수 있다. 이 작업 전부터 있던 문제다 | 다중 배율 환경이 없어 확인하지 못했다 | 배율이 다른 모니터 두 대에서 `manual-check` 「녹음 알약 (캐럿 위치)」을 돌릴 때. 좌표 변환을 앱이나 platform 에서 직접 맡는다 |
| caret | 선택 길이 0 일 때 `AXBoundsForRange` 가 높이 0 이나 원점을 돌려주는 앱(WebKit·Chromium 계열로 알려짐)에서 대체 위치가 된다 | 미검증 | 「녹음 알약 (캐럿 위치)」 수동 확인 때 |
| caret | `caret/macos.rs` 와 `focus/macos.rs` 의 접근성 FFI 선언이 겹친다 | 동작 문제가 없다 | 다음 platform 작업 때 한 모듈로 모은다 |
| caret | floating-ui.md 「위치」에 앱별 한계 문장(Chromium·Electron 은 캐럿을 못 읽어 대체 위치가 많을 수 있다)을 넣는 일 | 수동 확인 뒤에 넣기로 했다 | 「녹음 알약 (캐럿 위치)」 확인 결과가 나온 뒤. 대응 방법은 사용자 결정 26번 |
| canary-logging | 받아쓰기 흐름이 앱 `Dictation::process` 에 있어, 카나리아가 core 의 같은 단계를 같은 순서로 흉내 낸다 | 흐름을 runtime·core 로 내리는 작업이 아직 없다 | 흐름이 내려오면 카나리아가 그 함수를 직접 부르게 바꾼다 |
| canary-logging | 앱 받아쓰기 흐름에 LLM 호출이 들어가면 카나리아가 그 경로를 지나지 않는다(지금 카나리아의 LLM 은 조립과 요청 로그까지만 지난다) | 앱은 아직 받아쓰기에서 LLM 을 부르지 않는다(3단계) | 3단계에서 앱 흐름이 LLM 을 부를 때 카나리아 발화를 그 경로로 돌린다 |
| eval-followups | `CliEnv::stt_model_key`(양자화·엔진·`model_path` 지문)의 칸을 바꿔 STT 가 다시 도는지는 시험이 없다. CLI 키가 캐시를 맞히는 것은 기본 설정 하나로 시험된다(`apps/cli/tests/eval_pipeline.rs` 의 `fast_run_scores_llm_stage_from_cached_stt`) | 칸마다 CLI 시험을 늘리면 시험이 느려진다 | eval 을 다시 손볼 때. 키 칸을 하나씩 바꿔 STT 가 다시 도는지 보는 표 시험 |
| eval-followups | 크기·수정 시각이 같은 채 내용만 바뀐 모델·Silero 파일은 캐시 키가 모른다 | evaluation.md 「채점 도구」에 적혀 있다 | 위와 같이. 넣으면 그 문서의 「키가 보지 않는 것」 줄을 지운다 |
| eval-followups | `compare` 는 작업 폴더의 `eval/results` 를 찾고 `run` 은 매니페스트 옆에 쓴다 | 의도한 동작이고 문서에 적혀 있다 | 재검토 없음 |
| app-hardening | 앞 붙여넣기 정산이 Windows 에서 두 번 돌 수 있어 복원이 새 게시를 덮을 수 있다 | 범위 밖. 직렬화 뒤 `flush_pending` 은 10초 초과 때만 돌아 드물다 | Windows 실기 확인 때 |
| app-hardening | `Paster` 허가가 macOS·Windows 정산 경로와 함께 놓이는지 보는 시험이 없다 | 실제 OS 가 필요하다 | `manual-check` 「연달아 붙여넣기」가 덮는다 |
| app-hardening | 키 직전 재확인이 macOS 메인 스레드 클로저 안에서 돌아, 같은 클로저 안의 앱 전환은 `frontmostApplication` 에 아직 안 보일 수 있다(미검증) | 실제 GUI 전환이 필요하다 | 사용자 결정 22번 |
| app-hardening | 편집 창이 `save_correction` 의 `null`(바뀐 것 없음)을 구분하지 않고 「저장했어요.」를 보인다 | UI 파일은 이 작업 범위 밖이다 | 닫힘(ui-polish) |
| app-hardening | `latency_ms` 가 앞 붙여넣기를 기다린 시간(최대 10초)을 포함한다. 이 작업 전 기록의 값은 키를 뗀 시각이 아니라 입력 함수 진입부터 잰 값이다 | 설계 문서에 반영했고 기록 수치 비교만 주의하면 된다 | 통계 화면의 p90 을 읽을 때 |
| diagnostics | 트레이 항목 넣고 빼기, 풍선 도움말, 저장 대화 상자, 파일 관리자에서 보이기, `Services::reload` 가 `Shell::logging` 으로 `apply_config` 를 넘기는 연결은 결정적 시험이 없다 | Tauri 런타임이 필요하다 | `manual-check` 「내용 디버그 모드」·「진단 정보 내보내기」 |
| diagnostics | Windows `explorer /select` 에 공백이 든 경로를 넘기는 문제(2회차에서 따옴표로 감쌌다) | Windows 대상 컴파일을 하지 못했다 | Windows 실기 확인. `manual-check` 「진단 정보 내보내기」 공백 폴더 문장 |
| retry-idle | 다시 처리 중 `retry_last` 를 연달아 누르면 누를 때마다 같은 오디오를 다시 처리해 같은 텍스트가 여러 번 붙는다 | 설계가 정하지 않은 동작이다 | 사용자 결정 25번 |
| retry-idle | `retry_last` 의 VAD 다시 자르기가 단축키 명령 스레드에서 돈다. 긴 녹음이면 뒤 단축키 명령이 줄을 선다 | 녹음 시작도 같은 계약을 따른다. 길이별 시간을 재지 않았다 | 긴 녹음으로 측정한 뒤 |
| retry-idle | `EngineStt` 의 임대 연결과 `revert_to_default` 에 자동 시험이 없다 | 실 `Runtime`·엔진이 필요하다 | `manual-check` 「STT 모델 되돌리기」 |
| retry-idle | engine: STT 모델 핸들(`TranscribeCppStt`)이 엔진에 지금 올라간 모델을 확인하지 않고 전사한다. 다른 모델을 올리는 동안(프로필 전환, 되돌리기) 시작했거나 꼬리 전사 중인 발화가 다른 모델로 전사되고, 트레이스에는 원래 모델로 남는다. 되돌리기 창: 타이머가 `revert` 를 부른 뒤 기본 모델을 올리는 몇 초 사이에 X 프로필 녹음이 시작되면 기본 모델로 전사된다 | 같은 근본 원인이 프로필 전환(`LazyStt`)에 이미 있다. 완전한 해결은 엔진 쪽 변경이다. 창이 좁고 실 모델이 있어야 재현된다 | 엔진을 다시 손볼 때. 전사 요청이 모델을 지정·확인하거나 `EngineStt` 가 모델을 바꿀 때 기존 핸들을 무효로 한다. 앱만으로 줄이려면 `chain` 에서 임대를 먼저 잡고 `loaded` 를 읽고, 타이머는 잠금을 쥔 채 `loaded` 를 비운 뒤 올린다 |
| secure-input | 「Secure Input 중 누른 채 끄기」: handy-keys 이벤트 탭이 Carbon 보다 먼저 뗌을 막으면 대체 등록을 남기는 방식은 듣지 않는다(lingering 전제가 미검증) | 실제 키 입력 순서는 사람이 봐야 한다 | 사용자 결정 23번. 사람 확인 목록 참고 |
| secure-input | 누름 뒤 뗌 기록을 메인 스레드로 미루는 수 ms 사이에 같은 키를 다시 누르면 등록이 내려갈 수 있다 | 경합 창이 ms 단위다 | 다음 단축키 작업 때. 누름 횟수로 세거나 뗌 기록 때 새 누름이 있었는지 본다 |
| secure-input | 쥔 프로세스 이름을 못 찾으면 영어 `(process no longer running)`이 트레이에 보인다. 쥔 앱이 바뀌면 옛 이름이 남는다 | 화면 문구 범위다 | 화면 다듬기 때 한국어 문구로 |
| secure-input | 탭 경로로 누른 채 Secure Input 이 3초 넘게 이어지면 수정 키 없는 키(`escape` 단독 등)의 뗌은 어디에도 오지 않는다 | 알려진 한계다. 기본 녹음 키(수정 키 단독)는 영향이 없다 | 사람 확인에서 같은 증상이 보이면 다시 연다 |
| secure-input | Secure Input 대체 등록 앱 접착 코드(누름 즉시·뗌 콜백 뒤, 메인 스레드 갱신)에 시험이 없다 | Tauri·Carbon 이 필요하다. 교착 회피는 소스로 확인했다 | 앱 접착 코드를 다시 손볼 때 |
| ui-polish | 시험 파일(`*.test.ts`)이 tsc 대상 밖이라 픽스처가 바인딩 타입과 어긋나도 잡히지 않는다. 리뷰어가 시험 파일까지 넣어 검사하니 31건이 나왔고 전부 리터럴 넓히기였다(지금 실제로 어긋난 모양은 없다) | `@types/node` 를 들이지 않기로 했다 | UI 시험을 늘릴 때. 시험용 tsconfig(선언만 둔)로 CI 에서 시험 파일도 검사하고 픽스처에 `as const`·`satisfies` 를 쓴다 |
| ui-polish | Rust 쪽 오류 문구가 「~다」체로 화면에 그대로 나와 「~어요」체 문구와 한 문장 안에서 섞인다(예: 「녹음할 수 없어요: 모델 … 을 아직 받지 않았다」, 「기록 DB 를 열지 못했다: …」) | 문자열 원천이 이 작업 전부터 있던 src-tauri 오류 메시지다 | 화면 문구를 다시 볼 때. 화면에 보이는 오류는 코드로 받아 UI 가 문구를 고른다 |
| ui-polish | 권한 단계의 1초 폴링 결과가 단계를 떠난 뒤 도착하면 마이크 단계로 끌려 돌아올 수 있다(재현 못 함) | 권한을 켠 순간과 「다음」을 누른 순간이 한 폴링 안에 겹쳐야 한다 | 안내 화면을 다시 손볼 때. 언마운트 때 늦은 결과를 버린다 |
| ui-polish | 단축키 연습의 두 과제(누른 채·탭 두 번)를 성공한 입력 순서로만 센다. 실제로 어느 방식으로 눌렀는지 보지 않는다 | 가리려면 `dictation-finished` 에 녹음 방식을 더해야 하고 단축키 셸을 건드린다 | 안내 화면을 다시 손볼 때 |
| ui-polish | 받아쓰기 흐름의 `settle`·`start` 가 받아쓰기 잠금 밖에서 알약을 불러, 알림 줄이 녹음 알약을 덮는 좁은 창이 있다(이 작업 전에도 있던 것, 재현 못 함) | 결정적 시험이 없다 | 받아쓰기 흐름을 runtime·core 로 내릴 때 |
| 앞 기록 이월 | 편집·수정 기록, 캐럿, 알약 전체 화면, 개발 빌드 식별자 등은 앞 두 기록의 이월 표와 사용자 결정 표가 원본이다 | 이 작업 범위 밖 | 각 표의 「언제」 |

## 앞 기록에서 이번에 닫힌 행

닫힌 것은 앞 기록을 고치지 않고 여기에 적는다.

- 구현 1단계 판단 기록, 이월 표 **core** 행(`RecordingSession` 의 `Drop`, `Trace::outcome` 의 늦은 취소, `finish_at`): 닫힘. 앱이 `finish_at` 으로 키 뗀 시각을 넘기고, 세션 취소를 트레이스까지 전달한다.
- 구현 1단계 판단 기록, 이월 표 **platform 「포커스 확인과 붙여넣기 키 사이」** 행: 닫힘(키 직전 재확인).
- 구현 1단계 판단 기록, 이월 표 **platform 「단축키 시각·inject·set_bindings·감시 스레드」** 행: 닫힘. 채널 전달, 받은 순간 시각, `inject`, 같은 목록 지름길과 녹음 중 상태 보존, 감시 시작 실패를 `io::Result` 로 돌려준다.
- 구현 1단계 판단 기록, 이월 표 **로그 「Tauri 종료 경로에서 로그 가드」** 행: 닫힘(`RunEvent::Exit`, 다시 시작 포함).
- 구현 1단계 판단 기록, 이월 표 **runtime 「reload 동시 호출·HOME 문구·vad.backend」** 행: 닫힘(`reload_lock`, `PathsError`, 시험에 `vad.backend: silero` 명시).
- 앱·eval 판단 기록, 이월 표 **붙여넣기 거래 겹침** 행: 닫힘(platform `Paster` 전역 잠금, 10초 안전판).
- 앱·eval 판단 기록, 이월 표 **녹음 중 설정 다시 읽기** 행: 닫힘.
- 앱·eval 판단 기록, 이월 표 **편집 창 같은 텍스트 저장** 행: 닫힘(`save_correction` 이 `null` 을 돌려준다). 화면 문구 행은 아래 「이월」에 남았다.
- 앱·eval 판단 기록, 이월 표 **동기 Tauri 명령** 행: 닫힘(`async` + `spawn_blocking`).
- 앱·eval 판단 기록, 이월 표 **입력 직전 취소 확인 변이** 행: 닫힘(세 겹, 결정적 시험 각 겹).
- 앱·eval 판단 기록, 이월 표 **「앱(첫 기록에서)」 묶음** 행: 닫힘(core `Drop`, runtime 잠금, `RunEvent::Exit`, 키 직전 재확인, 단축키 `inject`).
- 앱·eval 판단 기록, 「결정 없이 할 수 있는 후속 작업」 **첫째 행**(`retry_last`, 오디오 전체 PCM): 닫힘.
- 앱·eval 판단 기록, 「결정 없이 할 수 있는 후속 작업」 **넷째 행**(`stt.idle_unload_s`): 닫힘. 위치는 데스크톱 앱이다.
- 앱·eval 판단 기록, 「결정 없이 할 수 있는 후속 작업」 **둘째 행**(캐럿): 구현은 대체 위치뿐이던 상태에서 캐럿 위치를 읽는 코드가 들어갔다. 앱별 한계와 Chromium·Electron 대응은 열려 있다(이월 표 caret 행).
- 앱·eval 판단 기록, 「결정 없이 할 수 있는 후속 작업」 **셋째 행**(Secure Input 대체 등록): 닫힘. 남은 것은 사람 확인 두 줄이다.
- 앱·eval 판단 기록, 「결정 없이 할 수 있는 후속 작업」 **다섯째 행**(내용 디버그 모드): 부분 닫힘. 트레이 표시, 다시 읽기 때 끝 시각 반영, 상태 화면은 닫혔다. 켜기·끄기 버튼은 사용자 결정 20번이다.
- 앱·eval 판단 기록, 「결정 없이 할 수 있는 후속 작업」 **조립 파이프라인 카나리아** 행: 닫힘. `crates/runtime/tests/pipeline_canary.rs` 가 실제 runtime 조립에 가짜 STT·LLM 을 넣어 `logs/` 전체(충돌 기록 포함)에 카나리아가 없는지 본다. 남은 것은 이월 표 canary-logging 두 행이다.
- 앱·eval 판단 기록, 8행 「하지 않은 것」 칸의 `retry_last`·`stt.idle_unload_s`: 닫힘.

## 사용자 결정이 필요한 것

번호는 앞 기록 표에 이어진다. 고르면 새 결정 문서(D-27…)를 쓰고, 결정 로그 표와 아래 자리를 함께 고친다.

| # | 무엇 | 왜 | 대안 | 추천 | 고르면 바뀔 문서 자리 |
| --- | --- | --- | --- | --- | --- |
| 20 | 내용 디버그 켜기·끄기 버튼(앱이 `logging.content_debug_until` 을 쓰는 것) | 규칙 6 은 앱이 설정 파일을 고쳐 쓰지 않는다고 하고, 키 하나만 쓰는 API 가 config 에 없다. 17번과 같은 문제다 | (a) 규칙 6 에 「사용자가 설정 창에서 고른 값을 그 키 하나만 고쳐 쓴다(주석·순서 보존)」 예외를 더하고 config 에 한 키 쓰기 API 를 만든다 (b) 데이터 폴더의 상태 파일(예: `state/content-debug.json`)에 끝 시각을 쓰고, 실제 끝 시각은 설정 값과 상태 파일 값 중 늦은 것으로 한다. 끄기는 상태 파일만 지운다 | 17번과 같은 자리: (a). 17번을 고르면 같이 간다 | 17번과 같은 자리(logging.md 「내용 디버그 모드」 설정 줄, config.md 「불러오기, 검증, 변경 반영」) |
| 21 | 진단 zip 같은 이름 파일 덮어쓰기(D-27 후보) | OS 저장 대화 상자가 이미 덮어쓰기를 확인받았는데 앱이 다시 거부하면 사용자가 같은 일을 두 번 한다 | (a) 지금처럼 거부한다 (b) 앱 대화 상자에서 승인한 경우에만 같은 폴더의 임시 파일에 다 쓴 뒤 바꿔치기로 덮어쓴다. 실패하면 원래 파일이 남는다. CLI `--output` 은 그대로 거부 | 사용자 판단. 지금은 설계대로 (a) | logging.md 「충돌 기록과 진단 정보 내보내기」 같은 이름 줄 |
| 22 | macOS 키 직전 재확인이 `frontmostApplication` 을 읽는다. 메인 스레드 클로저 안의 앱 전환을 못 볼 수 있다(미검증) | 규칙 7(시작한 앱이 아직 앞일 때만 붙여넣기)이 그 사이 전환을 놓칠 수 있다 | (a) 그대로 두고 위험을 받아들인다(클로저는 수십~수백 ms) (b) 창 서버의 맨 앞 창 주인 pid(`CGWindowListCopyWindowInfo`)로 읽는다. 둘 중 하나라도 시작 앱이 아니면 클립보드만 (c) 시스템 전체 AX `AXFocusedApplication`(늘 최신이지만 AX 시한이 메인 스레드에 걸린다) | 먼저 사람 확인 절차로 추론이 맞는지 본다. 맞으면 (b)를 안전 쪽으로 쓴다 | text-insertion.md 「포커스 앱 감지」 「붙여넣기」 3번 |
| 23 | 「Secure Input 중 누른 채 끄기」가 실패하면(handy-keys 이벤트 탭이 Carbon 보다 먼저 뗌을 막음) 해결 방식 | 대체 등록을 남기는 방식은 그 순서에서 듣지 않는다 | 「Secure Input 이 끝날 때 대체 경로로 눌린 녹음 단축키가 있으면 handy-keys 쪽 그 단축키 뗌을 받아들이게(주입)」 같은 다른 방식 | 사람 확인이 먼저다. 실패가 확인되면 주입 방식 | text-insertion.md 「권한과 Secure Input」 대체 등록 줄 |
| 24 | 다시 처리한 발화와 원래 발화를 잇는 열(`utterance.retry_of`, D-27 후보) | 지금은 다시 처리한 결과가 독립 발화라 기록·평가에서 「같은 녹음을 두 번 처리했다」를 알 수 없고, 같은 오디오가 두 번 통계에 든다 | (a) 지금처럼 연결 없음 (b) `retry_of` 열 추가(store 마이그레이션) (c) 기존 `chunks_json` 등에 표시 | (a). 기록 화면이나 통계가 이 구분을 필요로 할 때 (b) | storage.md 「`utterance`」 (`retry_last` 문단) |
| 25 | `retry_last` 처리 중 연달아 누르면 같은 오디오를 여러 번 처리해 같은 텍스트가 여러 번 붙는다 | 설계가 연타를 정하지 않았다. 복사본이 누른 횟수만큼 메모리에 쌓인다 | (a) 처리 중에 누르면 무시한다 (b) 처리 뒤에 줄을 세운다 (c) 지금 그대로 | (a). 한 줄을 hotkeys-profiles.md 에 더한다 | hotkeys-profiles.md 「전역 단축키 목록」 `retry_last` 문단 |
| 26 | 캐럿 위치를 못 읽는 앱(Chromium·Electron)의 대응 | 대응은 대상 앱 상태를 바꾼다(Windows UIA `TextPattern`, macOS `AXManualAccessibility`). 사용자 화면의 앱 동작이 달라진다 | (a) 대응하지 않고 대체 위치만 쓴다 (b) UIA `TextPattern` 을 켠다(Windows) (c) `AXManualAccessibility` 를 켠다(macOS) | 수동 확인 결과를 본 뒤 정한다. 그때까지 (a) | floating-ui.md 「위치」(앱별 한계 문장) |
| 27 | 앞 붙여넣기 대기 상한 10초 뒤 「기다리지 않고 들어감」(D-27 후보) | 정산이 사라지면 받아쓰기가 영영 멈추는 것을 막기 위해서다 | (a) 무한히 기다린다 (b) 클립보드에만 남긴다 | (a) 지금대로 | text-insertion.md 「붙여넣기」 0번 |
| 28 | 게시 직전 ~ 키 사이(수 ms)에 온 취소는 무시한다(D-27 후보) | 게시 뒤에도 취소를 보고 즉시 복원하려면 Windows 펌프 스레드에 「바로 복원」 경로를 새로 내야 한다 | (a) 지금대로 무시 (b) 게시 뒤에도 취소를 보고 즉시 복원 | (a) 지금대로 | providers.md 「동시성과 취소」 |

## 결정 없이 할 수 있는 후속 작업

설계가 정했고 구현만 남은 것이다. 위 결정과 이월 표에 있는 것은 뺐다.

| 작업 | 크레이트 | 설계 문서 |
| --- | --- | --- |
| caret 의 FFI 선언 한 모듈로 모으기(`caret/macos.rs`·`focus/macos.rs`) | `talkloft-platform` | floating-ui.md 「위치」 |
| 받아쓰기 흐름을 runtime·core 로 내리기(흐름을 내리는 작업과 함께 카나리아가 앱 대신 그 함수를 부르게 바꾼다) | `talkloft-runtime`, `talkloft-core`, 데스크톱 앱 | logging.md 「구현 규칙」 |
| Secure Input 대체 등록 시험 보강(누른 채 끄기, 누름·뗌 순서 경합) | 데스크톱 앱, `talkloft-platform` | text-insertion.md 「권한과 Secure Input」 |
| Secure Input 트레이 경고의 쥔 앱 이름을 못 찾을 때 문구(지금 `crates/platform/src/secure_input.rs` 의 영어 `(process no longer running)`)를 한국어로, 쥔 앱이 바뀌면 이름 갱신 | 데스크톱 앱, `talkloft-platform` | text-insertion.md 「권한과 Secure Input」 |

## 사람이 확인할 것

`docs/guides/manual-check.md` 「확인 방법」에 새로 들어간 행은 아래와 같다.

- 캐럿 위치 (기존 행. 배율이 다른 모니터 두 대와 선택 길이 0 앱을 더 본다. 통과 기준을 맞춘 뒤 floating-ui.md 「위치」 한계 문장을 넣는다)
- 연달아 붙여넣기 · 키 직전 포커스 재확인 · 녹음 중 설정 다시 읽기 · 종료 때 로그 (app-hardening)
- 내용 디버그 모드 · 진단 정보 내보내기 (diagnostics. 공백 폴더 문장은 Windows 에서 본다)
- retry_last · STT 모델 되돌리기 (retry-idle)
- Secure Input 대체 단축키 · Secure Input 중 누른 채 끄기 (secure-input)
- 녹음 알약 모양(투명하지 않은 창 모서리) · 실제 속도의 조각 텍스트 · 다음 녹음 뒤 앞 받아쓰기 알림 (ui-polish)

manual-check.md 에 없는 확인 두 가지는 아래와 같다.

- **이중 입력**(secure-input): 「보안 키보드 입력」을 끈 직후 1초 안에 `ctrl+alt+v` 를 눌러 두 번 붙는지 본다. 두 번 붙으면 `Behavior::Instant` 에 짧은 중복 무시를 두는 후속 작업을 연다.
- **frontmostApplication 낡음**(secure-input): 사람 확인 절차는 secure-input 보고서 「하지 못한 것」 2번의 스크립트를 쓴다(도는 동안 앞 앱만 바꾼다). 판정은 앱을 바꿔도 `frontmostApplication=` 값이 그대로이고 `windowServer=` 만 바뀌는 것이다. 결과에 따라 사용자 결정 22번.

「Secure Input 중 누른 채 끄기」 통과 기준 끝에 「녹음이 계속되면 handy-keys 이벤트 탭이 Carbon 보다 먼저 뗌을 막은 것이다(대체 등록 남기기 방식이 듣지 않는다).」를 더했다(수정 회차).

## 지침 문제

| 무엇이 틀렸나·비었나 | 어느 문서 어느 절 | 넣을 문장 |
| --- | --- | --- |
| 워커에게 준 워커 브리프의 `orca orchestration ask --question "…"` 에 백틱으로 감싼 낱말을 넣었더니 zsh 가 명령 치환으로 실행해 그 낱말이 질문에서 빠졌다 | `docs/guideline/base/09-worker-brief.md`(지침 사본, `guideline propose` 대상), 또는 orchestration 스킬의 `ask`·`send` 예시 근처 | 「`--question`·`--body` 에 백틱(`` ` ``)이나 `$` 가 든 글을 넘길 때는 큰따옴표가 아니라 작은따옴표로 감싸거나 heredoc 으로 넘긴다. 큰따옴표 안의 백틱은 셸이 명령으로 실행해 그 부분이 조용히 빠진다.」 |
| 구분력 실증을 「실패를 기대하고」 돌릴 때 `cargo test` 가 첫 실패 바이너리에서 멈춘다. `--test a --bin b` 로 함께 돌리면 통합 시험 결과가 안 나온다 | `docs/guideline/base/09-worker-brief.md` 「브리프에는 「됐다/안 됐다」가 아니라 진단을 요구한다」 절의 구분력 문장 뒤(지침 사본, `guideline propose` 대상). 1단계 판단 기록의 같은 문장과 같은 자리 | 「구분력 실증처럼 실패를 기대하고 돌릴 때는 `--no-fail-fast` 를 붙이거나 대상 시험 바이너리를 하나씩 돌린다.」 |
| eval 워커 제안: 값 전체를 다시 대조하는 자리(예: 저장된 캐시 키를 지금 키와 비교)가 있으면 직렬화에서 칸을 빼는 변이는 그 대조에 걸려 퇴행이 되지 않는다 | `docs/guideline/base/09-worker-brief.md` 「브리프에는 「됐다/안 됐다」가 아니라 진단을 요구한다」 절의 구분력 문장 뒤(지침 사본, `guideline propose` 대상) | 「값 전체를 다시 대조하는 자리(예: 저장된 캐시 키를 지금 키와 비교)가 있으면 직렬화에서 칸을 빼는 변이는 그 대조에 걸려 퇴행이 되지 않는다. 변이는 실제 퇴행이 생길 자리(키를 조립하는 코드)에 건다.」 |
| 공통 계약 「검증」: `cargo test` 의 `... ok` 줄 수와 `test result` 합이 다르면 시험 출력이 줄에 섞인 것이다(엔진 `killing_a_hung_worker_returns_promptly` 가 그렇다). 워커마다 같은 차이를 다시 조사했다 | 코디네이터 공통 계약 「검증」(저장소 밖 `.superpowers/handoff/p1-common.md`) | 「`cargo test` 의 `... ok` 줄 수와 `test result` 합이 다르면 시험 출력이 줄에 섞였는지 본다(엔진 `killing_a_hung_worker_returns_promptly` 가 그렇다).」 |
| 공통 계약 「검증」: `Cargo.lock` 을 바꿨을 때 `name`·`version` 줄 diff 로는 기존 패키지의 의존 선택이 바뀐 것을 놓쳤다 | 같은 곳(저장소 밖) | 「`Cargo.lock` 을 바꿨으면 main 의 lock 에서 다시 해석한 것과 비교해 기존 패키지의 `dependencies` 가 바뀌지 않았는지 본다(`git show main:Cargo.lock > Cargo.lock` 후 `cargo metadata --offline`).」 |

## 검증

- 설계 문서 YAML 블록은 주석 두 줄만 바뀌었다(`logging.md`·`config.md` 의 `content_debug_until` 줄). `cargo test -p talkloft-config` 는 35개 통과, 0 실패다.
- 새 문서 상대 링크와 고친 문서의 상대 링크가 모두 존재한다.
- 한국어 「~한다」체를 썼고, 이 기록에 다이어그램은 없다.
