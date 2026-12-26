//! `config.yaml` 타입. 형식과 기본값은 docs/guides/design/config.md 「config.yaml」.
//!
//! 키를 생략하면 설계 예시의 값이 들어간다. 그래서 `Config::default()`는 기본 파일
//! (`defaults/config.yaml`)을 읽은 결과와 같아야 한다 — `defaults` 모듈 시험이 확인한다.
//!
//! 설정 DB의 값을 읽을 때 채우는 내장 기본값은 이것과 다르다: 제공자 정의와 `llm.chain`은 비운다
//! (`settings` 모듈의 `fill::built_in_config`, config.md 「기본 설정」).

use std::collections::BTreeMap;
use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::apps::AppSet;
use crate::diagnostic::KeyPath;
use crate::hotkey::{
    HotkeyAction, HotkeyBinding, HotkeyMode, HotkeyOrigin, PanelAction, PanelHotkey,
    RegisteredHotkey,
};
use crate::pipeline::PipelineConfig;
use crate::platform::Platform;
use crate::redact::RedactedOption;
use crate::secret::SecretRef;
use crate::version::{CURRENT_VERSION, FileKind};

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct Config {
    /// 파일 형식 버전. 파일에 적힌 값 그대로다(변환은 읽을 때 코드에서 한다).
    pub version: u32,
    pub hotkeys: HotkeysConfig,
    pub audio: AudioConfig,
    pub vad: VadConfig,
    pub stt: SttConfig,
    pub logging: LoggingConfig,
    pub updates: UpdatesConfig,
    /// 데스크톱 앱의 화면 언어(D-70). 셸과 UI 만 읽는다 — 앱은 받아쓰기 흐름에 넘기기 전에 이 칸을 떼어 낸다
    /// (`talkloft-runtime` 의 `LoadedSettings::check`).
    pub ui: UiConfig,
    pub models: ModelsConfig,
    pub llm: LlmConfig,
    pub history: HistoryConfig,
    pub context: GlobalContextConfig,
    pub stats: StatsConfig,
    /// 통합 처리(D-74). 기기 설정 몫이라 동기화하지 않는다.
    pub pipeline: PipelineConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self::for_platform(Platform::current())
    }
}

impl Config {
    /// 그 OS의 기본값. 데스크톱은 녹음 단축키 기본값만 OS마다 다르다. Android 는 전역 단축키가 없고 STT 방식이
    /// 원격뿐이고 이 기기 모델(`transcribe_cpp`) 제공자 칸이 없다(D-72 「Android 기본 설정」). 그래서 Android 에서
    /// `stt.mode` 를 지워도 `local` 로 돌아가지 않는다.
    pub fn for_platform(platform: Platform) -> Self {
        let mut stt = SttConfig::default();
        if !platform.has_local_stt() {
            stt.mode = SttMode::RemoteOnly;
            stt.providers.clear();
        }
        Self {
            version: CURRENT_VERSION,
            hotkeys: HotkeysConfig::for_platform(platform),
            audio: AudioConfig::default(),
            vad: VadConfig::default(),
            stt,
            logging: LoggingConfig::default(),
            updates: UpdatesConfig::default(),
            ui: UiConfig::default(),
            models: ModelsConfig::default(),
            llm: LlmConfig::default(),
            history: HistoryConfig::default(),
            context: GlobalContextConfig::for_platform(platform),
            stats: StatsConfig::default(),
            pipeline: PipelineConfig::default(),
        }
    }
}

/// 전역 단축키. `null`이면 그 동작에 단축키가 없다.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct HotkeysConfig {
    pub record: Option<HotkeyBinding>,
    /// 녹음 중이거나 처리 중일 때만 가로챈다.
    pub cancel: Option<HotkeyBinding>,
    /// 이번 발화만 미리보기로 바꾼다. 녹음 중에만 가로챈다.
    pub preview_once: Option<HotkeyBinding>,
    /// 녹음을 끝내고 제출한다. 녹음 중에만 가로챈다.
    pub finish_recording: Option<HotkeyBinding>,
    pub paste_last: Option<HotkeyBinding>,
    pub retry_last: Option<HotkeyBinding>,
    pub fix_last: Option<HotkeyBinding>,
    /// 선택 텍스트 명령 편집(D-20).
    pub edit_selection: Option<HotkeyBinding>,
    /// 미리보기 패널의 「전체 내용 수정」(D-92). 이 셋은 패널이 키를 가졌을 때 패널이 처리하고 전역으로 등록하지 않는다.
    pub panel_edit_all: Option<HotkeyBinding>,
    /// 미리보기 패널의 「선택영역 수정」.
    pub panel_edit_selection: Option<HotkeyBinding>,
    /// 미리보기 패널의 「다시 녹음」.
    pub panel_respeak: Option<HotkeyBinding>,
    /// 프로필 전용 단축키의 기기별 덮어쓰기(`hotkeys.profiles.<id>`). `null`이면 이 기기에서 끈다.
    pub profiles: BTreeMap<String, Option<HotkeyBinding>>,
}

impl Default for HotkeysConfig {
    fn default() -> Self {
        Self::for_platform(Platform::current())
    }
}

impl HotkeysConfig {
    /// 키가 있는 전역 단축키. 프로필 전용 단축키를 더하고 겹쳐서 진 것을 뺀, 실제로 등록할 목록은 `ConfigSet::hotkeys`.
    pub fn registered(&self) -> Vec<RegisteredHotkey> {
        let base = KeyPath::root().key("hotkeys");
        [
            (HotkeyAction::Record, "record", &self.record),
            (HotkeyAction::Cancel, "cancel", &self.cancel),
            (HotkeyAction::Preview, "preview_once", &self.preview_once),
            (
                HotkeyAction::Finish,
                "finish_recording",
                &self.finish_recording,
            ),
            (HotkeyAction::PasteLast, "paste_last", &self.paste_last),
            (HotkeyAction::RetryLast, "retry_last", &self.retry_last),
            (HotkeyAction::FixLast, "fix_last", &self.fix_last),
            (
                HotkeyAction::EditSelection,
                "edit_selection",
                &self.edit_selection,
            ),
        ]
        .into_iter()
        .filter_map(|(action, name, binding)| {
            let origin = HotkeyOrigin {
                file: FileKind::Config,
                path: base.key(name),
            };
            RegisteredHotkey::from_binding(action, binding.as_ref(), origin)
        })
        .collect()
    }

    /// 키가 있는 패널 단축키. 겹쳐서 진 것을 뺀, 실제로 쓸 목록은 `ConfigSet::panel_hotkeys`.
    pub(crate) fn panel(&self) -> Vec<PanelHotkey> {
        PanelAction::ALL
            .into_iter()
            .filter_map(|action| {
                let binding = match action {
                    PanelAction::EditAll => &self.panel_edit_all,
                    PanelAction::EditSelection => &self.panel_edit_selection,
                    PanelAction::Respeak => &self.panel_respeak,
                };
                let keys = binding.as_ref()?.keys.clone()?;
                Some(PanelHotkey { action, keys })
            })
            .collect()
    }

    /// 그 OS의 단축키 기본값. Android 는 전역 단축키도 미리보기 에디터도 없어 모두 비었다(D-72 「저장소」, D-92).
    pub fn for_platform(platform: Platform) -> Self {
        if !platform.has_global_hotkeys() {
            return Self {
                record: None,
                cancel: None,
                preview_once: None,
                finish_recording: None,
                paste_last: None,
                retry_last: None,
                fix_last: None,
                edit_selection: None,
                panel_edit_all: None,
                panel_edit_selection: None,
                panel_respeak: None,
                profiles: BTreeMap::new(),
            };
        }
        let panel = |key: &str| {
            let primary = platform.primary_modifier();
            Some(HotkeyBinding::new(
                format!("{primary}+{key}"),
                HotkeyMode::Hybrid,
            ))
        };
        Self {
            record: Some(HotkeyBinding::new(
                platform.default_record_keys(),
                HotkeyMode::Hybrid,
            )),
            cancel: Some(HotkeyBinding::new("escape", HotkeyMode::Hybrid)),
            preview_once: Some(HotkeyBinding::new("tab", HotkeyMode::Hybrid)),
            finish_recording: Some(HotkeyBinding::new("enter", HotkeyMode::Hybrid)),
            paste_last: None,
            retry_last: None,
            fix_last: None,
            edit_selection: None,
            panel_edit_all: panel("k"),
            panel_edit_selection: panel("j"),
            panel_respeak: panel("r"),
            profiles: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct AudioConfig {
    /// 장치 이름 또는 `default`.
    pub input_device: String,
    /// 녹음하는 동안 재생 중인 미디어를 어떻게 할지(D-89). macOS 데스크톱 앱만 따른다.
    pub media_during_recording: MediaDuringRecording,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MediaDuringRecording {
    /// 그대로 둔다.
    #[default]
    Keep,
    /// 일시 정지하고, 우리가 멈춘 것만 녹음이 끝나면 다시 튼다.
    Pause,
    /// 기본 출력 장치의 볼륨을 낮추고 녹음이 끝나면 되돌린다.
    LowerVolume,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            input_device: "default".into(),
            media_during_recording: MediaDuringRecording::Keep,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VadBackend {
    #[default]
    Silero,
    Earshot,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct VadConfig {
    pub backend: VadBackend,
    /// 이 길이 이상 쉬면 조각을 자른다(D-13).
    pub pause_ms: u32,
    /// 쉼 없이 이 길이를 넘으면 가장 조용한 지점에서 자른다.
    pub max_chunk_ms: u32,
}

impl Default for VadConfig {
    fn default() -> Self {
        Self {
            backend: VadBackend::Silero,
            pause_ms: 400,
            max_chunk_ms: 12_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct SttConfig {
    /// 프로필이 지정하지 않을 때 쓰는 이 기기 모델(`transcribe_cpp`) 제공자 ID.
    pub default: String,
    /// 원격 STT를 쓰는 방식(D-55). 프로필 `stt.mode`가 덮어쓴다.
    pub mode: SttMode,
    /// 원격 종류 STT 제공자(`openai_compatible`·`deepgram`·`elevenlabs`) ID. 기기 방식이 원격을 쓰거나, 원격을 쓰는
    /// 프로필이 자기 `stt.remote` 를 두지 않으면 필수(D-55·D-73).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    /// STT 요청의 언어. 생략하면 그 발화의 주 언어 팩 `stt.language`(D-76), `null`이면 자동 감지.
    /// (코드에서는 생략이 `None`, `null`이 `Some(None)`이다. 프로필 `stt.language` 와 같은 꼴.)
    #[serde(
        deserialize_with = "crate::profiles::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub language: Option<Option<String>>,
    /// dictionary.yaml의 vocabulary를 STT에 전달한다. 받지 않는 모델(Whisper, D-39)에는 체인이 넘기지 않는다.
    pub use_vocabulary: bool,
    /// 다른 모델을 쓴 뒤 이 시간 동안 안 쓰면 기본 모델로 되돌린다.
    pub idle_unload_s: u32,
    pub providers: BTreeMap<String, SttProviderConfig>,
}

impl Default for SttConfig {
    fn default() -> Self {
        let mut providers = BTreeMap::new();
        providers.insert(
            "local".into(),
            SttProviderConfig {
                model: Some("qwen3-asr-1.7b".into()),
                quant: Some("q8_0".into()),
                device: Some(SttDevice::Auto),
                ..SttProviderConfig::transcribe_cpp()
            },
        );
        providers.insert(
            "local-whisper".into(),
            SttProviderConfig {
                model: Some("whisper-large-v3-turbo".into()),
                quant: Some("q8_0".into()),
                ..SttProviderConfig::transcribe_cpp()
            },
        );
        Self {
            default: "local".into(),
            mode: SttMode::Local,
            remote: None,
            language: None,
            use_vocabulary: true,
            idle_unload_s: 120,
            providers,
        }
    }
}

/// STT 경로 이름에서 원격 칸과 이 기기 칸을 잇는 글자(`remote>local`, D-55).
pub const STT_ROUTE_SEPARATOR: char = '>';

impl SttConfig {
    /// 방식 `mode`와 이 기기 모델 `local`로 만든 STT 경로 이름(providers.md 「STT 방식과 체인」).
    /// `local`이면 이 기기 모델 ID 그대로, `remote_first`면 `<원격 ID>><이 기기 모델 ID>`, `remote_only`면 원격 ID다.
    /// 원격 방식인데 `stt.remote`가 없으면(설정 검증이 거부한다) 이 기기 모델 ID다.
    pub fn route_name(&self, mode: SttMode, local: &str) -> String {
        self.route_name_with(mode, self.remote.as_deref(), local)
    }

    /// [`Self::route_name`] 과 같고 원격 ID 를 따로 받는다. 프로필 `stt.remote`(D-73)는 그 자리에 들어간다 — 생략이면
    /// 부르는 쪽이 기기 `stt.remote` 를 넘긴다.
    pub fn route_name_with(&self, mode: SttMode, remote: Option<&str>, local: &str) -> String {
        match (mode, remote) {
            (SttMode::RemoteFirst, Some(remote)) => {
                format!("{remote}{STT_ROUTE_SEPARATOR}{local}")
            }
            (SttMode::RemoteOnly, Some(remote)) => remote.to_owned(),
            _ => local.to_owned(),
        }
    }
}

/// 발화의 STT 체인을 정하는 방식(D-55, providers.md 「STT 방식과 체인」).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SttMode {
    /// `[이 기기 모델]`.
    #[default]
    Local,
    /// `[stt.remote, 이 기기 모델]`.
    RemoteFirst,
    /// `[stt.remote]`.
    RemoteOnly,
}

impl SttMode {
    pub const ALL: [Self; 3] = [Self::Local, Self::RemoteFirst, Self::RemoteOnly];

    /// 원격 STT 제공자를 쓰는가.
    pub fn uses_remote(self) -> bool {
        !matches!(self, Self::Local)
    }

    /// 설정에 쓰는 값.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::RemoteFirst => "remote_first",
            Self::RemoteOnly => "remote_only",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SttProviderType {
    /// 이 기기 모델(transcribe.cpp).
    TranscribeCpp,
    /// OpenAI 전사 API 형식의 원격 서버(D-55).
    OpenaiCompatible,
    /// 클라우드 STT: Deepgram Nova-3(D-73).
    Deepgram,
    /// 클라우드 STT: ElevenLabs Scribe(D-73).
    Elevenlabs,
}

/// `deepgram` 의 `base_url`·`model` 을 생략하면 쓰는 값(D-73).
pub const DEEPGRAM_BASE_URL: &str = "https://api.deepgram.com/v1";
pub const DEEPGRAM_MODEL: &str = "nova-3";
/// `elevenlabs` 의 `base_url`·`model` 을 생략하면 쓰는 값(D-73).
pub const ELEVENLABS_BASE_URL: &str = "https://api.elevenlabs.io/v1";
pub const ELEVENLABS_MODEL: &str = "scribe_v2";

impl SttProviderType {
    /// `base_url` 을 생략하면 쓰는 주소. 클라우드만 있다.
    pub fn default_base_url(self) -> Option<&'static str> {
        match self {
            Self::Deepgram => Some(DEEPGRAM_BASE_URL),
            Self::Elevenlabs => Some(ELEVENLABS_BASE_URL),
            Self::TranscribeCpp | Self::OpenaiCompatible => None,
        }
    }

    /// `model` 을 생략하면 쓰는 모델. 클라우드만 있다.
    pub fn default_model(self) -> Option<&'static str> {
        match self {
            Self::Deepgram => Some(DEEPGRAM_MODEL),
            Self::Elevenlabs => Some(ELEVENLABS_MODEL),
            Self::TranscribeCpp | Self::OpenaiCompatible => None,
        }
    }

    pub const ALL: [Self; 4] = [
        Self::TranscribeCpp,
        Self::OpenaiCompatible,
        Self::Deepgram,
        Self::Elevenlabs,
    ];

    /// 이 기기가 아닌 종류(「원격 종류」, D-73): `openai_compatible`·`deepgram`·`elevenlabs`. `stt.remote`·프로필
    /// `stt.remote`·경로 이름의 `>` 앞은 이 종류여야 한다.
    pub fn is_remote(self) -> bool {
        !matches!(self, Self::TranscribeCpp)
    }

    /// 클라우드 회사의 API(D-73). `api_key` 가 필수이고 `base_url`·`model` 은 생략하면 그 회사의 기본값이다.
    pub fn is_cloud(self) -> bool {
        matches!(self, Self::Deepgram | Self::Elevenlabs)
    }

    /// 설정에 쓰는 값.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TranscribeCpp => "transcribe_cpp",
            Self::OpenaiCompatible => "openai_compatible",
            Self::Deepgram => "deepgram",
            Self::Elevenlabs => "elevenlabs",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SttDevice {
    #[default]
    Auto,
    Gpu,
    Cpu,
}

/// STT 제공자. 종류마다 쓰는 필드가 다르다(config.md 「config.yaml」 규칙):
/// `transcribe_cpp`는 `model`(카탈로그 ID)과 `model_path`(카탈로그 밖 모델, D-22) 중 하나와 `quant`·`device`,
/// `openai_compatible`(D-55)은 `base_url`·`model`(서버의 모델 이름)과 `api_key`·`vocabulary`,
/// `deepgram`·`elevenlabs`(D-73)는 `api_key`(필수)와 `model`·`base_url`·`language`·`vocabulary`, `elevenlabs` 만
/// `zero_retention`.
#[derive(Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct SttProviderConfig {
    #[serde(rename = "type")]
    pub kind: SttProviderType,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub model_path: Option<String>,
    #[serde(default)]
    pub quant: Option<String>,
    /// `transcribe_cpp` 전용. 생략하면 `auto`([`Self::device`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<SttDevice>,
    /// 조각 하나의 전사 시간 제한. 넘기면 체인의 다음 칸으로 간다. 없으면 runtime 의 종류별 기본값.
    #[serde(default)]
    pub timeout_ms: Option<u32>,
    /// 원격 종류 전용. 버전 경로까지(`http://host:8080/v1`). `openai_compatible` 은 필수, 클라우드는 생략하면 그 회사의
    /// 기본 주소(D-73).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    /// 원격 종류 전용. `openai_compatible` 은 선택(없으면 `Authorization`을 싣지 않는다), 클라우드는 필수(D-73).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<SecretRef>,
    /// 원격 종류 전용. 사전 용어를 싣는가(`prompt`, 클라우드는 용어 힌트 목록). 생략하면 거짓([`Self::sends_vocabulary`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vocabulary: Option<bool>,
    /// 클라우드 전용(D-73). 요청의 언어 대신 이 제공자에 보낼 값(예: Deepgram `multi`). 생략하면 요청의 언어.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// `elevenlabs` 전용(D-73). 무보존 모드(`enable_logging=false`, 기업 요금제만). 생략하면 거짓.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zero_retention: Option<bool>,
}

impl SttProviderConfig {
    /// 필드를 비운 `transcribe_cpp` 제공자. 채울 칸만 덮어쓰는 바탕이다.
    pub fn transcribe_cpp() -> Self {
        Self {
            kind: SttProviderType::TranscribeCpp,
            model: None,
            model_path: None,
            quant: None,
            device: None,
            timeout_ms: None,
            base_url: None,
            api_key: None,
            vocabulary: None,
            language: None,
            zero_retention: None,
        }
    }

    /// `openai_compatible` 제공자.
    pub fn openai_compatible(base_url: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            kind: SttProviderType::OpenaiCompatible,
            model: Some(model.into()),
            base_url: Some(base_url.into()),
            ..Self::transcribe_cpp()
        }
    }

    /// 클라우드 제공자(`deepgram`·`elevenlabs`, D-73). 모델·주소는 생략(그 회사의 기본값)이다.
    pub fn cloud(kind: SttProviderType, api_key: SecretRef) -> Self {
        Self {
            kind,
            api_key: Some(api_key),
            ..Self::transcribe_cpp()
        }
    }

    /// `elevenlabs` 의 무보존 모드. 생략하면 거짓(D-73).
    pub fn zero_retention(&self) -> bool {
        self.zero_retention.unwrap_or(false)
    }

    /// 엔진에 넘길 장치. 생략하면 `auto`.
    pub fn device(&self) -> SttDevice {
        self.device.unwrap_or_default()
    }

    /// 원격 제공자가 사전 용어를 `prompt`에 싣는가. 생략하면 거짓(D-55): Whisper 계열 서버에서 용어가 짧은 한국어
    /// 발화를 영어로 깨뜨렸다(D-39와 같은 해). 용어를 받는 서버면 그 제공자에 `vocabulary: true`.
    pub fn sends_vocabulary(&self) -> bool {
        self.vocabulary.unwrap_or(false)
    }
}

// `model_path` 는 사용자 이름이 들 수 있는 파일 경로라 가린다(`redact.rs` 머리의 경로 규칙). `base_url` 은
// userinfo·쿼리에 키를 넣는 서버가 있어 가린다(원격 STT 제공자 로그에 주소를 남기지 않는다, providers.md).
impl fmt::Debug for SttProviderConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            kind,
            model,
            model_path,
            quant,
            device,
            timeout_ms,
            base_url,
            api_key,
            vocabulary,
            language,
            zero_retention,
        } = self;
        f.debug_struct("SttProviderConfig")
            .field("kind", kind)
            .field("model", model)
            .field("model_path", &RedactedOption(model_path.as_deref()))
            .field("quant", quant)
            .field("device", device)
            .field("timeout_ms", timeout_ms)
            .field("base_url", &RedactedOption(base_url.as_deref()))
            .field("api_key", api_key)
            .field("vocabulary", vocabulary)
            .field("language", language)
            .field("zero_retention", zero_retention)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Error,
    Warn,
    #[default]
    Info,
    Debug,
    Trace,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct LoggingConfig {
    pub level: LogLevel,
    pub retention_days: u32,
    pub max_total_mb: u32,
    /// 내용 디버그 모드가 끝나는 시각. 설정 창이 넣는다(D-24).
    pub content_debug_until: Option<String>,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            level: LogLevel::Info,
            retention_days: 7,
            max_total_mb: 50,
            content_debug_until: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct UpdatesConfig {
    /// 첫 실행 안내에서 사용자가 정한다(D-25).
    pub auto_check: bool,
    /// 어느 버전까지 받을지. 기기 설정이라 동기화하지 않는다.
    pub channel: UpdateChannel,
}

/// 업데이트 채널(distribution.md 「업데이트 채널」).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UpdateChannel {
    /// 정식 버전만.
    #[default]
    Stable,
    /// 시험 버전(`X.Y.Z-preview.N`)과 정식 버전 가운데 가장 높은 것.
    Preview,
}

/// 모르는 값은 오류가 아니라 `stable` 이다. 고른 적 없는 사람에게 시험 버전이 가지 않고, 뒤에 채널이 늘어도 이 버전이 설정을
/// 읽지 못하게 되지 않는다.
impl<'de> Deserialize<'de> for UpdateChannel {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(match value.as_str() {
            Some("preview") => Self::Preview,
            _ => Self::Stable,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct ModelsConfig {
    /// Hugging Face 실패 시 시도할 주소(D-22).
    pub mirrors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct LlmConfig {
    /// 앞에서부터 시도한다. 끝에 `raw`가 자동으로 붙으므로 적지 않는다.
    pub chain: Vec<String>,
    /// 제공자별 타임아웃 기본값.
    pub timeout_ms: u32,
    /// 키를 뗀 뒤부터 잰 발화 전체 예산.
    pub budget_ms: u32,
    /// 미리보기 패널에서 지시로 고칠 때(D-92)의 제공자 하나 타임아웃. 제공자별 `timeout_ms` 를 쓰지 않는다 — 그것은 바로
    /// 입력의 지연 목표에서 나온 값이라 긴 글을 다시 쓰기에 짧다.
    pub edit_timeout_ms: u32,
    /// 지시로 고치는 수정 하나 전체의 예산.
    pub edit_budget_ms: u32,
    pub providers: BTreeMap<String, LlmProviderConfig>,
}

/// `llm.edit_timeout_ms`·`llm.edit_budget_ms` 의 최댓값.
pub const MAX_EDIT_TIMEOUT_MS: u32 = 120_000;

impl Default for LlmConfig {
    fn default() -> Self {
        let mut providers = BTreeMap::new();
        providers.insert(
            "local".into(),
            LlmProviderConfig {
                kind: LlmProviderType::OpenaiCompatible,
                base_url: Some("http://localhost:11434/v1".into()),
                model: "gemma4:e4b".into(),
                api_key: None,
                timeout_ms: None,
                effort: None,
                reasoning_effort: Some(ReasoningEffort::None),
            },
        );
        providers.insert(
            "anthropic-fast".into(),
            LlmProviderConfig {
                kind: LlmProviderType::Anthropic,
                base_url: None,
                model: "claude-haiku-5-5".into(),
                api_key: Some(SecretRef::Keychain("anthropic".into())),
                timeout_ms: Some(2000),
                effort: Some(AnthropicEffort::Low),
                reasoning_effort: None,
            },
        );
        providers.insert(
            "openai-fast".into(),
            LlmProviderConfig {
                kind: LlmProviderType::OpenaiCompatible,
                base_url: Some("https://api.openai.com/v1".into()),
                model: PLACEHOLDER_FAST_MODEL.into(),
                api_key: Some(SecretRef::Keychain("openai".into())),
                timeout_ms: None,
                effort: None,
                reasoning_effort: None,
            },
        );
        Self {
            chain: vec!["anthropic-fast".into(), "local".into()],
            timeout_ms: 2000,
            budget_ms: 3500,
            edit_timeout_ms: 15_000,
            edit_budget_ms: 30_000,
            providers,
        }
    }
}

/// `openai-fast` 예시의 모델 이름 자리표시자. OpenAI 모델은 재지 않았고, 잰 뒤 새 결정으로 정한다(D-07).
pub const PLACEHOLDER_FAST_MODEL: &str = "<빠른 소형 등급 모델>";

/// 체인 끝에 자동으로 붙는 원문 폴백의 이름. 제공자 ID로 쓸 수 없다.
pub const RAW_PROVIDER: &str = "raw";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LlmProviderType {
    /// OpenAI, Gemini, OpenRouter, Ollama 등 OpenAI 호환 API.
    OpenaiCompatible,
    Anthropic,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct LlmProviderConfig {
    #[serde(rename = "type")]
    pub kind: LlmProviderType,
    /// `openai_compatible`이면 필수.
    #[serde(default)]
    pub base_url: Option<String>,
    pub model: String,
    #[serde(default)]
    pub api_key: Option<SecretRef>,
    /// 없으면 `llm.timeout_ms`.
    #[serde(default)]
    pub timeout_ms: Option<u32>,
    /// `anthropic` 전용. 요청의 `output_config.effort`. 생략하면 보내지 않는다(모델 기본값).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<AnthropicEffort>,
    /// `openai_compatible` 전용. 요청의 `reasoning_effort`. 생략하면 보내지 않는다 — 받지 않는 서버가 400 을 낸다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<ReasoningEffort>,
}

/// Anthropic Messages API `output_config.effort` 의 값. 받는 값은 모델마다 다르다(Haiku 4.5 는 이 필드를
/// 받지 않고, Opus·Sonnet 4.6 에는 `xhigh` 가 없다). 모델은 설정 검증이 알 수 없어 API 가 거부하게 둔다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AnthropicEffort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl AnthropicEffort {
    pub const ALL: [Self; 5] = [Self::Low, Self::Medium, Self::High, Self::Xhigh, Self::Max];

    /// 요청 본문에 그대로 싣는 값.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        }
    }
}

/// OpenAI 호환 API `reasoning_effort` 의 값(OpenAI 추론 안내의 전체 집합). 서버·모델마다 받는 부분집합이
/// 다르다 — 예를 들어 Gemini 호환 API 는 모델에 따라 `minimal` 을 거부하고, 추론을 끄는 값은 `none` 이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningEffort {
    None,
    Minimal,
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl ReasoningEffort {
    pub const ALL: [Self; 7] = [
        Self::None,
        Self::Minimal,
        Self::Low,
        Self::Medium,
        Self::High,
        Self::Xhigh,
        Self::Max,
    ];

    /// 요청 본문에 그대로 싣는 값.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Minimal => "minimal",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        }
    }
}

/// 데스크톱 앱 화면(D-70). 기기마다 OS 언어가 다를 수 있어 기기 설정이다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct UiConfig {
    pub language: UiLanguage,
}

/// 화면 언어. `system` 은 OS 의 선호 언어에서 고른다(둘 다 없으면 영어, D-70 「언어 고르기」).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UiLanguage {
    #[default]
    System,
    Ko,
    En,
}

impl UiLanguage {
    pub const ALL: [Self; 3] = [Self::System, Self::Ko, Self::En];

    /// 설정에 쓰는 값.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Ko => "ko",
            Self::En => "en",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct HistoryConfig {
    pub enabled: bool,
    /// `null`이면 지우지 않는다.
    pub retention_days: Option<u32>,
    /// 디버그용. 켜면 data/audio/에 WAV를 저장한다(구현 안내 규칙 4의 예외).
    pub keep_audio: bool,
    /// 선택 텍스트를 기록에 저장한다(D-20). `false`면 길이·해시만.
    pub store_context: bool,
    pub keep_recent_audio: KeepRecentAudio,
}

impl Default for HistoryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            retention_days: None,
            keep_audio: false,
            store_context: true,
            keep_recent_audio: KeepRecentAudio::default(),
        }
    }
}

/// 플레이그라운드에서 STT부터 다시 돌리기용 최근 오디오 보관(D-17). 기본 꺼짐.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct KeepRecentAudio {
    pub enabled: bool,
    pub count: u32,
    pub hours: u32,
}

impl Default for KeepRecentAudio {
    fn default() -> Self {
        Self {
            enabled: false,
            count: 20,
            hours: 24,
        }
    }
}

/// 선택 텍스트를 읽지 않을 앱. 모든 프로필 공통(D-20).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct GlobalContextConfig {
    pub exclude_apps: AppSet,
}

impl Default for GlobalContextConfig {
    fn default() -> Self {
        Self::for_platform(Platform::current())
    }
}

impl GlobalContextConfig {
    /// 비밀번호 관리자. 데스크톱은 데스크톱 두 목록, Android 는 패키지 목록만 갖는다(D-75 「제외 앱」) — 기기 설정이라
    /// 동기화되지 않으므로 다른 OS 의 목록을 들고 있을 까닭이 없다.
    pub fn for_platform(platform: Platform) -> Self {
        let exclude_apps = if platform == Platform::Android {
            AppSet {
                android_package: [
                    "com.x8bit.bitwarden",
                    "com.onepassword.android",
                    "com.kunzisoft.keepass.free",
                    "com.kunzisoft.keepass.libre",
                ]
                .map(String::from)
                .to_vec(),
                ..AppSet::default()
            }
        } else {
            AppSet {
                macos_bundle: vec![
                    "com.1password.1password".into(),
                    "com.apple.keychainaccess".into(),
                ],
                windows_exe: vec!["1Password.exe".into(), "KeePassXC.exe".into()],
                android_package: Vec::new(),
            }
        };
        Self { exclude_apps }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct StatsConfig {
    /// 내 타이핑 속도(분당 글자 수). 절약 시간 계산용(D-18).
    pub typing_cpm: u32,
    /// LLM 제공자 ID별 토큰 단가. 없으면 비용 대신 토큰만 표시한다.
    pub prices: BTreeMap<String, Price>,
}

impl Default for StatsConfig {
    fn default() -> Self {
        Self {
            typing_cpm: 300,
            prices: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct Price {
    pub input_per_mtok: f64,
    pub output_per_mtok: f64,
    #[serde(default)]
    pub currency: Option<String>,
}
