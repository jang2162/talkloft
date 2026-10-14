# 구현 1단계 판단 기록

구현 1단계 크레이트 작업의 병합 판단, 이월한 리뷰 항목, 사용자 결정이 필요한 것, 지침 문제를 모은 시점 기록이다. 지금 참인 규칙은 설계 문서(`docs/guides/`)가 원본이고, 이 문서는 그 규칙의 근거로 인용하지 않는다.

- 대상: 워크스페이스 뼈대, `config`, `store`, `core`(골격과 `Cleaner`), `llm`, `eval`·`talkloft eval`, `audio`, `engine`, `talkloft traces`, `platform`, 로그(`runtime` 의 `logging`), `runtime` 조립. 각 작업은 구현자 보고서와 독립 리뷰어 보고서를 받아 판정했다(뼈대만 리뷰 없이 병합).
- 데스크톱 앱 껍데기와 `talkloft eval` 의 STT·LLM 파이프라인 연결은 이 기록에 들지 않는다. 판단 기록이 나오면 이 문서를 고치지 말고 따로 남긴다.
- 보고서의 설계 빈칸 채우기·사실 맞추기는 main 의 코드로 확인한 뒤 각 설계 문서의 해당 절에 「지금 참인 규칙」으로 옮겼다. 확정된 결정을 바꾸거나 대안을 고르는 것은 옮기지 않고 아래 「사용자 결정이 필요한 것」에 모았다.

## 작업별 상태

완료 조건은 [구현 안내](../../guides/implementation-guide.md) 「1단계 작업과 완료 조건」 표가 원본이다. 이 표는 그 조건에 비춘 상태다.

| # | 작업 | 완료 | 남은 것 | 사람 확인 필요 |
| --- | --- | --- | --- | --- |
| 1 | 워크스페이스 뼈대 | 크레이트 10개·실행 파일 2개, `rust-toolchain.toml`, `THIRD_PARTY_NOTICES.md`, CI(macOS·Windows·Linux·UI), 서명 스크립트 | CI 실제 실행 결과(특히 Windows Vulkan 빌드) 확인. 의존 경계 자동 검사(제안) | 고정 자체 서명 인증서로 두 번 빌드해 접근성 권한이 유지되는지(인증서가 없어 실서명 미검증). 개발 빌드 식별자 확정(사용자 결정 8) |
| 2 | `config` | 세 파일 타입, 검증과 위치 보고, `version`, 평문 키 거부, 단축키 겹침, 기본 파일 생성, JSON Schema, 설계 예시 YAML 읽기 | 단축키 별칭을 handy-keys 와 맞추기, `vad.*` 0 검증, `paste_keys`·`content_debug_until` 검증, JSON Schema 를 에디터가 찾게 둘 자리(이월 표) | — |
| 3 | `store` | 다섯 테이블 마이그레이션, 후속 열 NULL 허용, WAL, ULID, 톰스톤, 왕복 시험, 읽기 전용 열기 | 목록 필터 쿼리, 보존 기간 정리, 발화 톰스톤과 수정 행의 관계(이월 표) | — |
| 4 | `core` 골격 | trait 셋, 체인(타임아웃·예산·`raw`·취소), 사전 치환, `Sensitive`, 녹음 세션·조각 전사, 트레이스 기록, 말투 분류, 정리 프롬프트 조립·출력 검사 | 세션 `Drop`, 늦은 취소, 말투 분류 한계(이월 표). 무음·부분 전사 처리(사용자 결정 6) | — |
| 5 | `eval` + `talkloft eval` | 매니페스트, 정규화 CER, 단계별 용어 정확도, 과잉 복원율, 말투·어미 유지율(core 분류기 연결), `summary.md`·`items.jsonl`, `compare`, 텍스트 입력 채점(`eval score`) | 오디오에서 STT·LLM 까지 도는 파이프라인 모드는 연결 작업 중 | — |
| 6 | `audio`, `engine` | Handy `audio_toolkit`·`engine_supervisor`(`UPSTREAM.md` 포함), `TranscribeCppStt`, 카탈로그 3개 모델, 받기·이어받기·sha256 검증·검증 기록, 준비 운전, GPU 실패 시 CPU 재시도. `talkloft models download whisper-small` 실제 동작 | `talkloft eval --realtime` 공개 예제 음성 실행(파이프라인 모드 대기) | 실제 마이크 녹음, Windows Vulkan 빌드·전사, 실제 GPU 드라이버 충돌 |
| 7 | `llm` | `OpenAiCompatibleLlm`, `AnthropicLlm`, 오류 분류, 키는 `secrecy`, 정리 프롬프트 조립·출력 검사(core) | `talkloft eval` 에서 LLM 단계 측정(파이프라인 모드 대기). 추론·온도 설정(사용자 결정 3) | — |
| 8 | `platform` + 데스크톱 앱 | `platform` 크레이트: 단축키 4방식 상태 기계, 포커스 앱 기록, 영수증 붙여넣기·복원, 클립보드 기록 제외 표시, 권한 확인, Secure Input 대체 등록 판단(전부 OS 없이 시험) | 데스크톱 앱(녹음 알약, 첫 실행 안내, 트레이, 기록 화면, `fix_last`)은 진행 중. 이월 표의 platform 항목 | 구현 안내 「수동 확인 목록」 전부. Windows 한국어 키보드(사용자 결정 4) |
| 9 | `talkloft traces` | `list`·`show`·`diff`, `--json`, 읽기 전용 열기 | 큰 DB 에서 목록 메모리(이월 표) | — |
| 10 | 로그 | 실행 파일별 로그, 교체·보존, 카나리아 누출 시험(CI), 충돌 기록, 진단 정보 내보내기 | 조립된 파이프라인 전체를 도는 카나리아(앱·파이프라인 연결 뒤), mcp 표준 출력 보호(이월 표) | — |
| — | `runtime` 조립(완료 조건 표 밖) | 경로, 첫 실행 기본 파일, 다시 읽기와 이전 설정 유지, 키 읽기·쓰기, 이 기기 ID, 체인 조립, STT·오디오 열기 | CLI 가 아직 `Runtime::start` 를 쓰지 않음(파이프라인 연결 몫) | D-21 「앱과 CLI 가 같은 키체인 항목을 묻지 않고 읽는지」(서명된 앱·CLI 가 생긴 뒤) |

## 병합 때 고친 것

리뷰가 「병합 전 수정」으로 올린 것만 고치고 병합했다. 나머지는 「이월한 리뷰 항목」에 있다.

| 작업 | 고친 것 |
| --- | --- |
| config | 숫자·열거값으로 쓴 값이 진단 메시지로 새던 길을 막았다. 프롬프트 내용과 창 제목 정규식을 찍던 `Debug` 를 손으로 써서 가렸다. 함께 같은 `id` 프로필의 자기 겹침 오류, 엉뚱한 자리의 평문 키, 단축키 목록 공개 API(`ConfigSet::hotkeys`), 사전 `match` 중복(오류 → 경고하고 앞의 것만)도 고쳤다 |
| store | 톰스톤이 `updated_at` 을 올리는지 시험을 더했다. `llm_attempts_json` 을 내용 보호 타입으로 바꿨다. `busy_timeout` 을 WAL 전환 전에 건다 |
| core 골격 | 타임아웃·예산 초과 때도 제공자에게 넘긴 칸 토큰을 켠다(블로킹 엔진이 신호를 받게). 말투 결과의 어미가 `Debug` 로 새던 길을 막았다. 조사 목록을 넓혔다. 마지막 조각 뒤 취소를 시험으로 지켰다. `SttResult` 에 모델 출처 네 칸을 더해 트레이스에 남긴다 |
| core `Cleaner` | 출력 검사 없이 LLM 체인을 부르는 공개 경로를 닫았다(정리 경로는 `Trace::run_llm` 하나). 사전 용어가 `Debug` 로 새던 길을 막았다 |
| llm | Anthropic 요청에서 `temperature`·`thinking` 을 빼고 추론 설정은 선택으로만 연다(최신 모델이 400 을 내서. 설계와의 충돌은 사용자 결정 3). 루프백 주소 요청이 환경 변수 프록시로 나가던 길을 막았다. 비정상 종료 사유의 텍스트를 성공으로 넘기지 않는다 |
| eval | 오류 메시지로 정답·받아쓴 텍스트가 새던 길 셋을 막았다. `--mic all` 결과를 마이크별로 나눈다. core 말투 분류기를 연결하고 유지율 정의를 앱과 같게 맞췄다 |
| audio | 정지 실패가 기다리던 `next_chunk` 에 닿지 않던 순서를 고쳤다(오류를 채널 순서 안에). `stop` 없이 버린 녹음이 녹음기를 「녹음 중」으로 굳히지 않게 했다. 녹음기를 trait 뒤로 빼 정지 순서를 시험한다 |
| engine | Windows CI 에 Vulkan SDK 를 깔고 `--all-features` 를 뺐다. 카탈로그 모델은 검증 기록이 있어야 올린다(규칙 12). 텐서 덤프 환경 변수를 워커에 넘기지 않는다(규칙 4). 체인 타임아웃 때 멈춘 워커를 실제로 멈춘다. 데이터 폴더 계산을 하나로 모았다 |
| traces | 사용자 취소를 폴백으로 세지 않는다. 표준 출력이 닫혀도 패닉하지 않고 0 으로 끝난다(eval 도 같이) |
| platform | 붙여넣기 키를 보내지 못하면 텍스트를 클립보드에 남긴다(전에는 0.5초 뒤 사라짐, 규칙 10). Windows 클립보드 쓰기 실패를 성공으로 보고하지 않는다 |
| 로그 | 충돌 기록 카나리아가 실제로 검사하게 고쳤다. CLI 시험이 사람의 실제 데이터 폴더를 쓰지 않게 가짜 홈에서 돈다. 진단 zip 의 설정 사본에서 평문 키를 여러 형태로 가리고, 가린 뒤에도 남으면 그 파일을 빼고 안내만 넣는다 |
| runtime | `device_id` 를 원자적으로 게시한다(빈 파일이 남거나 동시 첫 실행이 갈라지지 않게). 살아남은 리뷰어 변이 세 자리(`command_chain` 키 미리 읽기, 키체인 오류 바이트, 동시 첫 실행 분기)에 시험을 더했다 |

## 이월한 리뷰 항목

| 작업 | 무엇 | 왜 이월 | 언제 다룰지 |
| --- | --- | --- | --- |
| 뼈대 | core·platform 금지 의존 자동 검사(CI 에서 `cargo tree` 로 core 에 tauri·reqwest·cpal·transcribe-cpp 가, platform 에 core 가 없는지) | 지금은 path 의존이 talkloft 크레이트끼리만 막는다. 금지 외부 크레이트가 아직 없다 | 다음 CI 손질 때. workspace.md 「테스트와 CI」 표에 행을 함께 넣는다 |
| config | 단축키 겹침 정규화가 handy-keys 와 다르게 보는 쌍: `win`·`super`·`meta`=`cmd`, `right_win`=`right_cmd`, `return`=`enter`, `backspace`=`delete`, `=`=`equal`, `altgr`=`right_alt`. 좌우 없는 수정 키가 좌우 지정 키와 실행 중 겹치는 것(`alt` 가 오른쪽 Alt 에도 맞음). 수정 키 단독 단축키가 다른 조합에 들어 있는 것 | 거짓 양성은 없고 거짓 음성뿐이다. 겹친 둘째 단축키는 platform 이 등록 실패로 보고한다 | config 를 다시 손볼 때. 별칭을 더하고 hotkeys-profiles.md 「녹음 단축키 동작 방식」의 정규화 문장을 같이 고친다. config 가 handy-keys 를 직접 쓰는 안은 Linux CI 에 evdev 를 끌어와 택하지 않는다 |
| config | `ctrl+plus`·`right_fn` 은 설정 검증을 통과하고 등록에서 실패한다. `fn` 을 Windows 에서 쓰면 경고가 없다 | 드묾. 등록 결과로 보고된다 | 위와 같이 |
| config | 맵 키(제공자 ID 등)에 비밀을 붙여 넣으면 참조 오류 문구와 경로에 그대로 나온다 | 드문 실수. 모르는 키만 가린다 | 진단 메시지 손질 때 |
| config | 정규식이 틀린 사전 규칙은 값에 남기고(core 가 건너뜀) 중복 규칙은 값에서 뺀다. 처리 위치가 둘이다 | 동작은 같다 | config·core 를 함께 손볼 때 정규식 실패 규칙도 config 가 빼는 쪽으로 |
| config | JSON Schema 를 어디에 써서 에디터가 찾게 할지 | `json_schema(kind)` 만 있다 | CLI 에 `talkloft config schema --out <dir>` 를 두고 기본 파일 머리에 `# yaml-language-server: $schema=…` 를 넣는 안. config.md 「불러오기, 검증, 변경 반영」에 한 줄 |
| config | `vad.pause_ms`·`max_chunk_ms` 0, `output.paste_keys`, `logging.content_debug_until` 형식을 설정 검증이 보지 않는다(각각 audio·platform·runtime 이 쓸 때 거부·무시) | 쓰는 쪽이 막는다 | config 손질 때. 설계 문서에는 「설정 검증은 아직 보지 않는다」로 적어 두었다 |
| config | 코드 주석과 기본 파일 주석이 「handy-keys 표기」라고 적는다(handy-keys 는 `right_option` 을 읽지 못하고 `option_right` 를 쓴다): `crates/config/src/hotkey.rs` 의 `HotkeyBinding.keys` 문서 주석·`canonical_keys` 문서 주석·`JsonSchema for HotkeyBinding` 의 `description`, `crates/config/defaults/config.yaml` 의 `keys: right_option` 줄 주석 | 이번 문서 작업의 경계 밖 파일이다. config.md 예시의 같은 주석은 고쳤다 | config 를 다음에 손볼 때 바로. 넣을 문장: 「설정 파일 표기(좌우는 앞: `right_option`). handy-keys 표기(`option_right`)로는 talkloft-platform 이 옮긴다」. 기본 파일 주석은 config.md 예시와 같게 「좌우는 앞에 쓴다(right_option)」 |
| store | 목록 필터 쿼리(`list_utterances(filter)`: 기간·프로필 등 SQL). 지금 `traces list` 는 기록 전체를 메모리에 올린다(행 5만 개·210 MB DB 에서 약 220 MB) | 브리프 경계 밖. 보존 기본값이 「지우지 않음」이라 DB 는 계속 자란다 | 1순위. 플레이그라운드 서비스를 core 로 옮길 때 |
| store | 보존 기간 정리 쿼리 없음. 발화를 톰스톤으로 지워도 수정 행은 그대로이고, 그 관계 규칙이 설계에 없다 | 1단계 범위 밖 | 보존 정리와 기록 화면 편집을 만들 때 규칙을 storage.md 에 정한다 |
| store | 시험의 설계 열 목록이 손으로 옮긴 상수다 | 문서와 대조해 열 수가 맞다 | 스키마 판을 올릴 때 |
| core | `RecordingSession` 에 `Drop` 이 없어 버리면 마이크가 열린 채다(audio 의 `RecordingSource` 는 버리면 취소한다). `Trace::outcome()` 이 `finish()` 뒤에 온 취소를 보지 못한다. 키 뗀 시각을 인자로 받는 `finish_at` 이 없다 | 앱 조립 전이라 쓰는 쪽이 없다 | 데스크톱 앱 조립 때. 그 전까지 앱은 `finish` 전에 세션 토큰을 복제해 붙여넣기 직전에 확인한다 |
| core | 체인 `select!` 의 `biased`(응답과 취소가 동시에 오면 취소가 이김)에 시험이 없다 | 멈춘 시계 시험 하나로 된다 | core 체인을 다시 손볼 때 |
| core | 말투 분류: 받침 없는 ㅓ·ㅐ 로 끝나는 명사(에러·서버·데이터)를 해체로 읽는다. 문장부호 없는 원문은 말투가 섞여도 한 문장으로 읽혀 변화로 잡힌다 | 설계가 근사치라고 둔다. 평가 말투 유지율에 영향 | D-14 첫 평가 전에 eval 쪽에서 오탐을 재 보고 결정. 고치면 playground.md 「말투 변화 감지」 분류 문장을 함께 |
| core `Cleaner` | 사용자 층(rules.md·스타일 규칙·지시문·용어·예시 output)이 템플릿 태그(`</RULES>` 등)를 닫거나 흉내 낼 수 있다. 기본 규칙과 출력 검사는 그대로라 규칙 9 위반은 아니다 | 에이전트가 사용자 층을 쓰는 것은 8단계 | `prompt propose` 를 만들 때. playground.md 「안전장치」에 「사용자 층의 템플릿 태그는 무력화하거나 propose 검증에서 거부한다」 한 줄 |
| core `Cleaner` | `GuardSettings` 에 검증이 없어 범위를 넓히거나 `NaN` 을 넣으면 검사가 사실상 꺼진다 | 사용자가 닿을 설정 키가 없다 | 기준값을 설정으로 열 때(사용자 결정 15) 유한값·`0 < min ≤ max`·`0 ≤ max_term_loss < 1` 검증 |
| core `Cleaner` | 용어 보존을 부분 문자열로 대조해 2글자 용어(`go`, `id`) 손실을 놓친다 | 의도한 관대한 쪽 | D-12 기준값 평가 때 단어 경계 대조와 비교 |
| core `Cleaner` | Windows 에서 줄 끝(CRLF)이 다른 같은 rules.md 가 다른 프롬프트 버전이 된다 | 시험하지 않음 | 2단계 동기화 전 |
| core | `SttSettings.vocabulary` 가 평문 `Vec<String>` 이다(`Cleaner` 는 가렸다) | 기존 관례 | core 를 다시 손볼 때 같은 타입으로 맞출지 |
| llm | 표에 없는 4xx 를 `Unavailable` 로 넘겨 설정 오류(없는 모델, 거부되는 매개변수)가 조용한 상시 실패가 된다 | 분류 자체는 맞다 | 앱 알림을 만들 때. providers.md 「체인과 폴백」에 「같은 제공자가 연속으로 4xx 를 내면 설정을 확인하라고 한 번 알린다」 |
| llm | 성공 응답 본문 크기에 상한이 없다. `provider_from_config` 가 추론 설정을 읽지 않는다. 헤더 `set_sensitive` 에 시험이 없다 | 체인 타임아웃이 무한을 막는다. 설정 필드가 정해지지 않았다 | 사용자 결정 3 이 정해질 때 함께 |
| llm | Linux CI 에 llm 이 들어가면 `aws-lc-sys`(C 빌드)가 필요하다 | 지금 Linux 잡에 llm 이 없다 | eval 이 llm 에 의존하게 될 때 |
| eval | 과잉 복원율이 `expected` 에 원래 없는 `keep_korean` 낱말(자기 수정으로 빠진 것)도 바뀐 것으로 센다 | 근사 정의 | 첫 평가 전. 분모를 「`expected` 에 들어 있는 `keep_korean`」으로 좁히면 evaluation.md 「지표」 표를 함께 |
| eval | `compare` 가 두 실행의 발화 집합이 달라도 지표 차이를 그대로 낸다. `--split all` 이 dev·holdout 을 한 표에 섞는다 | 한쪽에만 있는 발화는 따로 적는다 | eval 을 다시 손볼 때 경고 문구 |
| eval | 실행 이름이 현재 폴더의 디렉터리와 같으면 그쪽을 연다. `summary.md` 에 명령줄 경로(절대 경로면 홈 경로)가 들어간다. 지표 「발화 수」가 분모 0 인 발화도 센다. 쓰다 실패하면 반쯤 찬 실행 폴더가 남는다 | 사소 | 위와 같이 |
| eval | 매니페스트 타입 오류에 줄 번호가 없다(config 의 YAML 위치 표가 비공개라 eval 이 따로 읽음) | 키 경로는 있다 | config 가 위치 표를 공개하면 합친다 |
| audio | `stop` 이 부른 스레드를 막는다(장치가 빠졌으면 2초). 녹음 중 장치가 끊겨도 `Stream` 오류가 나지 않고 앞부분만 정상 종료로 보고된다 | 마이크가 있어야 재현된다 | runtime·앱 조립 전. 녹음기의 「다시 열어야 함」 상태를 보고 꼬리 뒤에 `Stream` 오류를 낸다 |
| audio | VAD 오류를 말소리로 볼 때 기록이 없고, 시작 판정 직전이면 같은 소리가 프리롤로 두 번 들어간다 | 드문 경로 | audio 를 다시 손볼 때 |
| audio | `RecordingSource` 가 전체 녹음 PCM 을 버려 `keep_audio`·최근 오디오 보관이 받을 길이 없다. `first_audio` 가 동기 채널이다. Handy 원본 주석 하나가 프리롤 수정 뒤로 틀린 말이다 | 쓰는 쪽이 없다 | 최근 오디오 보관(8단계)과 앱 조립 때 |
| audio | 조각 끝에 약 `pause_ms` 무음이 붙는다. STT 가 끝 무음에서 환각을 내는지 | 평가 항목 | D-13 평가에서 함께 본다 |
| audio | `vad-rs` 빌드가 ONNX Runtime 바이너리를 내려받는다. 배포 패키지에 동적 라이브러리를 넣어야 하는지 | 배포 작업 몫 | 배포(distribution) 작업 |
| engine | 받기 잠금 경쟁: 원래 이름 파일 확인이 잠금 앞에 있고, 잠금 파일을 지워 inode 경쟁이 생긴다. `Busy` 시험이 없다 | 섞인 파일은 sha256 이 막는다 | engine 을 다시 손볼 때. 잠금을 먼저 잡고 잠금 파일은 지우지 않는다 |
| engine | 취소가 블로킹 작업 시작보다 먼저 오면 고아 전사가 끝까지 돈다. 취소→워커 종료 시험이 모델이 있어야만 돈다. 「먼저 온 하나만 행동」 가드는 실증되지 않았다 | 구간이 짧다. CI 에 모델이 없다 | 사용자 결정 5 와 함께. 모델 시험 실행 명령은 구현 안내 「구현 중 확인할 것」에 적었다 |
| engine | `DownloadOptions::cancel` 이 `AtomicBool`(core `CancelToken` 이 아님). `.part` 이름에 리비전이 없다. 다시 받을 때 비 TTY 진행률이 안 나온다 | 정확성 문제가 아니다 | 앱의 받기 화면을 만들 때 |
| engine | 검증 기록 뒤 같은 이름·크기로 내용만 바뀐 파일은 올릴 때 잡지 못한다 | 해시를 다시 하지 않는 대가. `models verify` 가 잡는다 | 그대로 둔다(models.md 에 적었다) |
| traces | 쓰기 권한 없는 폴더에서 읽기 전용 열기가 「쓰려 했다」는 SQLite 오류로 나온다. `diff` 사람용 출력의 「바뀐 종결 어미 -개」 | 드묾 | traces 를 다시 손볼 때 |
| platform | 포커스 확인과 붙여넣기 키 사이에 이전 클립보드 저장(다른 앱의 약속 데이터를 그 자리에서 만들게 함)이 끼어 앱이 바뀔 틈이 넓다 | 판단 로직은 맞다 | 앱 조립 전. 키를 보내기 직전에 포커스를 한 번 더 본다 |
| platform | Windows 정산이 두 번 돌 수 있어 복원이 새 게시를 덮을 수 있다(Handy 에서 물려받음). Windows 에서 영수증 뒤 복원이 실제로 일어나는지(시퀀스 번호) 미검증. 클립보드 쓰기 실패 시험은 Windows 에서만 돈다 | Windows 기기가 없다 | Windows 수동 확인 때(구현 안내 「수동 확인 목록」에 넣었다) |
| platform | 단축키 시각을 이벤트를 꺼낼 때 찍어, 콜백이 막히면 `hybrid` 0.5초 판정이 틀어진다. Secure Input 대체 등록의 눌림을 단축키 상태 기계에 넣을 API 가 없다. 녹음 중 `set_bindings` 를 부르면 상태가 초기화된다. 감시 스레드 생성 실패를 삼킨다 | 앱 조립 전 | 데스크톱 앱 조립 때. `on_command` 를 채널로 바꾸고 `inject` API 를 둔다 |
| platform | 사용자 지정 `paste_keys` 의 글자 키를 유니코드로 보내 한국어 입력 소스에서 틀린 키가 나갈 수 있다(macOS) | 미검증 | 수동 확인(구현 안내 목록에 넣었다) 뒤 키코드로 바꾼다 |
| 로그 | 시작할 때 정리가 `retention_days: 0` 이면 오늘 파일을, 크기 상한이면 쓰는 중인 파일을 지울 수 있다 | 기본값에서는 일어나지 않는다 | runtime 로그를 다시 손볼 때. 오늘 날짜 파일은 기간·크기 어느 쪽으로도 지우지 않거나 config 검증에서 최소 1 |
| 로그 | `tracing-appender` 가 종료 때 버퍼가 꽉 차 있으면 표준 출력에 한 줄을 쓴다(규칙 13) | 일어날 확률이 낮다 | `talkloft mcp` 를 만들 때 mcp 쓰기만 자체 채널로 |
| 로그 | 앱이 Tauri 종료 경로에서 로그 가드를 버리지 않으면 마지막 줄을 잃는다 | 앱이 없다 | 데스크톱 앱 조립 때 `Logging` 을 Tauri 상태에 두고 `RunEvent::Exit` 에서 버린다 |
| 로그 | 설계의 「받아쓰기 전체를 도는」 runtime 카나리아가 아직 없다. 내용 모드가 다시 켜지면 이전 세션 내용 로그를 지우지 않는다. `talkloft mcp` 는 `LogKind::Mcp` 로 걸어야 한다. 내용 로그를 못 열면 기록마다 경고한다 | 조립된 파이프라인이 없다 | 파이프라인·mcp 를 만들 때. 조립 작업 완료 조건에 「가짜 STT·LLM 으로 카나리아 발화를 끝까지 돌리고 `logs/` 전체(충돌 기록 포함)에 없음」 |
| 로그 | 진단 `system.txt` 를 CLI 는 실행 파일·버전·OS·아키텍처만 채운다. 코어가 내용 로그에 쓸 주입 자리(`ContentLog` 를 받는 trait·콜백)가 없다 | 조립 쪽 몫 | 데스크톱 앱 조립 때 |
| runtime | `Assembly::profile_command_chain` 이 없어 명령 방식 체인 폴백(프로필 `command_chain` → 프로필 `chain` → `llm.chain`)을 앱이 다시 짜야 한다 | 명령 방식은 6단계 | 선택 텍스트 작업 때 |
| runtime | `Runtime::reload` 를 동시에 두 번 부르면 오래된 구성이 이길 수 있다. 환경 변수(`HOME` 등)가 비었을 때 「설계에 없는 OS」 오류 문구가 나온다. 마이크를 안 여는 시험이 audio 의 확인 순서와 기본 `vad.backend` 에 기댄다 | 앱 감시자가 없다 | 앱 조립 때. reload 를 잠그고, 문구를 고치고, 시험에 `vad.backend: silero` 를 명시 |
| runtime | 동시 첫 실행에서 진 쪽이 만든 `device` 행이 쓰이지 않은 채 남는다 | 지우는 store API 가 없다. 기록은 갈라지지 않는다 | 2단계 동기화 전 |
| runtime | keyring 3 의 macOS 저장소 종류에 따라 D-21 의 「키체인 접근 그룹」 선택지를 쓸 수 없을 수 있다(확인하지 않은 기억) | 서명된 앱·CLI 가 없다 | D-21 확인 때 함께 |

## 사용자 결정이 필요한 것

확정된 결정을 바꾸거나 대안 중 하나를 골라야 해서 설계 문서에 반영하지 않은 것이다. 고르면 새 결정 문서(D-27…)를 쓰고 결정 로그 표와 아래 문서 자리를 함께 고친다.

| # | 무엇 | 왜 | 대안 | 추천 | 고르면 바뀔 문서 자리 |
| --- | --- | --- | --- | --- | --- |
| 1 | Handy 최신 녹음 구조(`handy-recorder` 크레이트 + transcribe.cpp 0.4 의 Silero VAD)로 옮길지. 지금은 Handy 의 한 커밋(transcribe-cpp `=0.3.1` 판)에 고정 | 그 커밋 다음 Handy 는 녹음·리샘플링을 독립 크레이트로, Silero 를 transcribe.cpp VAD(GGUF v6.2, 512 샘플)로 옮겼다. 복사할 줄이 약 4분의 1 로 줄고 ONNX Runtime 내려받기가 없어진다 | (a) 지금 고정 유지 (b) 옮김: audio 가 transcribe-cpp 에 의존하고 engine 과 함께 `0.4.x`, cpal 대신 포크(`handy-cpal =0.18.2`), rubato `0.16` → `5.0` | (a). D-05·D-13 평가를 지금 코드로 먼저 끝내고, 평가 뒤 transcribe-cpp 0.4 로 올릴 때 함께 검토. 평가 도중 VAD 가 바뀌면 D-13 결과가 무효가 된다 | D-04 「독립 크레이트」 표(`vad-rs`·`cpal`·`rubato`)와 「Handy 앱 내부 모듈」 표(`audio_toolkit`), workspace.md 「공통 규칙」 고정 목록과 「가져온 코드 관리」, models.md 「카탈로그」 VAD 모델, mvp.md 「Handy 에서 가져오는 것」, 구현 안내 「구현 중 확인할 것」 `vad-rs` 줄 |
| 2 | VAD 조각 나누기의 주체. D-08 과 providers.md 는 「core 오케스트레이터」, 구현은 `talkloft-audio` 의 `ChunkSegmenter`(core trait `AudioSource` 가 이미 「VAD 로 자른 조각」을 낸다) | 확정 결정과 구현이 다르다. `talkloft eval --realtime` 은 core 만 의존하므로 조각 나누기가 audio 에 있으면 평가가 쓸 길이 runtime 을 거쳐야 한다 | (a) audio 에 둔다(결정 보완) (b) `ChunkSegmenter` 와 VAD trait 을 core 로 올린다(순수 Rust 라 가능하지만 Handy 코드가 core 로 갈라져 들어감) | (a). 평가는 runtime 이 audio 를 넣어 주면 같은 코드를 쓴다. 보완 문장: 「VAD 조각 나누기(쉼·최대 길이)는 `talkloft-audio` 가 하고, `AudioSource` 가 녹음 하나를 순서 있는 조각 스트림으로 낸다. core 는 조각을 받아 전사·문맥 이어 붙이기를 맡는다」 | D-08 「결정」, providers.md 머리 문단과 「구성 요소」 그림(`RecordingSession` 의 「녹음·VAD 조각」), workspace.md 크레이트 표(core·audio 행), evaluation.md 「채점 도구」 그림 |
| 3 | D-12 의 `temperature` 0 과 추론 끄기를 최신 모델에서 어떻게 지킬지 | Claude 4.7 이후 모델(Opus 5·5.5, Sonnet 5·5.5, Fable 등)은 기본값이 아닌 `temperature` 를 보내면 400 이다. Sonnet 5 이후는 `thinking` 을 생략하면 추론이 켜지고 일부는 끌 수 없다. 기본 로컬 모델 `qwen3:8b`(Ollama)도 기본으로 추론한다. 지금 `AnthropicLlm` 은 `temperature` 를 보내지 않는데 트레이스 `llm_params_json` 은 0 을 기록한다. OpenAI 추론 모델(o·gpt-5 계열)은 `max_tokens` 와 `temperature` ≠ 1 을 거부한다 | (a) D-12 보완: 「`temperature` 0 은 받는 제공자에만 보낸다. 표본 추출 매개변수를 거부하는 모델은 생략한다」 + 설정 선택 필드 `anthropic` 의 `effort`(`low`…`max`, 생략하면 보내지 않음), `openai_compatible` 의 `reasoning_effort`(생략하면 보내지 않음) (b) D-07 결정 때 한꺼번에 | (a) 를 D-06·D-07 평가 전에. 평가가 추론 켜진 상태로 지연을 재면 결과가 무의미하다. 트레이스에는 제공자가 실제로 보낸 매개변수를 남기게 한다. `max_completion_tokens` 는 D-07 에서 OpenAI 추론 모델을 고를 때만 | D-12 「결정」, cleanup-prompt.md 「요청 구성」 요청 매개변수 줄, providers.md 「LLM 제공자」 추론 줄, config.md 「config.yaml」 `llm.providers` 예시와 규칙, playground.md 「저장소 변경」 `llm_params_json` |
| 4 | Windows 기본 녹음 키 `right_alt` 가 한국어 키보드에서 한/영 키로 들어올 가능성 | 한국어 배열에서 오른쪽 Alt 는 VK_HANGUL, 오른쪽 Ctrl 은 VK_HANJA 를 보낼 수 있고 handy-keys 의 Windows 키 표에는 둘 다 없다. 맞다면 Windows 기본 단축키가 동작하지 않는다(미검증) | (a) Windows 한국어 키보드에서 먼저 확인(구현 안내 「구현 중 확인할 것」에 넣었다) (b) 맞으면 handy-keys 상류에 VK_HANGUL·VK_HANJA 지원 제안 (c) 수정 키 단독이 아닌 Windows 기본값 | (a) 뒤 (b), 그동안 (c). `right_ctrl` 로 바꾸는 안은 같은 이유로 막힐 가능성이 높아 추천하지 않는다 | D-16, hotkeys-profiles.md 「녹음 단축키 동작 방식」 기본 단축키 줄과 「전역 단축키 목록」, config.md 예시 주석, `crates/config` 의 Windows 기본 파일 |
| 5 | 로컬 STT 취소 방식. providers.md 「동시성과 취소」는 「transcribe-cpp 의 `CancelToken` 에 연결」, 구현은 Handy 방식대로 엔진 워커를 끝낸다 | 세션 취소뿐 아니라 체인의 칸 타임아웃마다 워커를 새로 띄우고 모델을 다시 올린다(whisper-small Metal 에서 다음 전사 0.3~0.9초, 큰 모델은 더 김). 다시 올린 뒤 준비 운전은 하지 않는다. 멈춘 GPU 커널은 협조적 취소로 못 멈추므로 죽이는 길은 어차피 필요하다 | (a) 결정 보완: 「로컬 STT 취소는 엔진 워커를 끝낸다. 다음 발화는 모델을 다시 올린다」 (b) 협조적 취소를 먼저(프로토콜 취소 신호 → 워커 안 `CancelToken`), 기한 안에 안 끝나면 종료(Handy 에서 갈라지는 변경이라 `UPSTREAM.md` 에 적음) | (a) 로 1단계를 가고, D-13 평가에서 타임아웃 빈도와 재로드 시간을 같이 재서 (b) 가 필요한지 본다. 재로드 뒤 준비 운전은 다시 한다 | D-08 또는 D-04 보완, providers.md 「동시성과 취소」, models.md 「올리기와 준비 운전」 |
| 6 | 무음 발화와 부분 전사 | 전사 결과가 비면 core 는 `Outcome::Empty`(입력하지 않음)인데 `utterance.status` 에 맞는 값이 없다. 녹음 중 오디오가 끊기면 이미 받아쓴 앞 조각까지 버린다(규칙 10 은 LLM 체인 규칙이고 부분 전사는 설계가 비어 있다) | 무음: (a) `status` 에 `empty` 추가 (b) 기록하지 않음 (c) `failed`. 오디오 오류: (a) 성공한 조각이 하나 이상이면 그 텍스트로 계속(치환·LLM, 입력 상태는 runtime 이 정함) (b) 지금처럼 버림. 한 조각 STT 실패는 둘 다 지금처럼 멈춤 | 무음 (a), 오디오 오류 (a). 사용자는 이미 말했고 텍스트가 있다 | storage.md 「`utterance`」 `status` 행, providers.md 「체인과 폴백」 STT 실패 항목(「녹음 중 오디오 입력이 끊기면 그때까지 전사한 조각으로 처리를 이어 간다. 한 조각이라도 STT 가 실패하면 발화 전체를 입력하지 않는다」) |
| 7 | `profiles.yaml` 의 `default` 를 생략했을 때 동작, STT 제공자 타임아웃 설정 키 | `default` 가 없고 앱 매칭도 안 되면 무엇을 쓸지 설계에 없다(지금 `None`). config.md `stt` 에 `timeout_ms` 키가 없어 runtime 이 STT 칸에 제한을 두지 않는다. 엔진이 멈추면 사용자가 취소할 때까지 끝나지 않는다 | `default`: (a) 목록의 첫 번째 켜진 프로필 (b) `default` 를 필수로. STT 타임아웃: (a) `stt.providers.<id>.timeout_ms`(또는 `stt.timeout_ms`) 키를 두고 값은 D-05 뒤 (b) runtime 고정값 | `default` (a). STT 타임아웃 (a), 값이 정해지기 전에는 runtime 이 넉넉한 유한값을 둔다 | D-09 보완, config.md 「profiles.yaml」 목록과 「config.yaml」 `stt` 예시·규칙, hotkeys-profiles.md 「어떤 프로필을 쓰나」, providers.md 「체인과 폴백」 |
| 8 | macOS 개발 빌드 식별자와 스크립트 | 앱 번들 식별자 `dev.talkloft.desktop`, CLI 서명 식별자 `dev.talkloft.cli`, 스크립트 `scripts/macos-dev-build.sh`(CLI 를 번들 안 `Contents/MacOS/talkloft` 에 넣음)는 설계에 이름이 없었다. 이 값은 접근성 권한(TCC)과 키체인 허락 판정에 들어가 나중에 바꾸면 사용자 권한이 풀린다 | (a) 지금 값으로 확정 (b) 다른 이름 | (a). 확정하면 distribution.md 「지금: 권한이 풀리지 않게 하기」 끝에 「개발 빌드는 `scripts/macos-dev-build.sh` 로 만든다. 번들 식별자는 `dev.talkloft.desktop`, CLI 서명 식별자는 `dev.talkloft.cli` 로 고정한다. 바꾸면 이미 준 접근성 권한과 키체인 허락이 풀린다.」 | D-25 보완, distribution.md 「지금: 권한이 풀리지 않게 하기」 |
| 9 | Silero VAD 모델 파일을 개발자·CLI 가 어떻게 얻는지 | 파일(`silero_vad_v4.onnx`)과 찾는 순서는 models.md 에 적었지만, 개발자가 받는 곳과 앱 번들(Tauri 리소스)에 넣는 방법이 정해지지 않았다. 없으면 기본 설정(`vad.backend: silero`)으로는 녹음을 열지 못한다 | (a) 앱 빌드가 고정 주소에서 sha256 을 확인해 받아 리소스에 넣고, 개발자는 같은 스크립트로 받아 `TALKLOFT_SILERO_MODEL` 로 준다 (b) 파일을 저장소에 커밋(MIT, 약 1.8 MB) (c) 개발 기본값을 `earshot` 으로 | (a). 저장소에 바이너리를 넣지 않고, 출처·sha256 을 `THIRD_PARTY_NOTICES.md` 에 함께 적는다 | models.md 「카탈로그」 VAD 모델 항목, workspace.md 「디렉터리」(스크립트), `THIRD_PARTY_NOTICES.md` |
| 10 | 영어 용어 보존 기준의 경계 | cleanup-prompt.md 는 「30%를 넘으면」, D-12 는 「30% 이상 누락이면」 `InvalidOutput` 이다. 코드는 설계 문서를 따라 정확히 30% 는 통과시킨다 | (a) 「넘으면」으로 D-12 보완 (b) 「이상」으로 코드와 설계 문서를 고침 | (a). 어차피 평가로 조정할 기준값이다 | D-12 「결정」, cleanup-prompt.md 「출력 검사」 4 |
| 11 | 사전 치환에서 복수 접미사 `들`과 `하다` 활용형을 허용할지 | 지금은 조사만 허용해 「컴포넌트들을」, 「커밋해」, 「커밋했어」는 바뀌지 않는다. 그런데 공동격 조사 `하고` 는 목록에 있어 「커밋하고」만 바뀐다. 개발자 발화에 「음차 명사 + 하다」와 「-들」이 흔해 용어 정확도에 바로 영향이 있다 | (a) 넓힌다: config.md 「dictionary.yaml」에 「조사 대신 복수 접미사 `들`과 `하다` 활용형(해, 했, 하는, 할, 한, 해서, 해요, 합니다 등)이 붙어도 허용한다」 (b) 넓히지 않고 `하고` 를 목록에서 빼 결과를 한쪽으로 맞춘다 | (a). 놓치는 쪽이 성공 기준(용어 정확도)을 깎는다. 평가 세트로 오치환을 함께 본다 | D-09 보완, config.md 「dictionary.yaml」 |
| 12 | 시작할 때 설정이 틀렸을 때 앱 동작 | 다시 읽기는 마지막 정상 설정을 쓰지만, 시작할 때는 정상 설정이 없다. runtime 은 오류를 돌려준다 | (a) 받아쓰기를 시작하지 않고 오류 위치 알림과 「파일 열기」·「다시 읽기」만 보인다 (b) 그 OS 기본값으로 띄우고 알림(사용자 설정과 다른 단축키가 잡힐 위험) | (a) | config.md 「불러오기, 검증, 변경 반영」, onboarding.md |
| 13 | `model_path` 의 상대 경로·`~` 기준 | 지금은 받은 문자열을 그대로 써서 상대 경로면 현재 작업 폴더 기준이라 앱과 CLI 가 다른 파일을 본다. `~` 는 펼치지 않는다 | (a) 절대 경로만, 상대 경로는 설정 폴더 기준 (b) 상대 경로를 검증에서 거부 | (a). `~` 도 펼친다 | config.md 「config.yaml」 규칙(`model_path` 설명), models.md 「저장과 정리」 직접 넣은 모델 행 |
| 14 | 프로필 `llm.enabled: false` 일 때 `llm_skipped_reason` | 지금 `short_utterance` 와 `fallback_*` 만 있어 꺼진 프로필의 발화는 사유가 비고, LLM 을 부르지 않는 것은 runtime 몫이다 | (a) `disabled` 값을 더한다 (b) 비워 둔다 | (a). 통계·트레이스에서 「건너뜀」과 「꺼짐」을 가를 수 있다 | storage.md 「`utterance`」 `llm_skipped_reason` 행, cleanup-prompt.md 「짧은 발화 건너뛰기」 |
| 15 | 출력 검사 기준값(길이 비율 범위, 용어 손실 30%)을 설정 파일로 열지 | 지금은 core 기본값과 코드 인자뿐이다. 평가가 기준값을 조정하고 결과를 고정할 자리가 필요하다 | (a) `config.yaml` 에 `llm.guard`(검증 포함) (b) 앱 내장값만, 평가 도구는 명령줄로 | (b) 로 시작하고 D-12 기준값 평가가 끝나면 그 값을 내장값으로 고정. 사용자가 바꿀 일이 생기면 (a) | config.md 「config.yaml」, cleanup-prompt.md 「출력 검사」 |
| 16 | `traces show --prompt` 의 「LLM 에 보낸 전체 요청」 | 요청 원본을 남기는 열이 없어 프롬프트 버전·LLM 입력·매개변수·few-shot ID 로 재구성해 보인다. few-shot 본문은 ID 만 있다 | (a) `utterance` 에 `llm_request_json` 열을 더한다(스키마 판 2) (b) 재구성으로 충분하다고 둔다 | (b). few-shot 은 7단계라 그때 다시 본다 | storage.md·playground.md 「저장소 변경」, playground.md 「CLI」 |

## 지침 문제

| 무엇이 틀렸나·비었나 | 어느 문서 어느 절 | 넣을 문장 |
| --- | --- | --- |
| 구분력 실증 절차에 함정 둘이 없다. 복사본으로 되돌리면 수정 시각이 빌드보다 이전이라 cargo 가 변이가 든 낡은 바이너리로 시험을 돌고, 변이가 컴파일 오류면 시험이 0개 돌아 「실패 0」으로 보인다. 여러 워커가 같은 함정을 따로 밟았다 | `base` 스택 「검증」 묶음에 새 절(공용 지침이라 `guideline propose` 로 올린다) | 「프로덕션 코드를 되돌려 시험의 구분력을 실증할 때는 변이가 컴파일되는지 먼저 본다(`cargo build --tests`). 컴파일 오류면 실패 0이 아니라 실증 무효다. 복사본으로 되돌렸으면 복구한 파일을 `touch` 하고 전체 시험을 다시 돌려 통과를 확인한다. 수정 시각이 빌드보다 이전이면 빌드 도구가 변이가 든 낡은 바이너리로 시험을 돈다.」 |
| 「통과를 보기 전에 몇 개가 실행됐는지」 절이 `cargo test` 가 첫 실패 바이너리에서 멈추는 것을 말하지 않는다. 실패가 하나라도 있으면 뒤 바이너리가 돌지 않아 전체 실행 개수를 셀 수 없다 | `rust` 스택(공용 지침, `guideline propose`), 또는 `base` 「「통과」를 보기 전에 몇 개가 실행됐는지 확인한다」 How to apply 끝 | 「`cargo test` 는 첫 실패한 시험 바이너리에서 멈춘다. 실패가 있으면 `--no-fail-fast` 로 다시 돌려 전체 실행 개수를 센다.」 |
| 가져온 코드의 원본 커밋 해시(`UPSTREAM.md`, 규칙 15)가 「문서는 지금을 말한다」의 커밋 해시 금지와 겉보기에 충돌한다. 워커가 「외부 산출물의 날짜」 갈래로 스스로 판단했다 | `base` 스택 `04-citation.md` 「문서는 지금을 말한다」의 「날짜·커밋 해시라고 다 연대기인 것은 아니다」 갈래(`guideline propose`) | 「가져온 코드의 원본 저장소 커밋(`UPSTREAM.md` 등)은 공급망 사실이라 남긴다. 걷는 것은 이 저장소의 커밋 해시다.」 |
| 이력 문서 파일 이름 규칙(`11-docs-layout.md` 「파일 이름은 영문 소문자 kebab-case 로 쓴다」: 앞에 날짜)과 이 문서의 이름(브리프가 정함)이 다르다 | 판단만 필요. 이 문서를 날짜 붙은 이름으로 옮길지 코디네이터가 정한다 | 옮기면 `docs/superpowers/reports/<날짜>-phase1-implementation.md` |

보고서에 올라왔지만 지금은 해소된 것: 저장소 첫 문단의 「구현 1단계를 시작하기 전」 문장(AGENTS 소스와 README 가 이미 「구현 1단계 중」), `mise.toml` 에 cmake 가 없던 것(지금 `cmake = "4.1.6"` 고정), README 확인 명령의 `--all-features`(CI 와 맞춰 고쳤다).

## 사람에게 알릴 것

- 로그 작업의 시험이 한때 실제 홈 폴더로 돌아 이 개발 머신의 데이터 폴더(`~/Library/Application Support/talkloft/data/logs/`)에 `cli-<날짜>.log` 하나를 만들었다. 내용은 메타데이터 두 줄(진단 내보내기 항목 수)뿐이고 지워진 파일은 없다. 지금 CLI 시험은 가짜 홈에서만 돈다. 지울지는 사람이 정한다. 같은 폴더의 `models/`(whisper-small 과 검증 기록)는 engine 작업이 일부러 받은 것이다.
