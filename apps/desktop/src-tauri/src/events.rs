//! 화면(React)으로 보내는 이벤트와 그 값. 타입은 tauri-specta 가 `ui/src/bindings.ts` 로 옮긴다.
//!
//! 받아쓴 텍스트를 화면으로 보내는 것은 기능이지만 이 타입들의 `Debug` 는 로그에 쓰지 않는다. 텍스트가 든
//! 값([`crate::history`] 의 기록 항목)은 이벤트로 보내지 않고 화면이 명령으로 읽어 간다.

use serde::Serialize;
use specta::Type;
use tauri_specta::Event;

/// 녹음 알약 상태(floating-ui.md 「상태와 화면」의 1단계 범위: 숨김·녹음·처리). 알림은 처리 뒤 잠깐 보인다.
///
/// 녹음 중 조각 텍스트는 여기 싣지 않는다. [`PillTranscriptChanged`] 를 받은 알약이 명령으로 읽어 간다.
#[derive(Clone, Debug, PartialEq, Serialize, Type, Event)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PillState {
    Hidden,
    Recording {
        /// 이 녹음의 발화. 알약의 단추가 명령에 실어, 늦게 온 클릭이 다음 녹음에 닿지 않게 한다.
        utterance_id: String,
        profile: Option<PillProfile>,
        /// 녹음을 시작한 UTC 밀리초. 경과 시간은 화면이 센다.
        started_at_ms: f64,
        /// 이번 발화에 맥락으로 넣은 선택 텍스트(D-20 「표시와 제어」). 없거나 `Backspace` 로 뺐으면 `None`. 복사 키로
        /// 읽으면 녹음이 시작된 뒤에 같은 녹음 상태가 이것을 채워 다시 온다.
        selection: Option<PillSelection>,
        /// 통합 처리 녹음에서 릴레이가 정리 모델을 올리는 중이다(D-74 `warming`, D-60 과 같은 표시). 알약은 녹음 표시 곁에
        /// 「모델을 올리는 중」을 보인다. 단계별 녹음은 늘 `false`.
        warming: bool,
        /// 이번 발화의 입력 방식. 알약의 「미리보기」 단추가 이것을 보인다. 패널의 음성 수정은 입력할 글이 아니라 `None` 이다(알약도 띄우지 않는다).
        output: Option<PillOutput>,
        /// 앞 발화의 미리보기 패널이 이 녹음이 끝나기를 기다린다. 알약이 「앞 글이 확인을 기다려요」를 보인다.
        preview_waiting: bool,
        /// 단추 옆에 보일 단축키.
        keys: PillKeys,
    },
    Processing {
        profile: Option<PillProfile>,
        /// 지금 처리 단계. 단계가 바뀔 때마다(받아쓰기 꼬리 → 정리, 정리 중 체인이 다음 칸으로 넘어감) 다시 온다.
        stage: PillStage,
        /// 이 발화의 처리 단계 수. 알약의 진행선이 이 수로 나눠 채운다(floating-ui.md 「상태와 화면」).
        ///
        /// 지금은 늘 [`PROCESSING_STAGES`] 다. LLM 을 부르지 않는 발화(짧은 발화, 정리 끔)도 정리 단계(사전 치환·입력)를
        /// 지나며 「정리 중」으로 보인다 — 짧은 발화인지는 STT 꼬리가 끝나야 알므로 키를 뗀 때 1단계로 셀 수 없다.
        stages: u32,
    },
    Notice {
        notice: Notice,
        /// 다음 녹음 중에 끝난 앞 발화의 알림이다. 녹음 중에는 알약이 녹음을 보이므로 그 녹음의 처리가 끝난 뒤 보인다
        /// (text-insertion.md 「붙여넣을 수 없는 경우」의 알림).
        earlier: bool,
    },
}

impl PillState {
    /// 알약 창이 클릭을 받는가. 아니면 클릭은 아래 앱으로 통과한다(`shell::pill`).
    pub fn accepts_clicks(&self) -> bool {
        matches!(self, Self::Recording { .. })
    }
}

/// 녹음 중인 발화가 미리보기로 열리는가.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PillOutput {
    /// 바로 입력한다. 이번만 미리보기로 바꿀 수 있다.
    Auto,
    /// 이번 발화만 미리보기로 바꿨다. 되돌릴 수 있다.
    ThisTime,
    /// 프로필이나 명령 방식, 고칠 수 없는(또는 모르는) 선택 텍스트가 정해 늘 미리보기다. 바꿀 수 없다.
    Always,
}

/// 녹음을 시작할 때의 설정에서 실제로 등록하는 키(`right_option` 같은 설정 표기). 없앴거나 다른 단축키와 겹쳐서 진 키는
/// `None` 이다.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Type)]
pub struct PillKeys {
    /// `hotkeys.preview_once`
    pub preview: Option<String>,
    /// `hotkeys.finish_recording`
    pub finish: Option<String>,
}

/// 처리 중 알약의 단계 수(받아쓰기 꼬리 → 정리). [`PillState::Processing::stages`] 의 값.
pub const PROCESSING_STAGES: u32 = 2;

/// 처리 중 알약의 단계(floating-ui.md 「상태와 화면」의 처리).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PillStage {
    /// 키를 뗀(`retry_last` 는 누른) 뒤 STT 꼬리를 받아쓰는 중. 1단계.
    Transcribing,
    /// 통합 처리(D-74): 키를 뗀 뒤 릴레이가 남은 조각 전사와 정리를 한 번에 하는 중. 1단계다 — 릴레이가 결과를 내면 바로
    /// 입력하고, 폴백하면 기기가 [`PillStage::Cleaning`] 으로 이어 간다.
    Relay {
        /// 릴레이가 정리 모델을 올리는 중이다(`warming`). 알약은 「릴레이에서 처리 중」 대신 「모델을 올리는 중」을 보인다.
        loading_model: bool,
    },
    /// 받아쓴 것을 정리하는 중. 2단계.
    Cleaning {
        /// 지금 부르는 LLM 체인 칸. 체인이 다음 칸으로 넘어가면 그 칸으로 다시 온다. LLM 을 부르기 전과 부르지 않는
        /// 발화(짧은 발화, 정리 끔)는 `None` 이다.
        llm: Option<PillLlm>,
        /// `llm` 의 준비 운전(모델 올리기)이 끝나기를 기다리는 중이다(D-60). 알약은 「정리 중」 대신 「모델을 올리는
        /// 중」을 보인다.
        loading_model: bool,
    },
}

/// 정리를 맡은 LLM 체인 칸. 표시 이름은 화면이 `model` 로 만든다(pill/view.ts `modelLabel`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PillLlm {
    /// 설정의 제공자 이름(`llm.providers` 의 키).
    pub provider: String,
    /// 그 제공자 설정의 `model`. 설정에서 제공자를 찾지 못하면 `None`(화면은 제공자 이름을 보인다).
    pub model: Option<String>,
}

/// 녹음 알약의 「선택 텍스트 N자 포함」(D-20). 내용은 싣지 않는다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PillSelection {
    /// 맥락으로 쓰는 글자 수(길이 제한을 넘어 가운데를 줄였으면 줄인 뒤의 수).
    pub chars: u32,
    /// 이 프로필에서 처음으로 선택 텍스트를 기기 밖 LLM 제공자에게 보낸다 — 그 제공자 이름. 알약이 한 번 알린다
    /// (「표시와 제어」: API 제공자를 쓰는 프로필에서 처음 쓸 때). 아니면 `None`.
    pub shared_with: Option<String>,
    /// 명령 방식(`edit_selection`)의 녹음이다 — 말은 지시이고 이 선택 텍스트를 다시 쓴다. `Backspace` 로 뺄 수 없다.
    pub command: bool,
    /// 통합 처리(D-74) 녹음이다 — `shared_with` 는 릴레이 ID 이고, 맥락은 정리 때가 아니라 세션을 열 때(녹음 중) 릴레이로
    /// 간다. `Backspace` 는 결과에서 맥락을 빼지만(단계별로 처음부터) 이미 간 것은 되돌리지 못한다. 알약이 문장을 가른다.
    pub relay: bool,
}

/// 녹음 중인 발화에 조각 전사가 하나 더 붙었다. 텍스트는 싣지 않는다 — 알약이 `pill_transcript` 명령으로 읽는다
/// (이 모듈 머리말).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, Event)]
pub struct PillTranscriptChanged {
    /// 지금까지 텍스트가 붙은 조각 수.
    pub chunks: u32,
}

/// 알약에 보일 프로필(이름은 프로필 `name`, 없으면 `id`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct PillProfile {
    pub id: String,
    pub name: String,
    /// 저장된 이름이 기본 YAML 의 이름 그대로다(D-70 「기본 프로필 이름」). 그러면 화면은 화면 언어의 이름을 보인다.
    pub name_is_default: bool,
    pub color: Option<String>,
    pub icon: Option<String>,
    /// 전용 단축키로 골랐는지 앱 매칭으로 골랐는지(작은 표시로 구분한다).
    pub source: ProfilePick,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ProfilePick {
    Hotkey,
    AppMatch,
    Default,
}

/// 미리보기 패널(floating-ui.md 「미리보기 패널」). 받아쓴 글은 싣지 않는다 — 패널이 `preview_view` 명령으로 읽는다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, Event)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PreviewPanelState {
    Hidden,
    Open { utterance_id: String },
}

/// 열린 미리보기 패널의 상태(작업·결과·알림·기다리는 수)가 바뀌었다(D-61). 패널 창에만 보낸다. 받아쓴 글은 싣지 않는다 —
/// 패널이 `preview_view` 명령으로 다시 읽는다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, Event)]
pub struct PreviewPanelChanged {
    pub utterance_id: String,
}

/// 마이크 음량(16 대역, 0~1). 녹음 중과 첫 실행 안내의 음량 확인에 쓴다.
#[derive(Clone, Debug, PartialEq, Serialize, Type, Event)]
pub struct AudioLevels(pub Vec<f32>);

/// 플레이그라운드 녹음이 화면이 멈추기 전에 끝났다. `taken_over` 면 받아쓰기가 시작돼 버렸고, `level_preview` 면 음량
/// 확인이 마이크를 열어 버렸고, `limit` 이면 상한에서 저절로 멈췄다(녹음은 남아 `playground_record_stop` 이 준다).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, Event)]
pub struct PlaygroundRecordingEnded {
    pub id: String,
    /// `taken_over`·`level_preview`·`limit`.
    pub reason: String,
}

impl PlaygroundRecordingEnded {
    pub fn of(id: u64, end: crate::shell::playground_mic::MicEnd) -> Self {
        use crate::shell::playground_mic::MicEnd;
        Self {
            id: id.to_string(),
            reason: match end {
                MicEnd::TakenOver => "taken_over",
                MicEnd::Limit => "limit",
                MicEnd::LevelPreview => "level_preview",
            }
            .to_owned(),
        }
    }

    pub fn send(self, app: &tauri::AppHandle) {
        if let Err(error) = self.emit(app) {
            tracing::warn!(%error, "playground recording event not sent");
        }
    }
}

/// 사용자에게 잠깐 알릴 것. 내용(받아쓴 텍스트·창 제목)은 넣지 않는다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Notice {
    /// 붙여넣지 않고 클립보드에만 남겼다(text-insertion.md 「붙여넣을 수 없는 경우」).
    ClipboardOnly { reason: ClipboardReason },
    /// 붙여넣지도 클립보드에 남기지도 못했다. 텍스트는 기록에만 있다.
    InsertFailed,
    /// STT·오디오가 실패해 입력할 것이 없다.
    TranscriptionFailed,
    /// 받아쓴 것이 없다(무음).
    NothingHeard,
    /// 녹음을 시작할 수 없다(모델 없음, 마이크 오류 등). 준비 상태에도 남는다. 문구는 화면이 `reason` 으로 고른다 —
    /// Rust 오류 문장(「~다」체·영어)은 「~어요」체 화면 문구에 섞이므로 싣지 않고 로그에만 남긴다.
    NotReady { reason: NotReadyReason },
    /// `paste_last`·`fix_last` 에 쓸 기록이 없다.
    NoHistory,
    /// `retry_last` 로 다시 처리할 오디오가 없다(앱을 다시 켰거나 녹음 중에 취소했다). 녹음 중에 누르면 알리지 않는다.
    NoRetryAudio,
    /// 미리보기 패널이 열려 있어 녹음·`retry_last`·`paste_last` 를 하지 않았다(floating-ui.md 「포커스 처리」).
    PreviewOpen,
    /// 선택 텍스트 명령 방식(`edit_selection`, D-20)을 하지 않았다. 녹음은 기록 없이 버렸거나(시작하지 않음), 다시 쓰지
    /// 못했다(D-66).
    Command { reason: CommandReason },
    /// 통합 처리(D-74) 발화를 릴레이가 처리하지 못해 이 기기에서 단계별로 처리했다(relay.md 「폴백」). `inserted` 면 글은
    /// 이 기기의 결과로 들어갔고(이 알림만), 아니면 단계별로도 받아쓰지 못했다. 사람이 맥락을 빼서 넘어간 것(Backspace)과
    /// 취소는 알리지 않는다.
    RelayFallback {
        reason: RelayFallbackReason,
        inserted: bool,
    },
    /// 릴레이 계정의 이번 달 한도를 넘었다(D-99). 글이 들어갔으면 한도가 풀릴 때까지 한 번만 보이고, 하지 못했으면 늘 보인다.
    LimitExceeded {
        limit: LimitName,
        outcome: LimitOutcome,
        /// 다시 쓸 수 있는 때(유닉스 초). 서버가 알려 주지 않았으면 없다.
        resets_at: Option<u32>,
    },
}

/// 넘은 한도.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LimitName {
    /// 음성 시간.
    Audio,
    /// 정리 토큰.
    Tokens,
}

/// 한도를 넘은 그 받아쓰기가 어떻게 됐는가.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LimitOutcome {
    /// 릴레이 없이 처리해 글이 들어갔다.
    Inserted,
    /// 받아쓰지 못했다.
    NotTranscribed,
    /// 선택 텍스트를 다시 쓰지 못했다.
    NotRewritten,
}

/// [`Notice::RelayFallback`] 의 까닭(`stt_params_json.pipeline.outcome` 의 `fallback_<분류>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RelayFallbackReason {
    /// 시간 안에 답하지 않았다.
    Timeout,
    /// 닿지 않았거나 살아 있는 업스트림이 없다(`no_upstream`)·판이 맞지 않는다.
    Unavailable,
    /// 토큰을 받지 않았다.
    Auth,
    /// 답이 맞지 않았다.
    InvalidOutput,
}

/// [`Notice::Command`] 의 까닭.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommandReason {
    /// 선택한 텍스트가 없다(빈 선택, 접근성·복사 키로 읽지 못함).
    NoSelection,
    /// 선택 텍스트를 읽지 않는 앱이다(`context.exclude_apps`).
    Excluded,
    /// 비밀번호 칸이거나 Secure Event Input 이 켜져 있다.
    Refused,
    /// 선택 텍스트가 `context.max_chars` 를 넘는다. `chars` 는 읽은 글자 수.
    TooLong { chars: u32, max: u32 },
    /// 프로필의 LLM 이 꺼져 있다(`llm.enabled: false`, D-66). 선택 텍스트를 LLM 에 보내지 않는다.
    LlmDisabled,
    /// 체인이 모두 실패해 다시 쓴 글이 없다(D-66). 선택은 그대로다.
    RewriteFailed,
}

/// [`Notice::NotReady`] 의 까닭.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NotReadyReason {
    /// 이 STT 모델을 아직 받지 않았다.
    ModelMissing { model: String },
    /// STT 모델을 받는 중이다.
    ModelDownloading,
    /// STT 모델을 엔진에 올리는 중이다.
    ModelLoading,
    /// STT 모델을 쓸 수 없다(올리기·받기 실패, 설정 오류).
    ModelFailed,
    /// 입력 장치가 없다.
    NoMicrophone,
    /// 마이크 권한이 없다.
    MicrophoneDenied,
    /// 마이크를 열지 못했다.
    MicrophoneFailed,
    /// 음성 구간 감지(VAD)를 준비하지 못했다(Silero 모델 없음 등).
    VadFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardReason {
    FocusChanged,
    FocusUnknown,
    AccessibilityDenied,
    InputBlocked,
    PasteFailed,
    /// 명령 방식(D-20): 넣기 직전에 보니 선택 영역이 바뀌어(다른 글자, 선택 없음) 대체하지 않았다.
    SelectionChanged,
    /// 명령 방식(D-66): 선택이 편집할 수 없는 곳(접근성으로 읽음)이라 대체하지 않았다.
    NotEditable,
}

/// 발화 하나가 끝났다(입력·클립보드·취소·실패 모두). 기록 화면 새로 고침과 단축키 연습의 처리 시간 표시에 쓴다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, Event)]
pub struct DictationFinished {
    pub utterance_id: String,
    /// `utterance.status` 값(`inserted`, `insert_unconfirmed`, `clipboard_only`, `cancelled`, `failed`, `empty`).
    pub status: String,
    /// 키를 뗀 뒤 붙여넣기 키를 보내거나 클립보드에 남기기까지.
    pub latency_ms: Option<u32>,
    /// 녹음 단축키로 녹음을 어떻게 끝냈는가. 단축키 연습이 과제(누른 채, 짧게 눌러 켜고 끄기)를 가린다. 녹음 단축키로
    /// 끝내지 않았으면(`retry_last` 다시 처리, 녹음 중 취소) 없다.
    pub record_style: Option<RecordStyle>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RecordStyle {
    /// 누른 채 녹음하다 키를 떼서 끝냈다(`push_to_talk`, `hybrid` 길게).
    Held,
    /// 다시 눌러 끝냈다(`toggle`, `hybrid` 짧게, `double_tap`).
    Tapped,
}

impl RecordStyle {
    /// 단축키의 녹음 종료 명령에서. [`talkloft_platform::HotkeyCommand::held`].
    pub fn of_stop(held: bool) -> Self {
        if held { Self::Held } else { Self::Tapped }
    }
}

/// 설정 창을 이 화면으로 옮긴다(`fix_last` 의 편집 창, 트레이의 「할 일」 → 안내 단계). 경로는 [`route`] 가 만든다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, Event)]
pub struct Navigate {
    pub route: String,
}

/// 설정 창 경로. 화면(`ui/src`)의 라우터는 [`ROUTES`](route::ROUTES) 를 바인딩으로 받아 같은 값을 쓴다
/// (`settings/logic.ts` 의 `parseRoute`·탐색 막대). 여기만 고치면 둘이 함께 바뀐다.
pub mod route {
    use serde::Serialize;
    use specta::Type;

    use super::EditSource;
    use crate::readiness::OnboardingStep;

    pub const HOME: &str = "/";
    pub const HISTORY: &str = "/history";
    /// 「문제 해결」: 내용 디버그 모드 상태와 진단 정보 내보내기(트레이 「내용 디버그 모드 켜짐」이 연다).
    pub const TROUBLESHOOT: &str = "/troubleshoot";
    /// 1단계 설정 화면(config.md 「1단계 설정 화면」)의 묶음들.
    pub const SETTINGS: &str = "/settings";
    pub const DICTIONARY: &str = "/dictionary";
    /// 「플레이그라운드」(playground.md 「데스크톱 화면」, D-69).
    pub const PLAYGROUND: &str = "/playground";
    /// 「프로필」(config.md 「설정 화면: 프로필」, D-49).
    pub const PROFILES: &str = "/profiles";
    pub const API_KEYS: &str = "/keys";
    /// 「동기화」(D-71 「데스크톱에서 보이는 것」).
    pub const SYNC: &str = "/sync";
    /// 「릴레이」(D-74 「기기 쪽 설정과 화면」).
    pub const RELAY: &str = "/relay";
    /// 「가져오기·내보내기」: 가져오기, 내보내기, 변경 기록과 되돌리기.
    pub const TRANSFER: &str = "/transfer";
    /// 「통계」(stats-dashboard.md 「화면」, D-18).
    pub const STATS: &str = "/stats";
    /// 「정보」: 앱 판과 라이선스 고지(distribution.md 「라이선스 고지」).
    pub const ABOUT: &str = "/about";
    const EDIT: &str = "/edit";
    const ONBOARDING: &str = "/onboarding";

    /// 화면에 내보내는 경로들. `edit`·`onboarding` 은 뒤에 `/<ID>/<source>`·`/<단계>` 가 붙는 머리다.
    #[derive(Clone, Copy, Debug, Serialize, Type)]
    pub struct Routes {
        pub home: &'static str,
        pub history: &'static str,
        pub troubleshoot: &'static str,
        pub settings: &'static str,
        pub dictionary: &'static str,
        pub playground: &'static str,
        pub profiles: &'static str,
        pub api_keys: &'static str,
        pub sync: &'static str,
        pub relay: &'static str,
        pub transfer: &'static str,
        pub stats: &'static str,
        pub about: &'static str,
        pub edit: &'static str,
        pub onboarding: &'static str,
    }

    pub const ROUTES: Routes = Routes {
        home: HOME,
        history: HISTORY,
        troubleshoot: TROUBLESHOOT,
        settings: SETTINGS,
        dictionary: DICTIONARY,
        playground: PLAYGROUND,
        profiles: PROFILES,
        api_keys: API_KEYS,
        sync: SYNC,
        relay: RELAY,
        transfer: TRANSFER,
        stats: STATS,
        about: ABOUT,
        edit: EDIT,
        onboarding: ONBOARDING,
    };

    pub fn edit(utterance_id: &str, source: EditSource) -> String {
        let source = match source {
            EditSource::HistoryEdit => "history_edit",
            EditSource::FixLast => "fix_last",
        };
        format!("{EDIT}/{utterance_id}/{source}")
    }

    pub fn onboarding(step: OnboardingStep) -> String {
        let step = serde_json::to_value(step)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        format!("{ONBOARDING}/{step}")
    }
}

/// 준비 상태가 바뀌었다(트레이와 설정 창이 함께 본다).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, Event)]
pub struct ReadinessChanged(pub crate::readiness::Readiness);

/// 설정을 다시 읽었다. `messages` 는 오류·경고 위치(파일·줄·키 경로)와 사유다 — 설정 값이지 받아쓴 내용이 아니다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, Event)]
pub struct ConfigReloaded {
    pub applied: bool,
    pub messages: Vec<String>,
    pub source: ReloadSource,
}

/// 설정이 바뀐 출처. 설정 창은 창 밖에서 온 변경만 토스트로 알린다 — 창 안에서 쓴 것은 그 결과를 쓴 화면이 칸 옆에
/// 보인다(config.md 「설정 창의 틀」).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ReloadSource {
    /// 이 앱의 쓰기 경로(설정 화면·첫 실행 안내·가져오기·되돌리기·내용 디버그 버튼)와 API 키를 바꾼 뒤의 다시 읽기.
    Window,
    /// 다른 프로세스(CLI 등)가 설정 DB에 커밋한 것을 설정 감시가 읽었다.
    Outside,
}

/// 결과를 고친 곳(`correction.source`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum EditSource {
    HistoryEdit,
    FixLast,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 알약은 녹음 중에만 클릭을 받는다. 나머지는 아래 앱으로 통과시킨다.
    #[test]
    fn only_a_recording_pill_accepts_clicks() {
        let recording = PillState::Recording {
            utterance_id: "01JTEST".into(),
            profile: None,
            started_at_ms: 1.0,
            selection: None,
            warming: false,
            output: Some(PillOutput::Auto),
            preview_waiting: false,
            keys: PillKeys::default(),
        };
        assert!(recording.accepts_clicks());
        let processing = PillState::Processing {
            profile: None,
            stage: PillStage::Transcribing,
            stages: PROCESSING_STAGES,
        };
        let notice = PillState::Notice {
            notice: Notice::NothingHeard,
            earlier: false,
        };
        for state in [PillState::Hidden, processing, notice] {
            assert!(!state.accepts_clicks(), "{state:?}");
        }
    }

    /// D-61: 패널 내용이 바뀌었다는 알림은 발화 ID 하나뿐이다 — 받아쓴 글은 싣지 않는다(규칙 3).
    #[test]
    fn preview_panel_changed_carries_only_the_utterance_id() {
        let value = serde_json::to_value(PreviewPanelChanged {
            utterance_id: "01JTEST".into(),
        })
        .unwrap();
        assert_eq!(value, serde_json::json!({ "utterance_id": "01JTEST" }));
    }

    /// 화면은 `source` 로 토스트를 가른다(config.md 「설정 창의 틀」): 창 밖에서 온 변경만 토스트로 보인다.
    #[test]
    fn config_reloaded_says_where_the_change_came_from() {
        let value = |source| {
            serde_json::to_value(ConfigReloaded {
                applied: true,
                messages: vec![],
                source,
            })
            .unwrap()
        };
        assert_eq!(
            value(ReloadSource::Window),
            serde_json::json!({ "applied": true, "messages": [], "source": "window" })
        );
        assert_eq!(value(ReloadSource::Outside)["source"], "outside");
    }
}
