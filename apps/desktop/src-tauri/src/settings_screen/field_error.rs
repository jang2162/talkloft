//! 칸 거절의 코드(D-70 「백엔드는 문장 대신 구조를 넘긴다」). 화면에서 직접 고칠 수 있는 칸의 거절 — 설정 화면
//! (`change_for`·`profiles::profile_change`·`stt::speech_change`)과 설정 도우미(`onboarding::picks`) — 만 코드를
//! 단다. 화면은 코드로 그 언어의 문장을 고르고(`settings/screen.ts` 의 `fieldErrorMessage`), 코드가 없는 거절(설정
//! 검증 진단, 쓰기 경로의 `EditError`)은 `message` 를 그대로 보인다.
//!
//! [`FieldErrorCode::message`] 는 코드를 달기 전의 한국어 문장 그대로다. 로그·시험·코드를 모르는 화면이 이 문장을 쓰고,
//! UI 의 한국어 사전(`i18n/ko/fieldErrors.ts`)도 같은 문장이다.

use serde::Serialize;
use specta::Type;
use talkloft_config::hotkey;
use talkloft_platform::hotkey::KeysError;

use super::YieldView;
use crate::model_setup::ModelProblem;

/// 칸 거절 하나의 까닭. 값(모르는 값, `id`, 모델 이름)은 사용자가 적었거나 고른 것이다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FieldErrorCode {
    /// 단축키 표기가 비었다(`KeysError::Empty`).
    KeysEmpty,
    /// `+` 로 나눈 표기에 빈 칸이 있다(`KeysError::EmptyPart`).
    KeysEmptyPart,
    /// `fn` 은 macOS 에서만 쓴다(`KeysError::FnUnsupported`).
    KeysFnUnsupported,
    /// handy-keys 가 읽지 못하는 표기(`KeysError::Unknown`).
    KeysUnknown {
        notation: String,
    },
    /// 늘 등록되는 단축키에 수정 키 없는 입력 키(D-36).
    TypingKey,
    /// 늘 등록되는 단축키에 수정 키 없는 마우스 왼쪽·오른쪽 단추(D-36).
    MouseButton,
    /// 패널 단축키에 패널이 알아볼 수 없는 키(수정 키만, `fn`, 마우스 단추, D-92).
    PanelKeyUnreadable,
    /// 패널 단축키에 수정 키 없는 입력 키.
    PanelTypingKey,
    /// 패널 단축키에 미리보기 에디터가 쓰는 키.
    PanelEditorKey,
    /// 녹음 중에만 쓰는 두 단축키(`preview_once`·`finish_recording`)나 패널 단축키와 새로 겹치는 키. `by` 는 그 키를 이미 쓰는 쪽이다.
    HotkeyTaken {
        by: YieldView,
    },
    /// 녹음·프로필 단축키 방식이 `HotkeyMode` 의 값이 아니다.
    UnknownHotkeyMode {
        value: String,
    },
    /// 프로필 출력 칸(`output.mode`·`on_focus_change`·`restore`)의 값이 그 열거형의 값이 아니다.
    UnknownValue {
        value: String,
    },
    InputDeviceEmpty,
    /// 카탈로그에 없는 모델(`ModelProblem::UnknownModel`).
    UnknownModel {
        model: String,
    },
    /// 그 모델에 없는 양자화(`ModelProblem::UnknownQuant`).
    UnknownQuant {
        model: String,
        quant: String,
    },
    /// 화면의 받아쓰기 언어 칸에 `ko`·`en` 밖의 값.
    LanguageNotPickable {
        value: String,
    },
    TermEmpty,
    /// 치환 규칙의 찾을 말(`match`)이 비었다.
    MatchEmpty,
    ModelEmpty,
    UrlEmpty,
    /// `http(s)` 와 호스트가 있는 주소가 아니다(`talkloft_llm::BuildError::InvalidBaseUrl`).
    UrlInvalid,
    TypingCpmZero,
    UnknownUiLanguage {
        value: String,
    },
    /// GGUF 파일 고르기가 절대 경로가 아닌 것을 받았다.
    PathNotAbsolute,
    /// 원격 STT 칸(주소·모델·키)·「원격」 방식을 원격 서버 없이 저장하려 했다(기본 설정 「음성 인식」).
    NoRemoteServer,
    /// 프로필의 「원격」 방식을 원격 서버 없이 저장하려 했다(프로필 화면은 기본 설정을 가리킨다).
    ProfileNoRemoteServer,
    /// 프로필 원격 서버 칸에 원격 종류(`openai_compatible`·`deepgram`·`elevenlabs`) STT 제공자가 아닌 ID(D-73).
    NotRemoteProvider {
        id: String,
    },
    NameEmpty,
    IdEmpty,
    /// 같은 `id` 의 프로필이나 남은 이 기기 단축키 덮어쓰기와 겹친다(대소문자 무시).
    IdTaken {
        id: String,
    },
    CopySourceMissing,
    ProfileMissing {
        id: String,
    },
    /// 설정 도우미를 연 뒤 다른 곳에서 지운 프로필을 고치려 했다.
    ProfileGone,
    BundleEmpty,
    AppExists,
    TitlePatternEmpty,
    TitlePatternExists,
    PasteKeysEmpty,
    /// 받아쓰기 언어 칸에 이 기기에 없는 언어 팩(D-76).
    PackNotHere {
        id: String,
    },
    /// 섞어 쓰는 언어가 주 언어 팩의 혼용 칸에 없다.
    MixedNotInPack {
        value: String,
    },
    /// 섞어 쓰는 언어는 2개까지다(`packs::MAX_MIXED`).
    TooManyMixed,
    /// 「팩에서」 묶음의 항목이 지금 팩에 없다(그사이 팩이 바뀌었다).
    PackItemGone,
    /// 통합 처리·「릴레이 주소 쓰기」를 쓰는 릴레이(`pipeline.relay`) 없이 저장하려 했다(D-74).
    NoRelay,
    /// 릴레이 ID 가 꼴 밖이다(config `relay_id_problem`). 가져오기로 들어온 ID 로 다시 연결할 때 난다.
    RelayId,
    /// 가져오기 등으로 **새로** 들어오는 릴레이 ID 가 꼴 밖이라 쓰기 경로가 거절했다(host `new_relay_id_problems`).
    /// `id` 는 그 ID(키 `pipeline.relays.<id>`). 사람이 할 일은 파일에서 ID 를 꼴 안으로 바꿔 다시 가져오는 것이다.
    NewRelayId {
        id: String,
    },
    /// 연결 링크가 `talkloft-relay:` 로 시작하지 않는다.
    RelayUriScheme,
    /// 연결 링크의 판 번호를 읽지 못했다.
    RelayUriVersion,
    /// 연결 링크가 이 앱보다 새 판이다.
    RelayUriNewer,
    /// 연결 링크의 토큰 꼴이 아니다.
    RelayUriToken,
    /// 연결 링크의 주소가 `http(s)` 가 아니거나 호스트가 없거나 userinfo 가 있다.
    RelayUriAddress,
    /// `http` 릴레이 주소가 루프백·사설망이 아니다(config `relay_url_problem`, 설정 검증과 같은 규칙).
    RelayAddress,
}

impl FieldErrorCode {
    /// 코드를 달기 전의 문장(합니다체). 다른 크레이트가 문장을 가진 까닭은 그 크레이트의 `Display` 를 그대로 쓴다.
    pub fn message(&self) -> String {
        match self {
            Self::KeysEmpty => KeysError::Empty.to_string(),
            Self::KeysEmptyPart => KeysError::EmptyPart.to_string(),
            Self::KeysFnUnsupported => KeysError::FnUnsupported.to_string(),
            Self::KeysUnknown { notation } => KeysError::Unknown(notation.clone()).to_string(),
            Self::TypingKey => talkloft_config::hotkey::TYPING_KEY_REFUSAL.to_owned(),
            Self::MouseButton => talkloft_config::hotkey::MOUSE_BUTTON_REFUSAL.to_owned(),
            Self::PanelKeyUnreadable => hotkey::PANEL_UNREADABLE_KEY_REFUSAL.to_owned(),
            Self::PanelTypingKey => hotkey::PANEL_TYPING_KEY_REFUSAL.to_owned(),
            Self::PanelEditorKey => hotkey::PANEL_EDITOR_KEY_REFUSAL.to_owned(),
            Self::HotkeyTaken { by } => match by {
                YieldView::Hotkey { name } => {
                    format!("`hotkeys.{}`에서 이미 사용하는 키입니다", name.key())
                }
                YieldView::Profile { id } => format!("프로필 `{id}`에서 이미 사용하는 키입니다"),
                YieldView::DropSelection => format!(
                    "녹음 중 선택 텍스트를 제외하는 고정 키 `{}`입니다",
                    talkloft_config::DROP_SELECTION_KEYS
                ),
            },
            Self::UnknownHotkeyMode { value } => format!("알 수 없는 방식입니다: `{value}`"),
            Self::UnknownValue { value } => format!("알 수 없는 값입니다: `{value}`"),
            Self::InputDeviceEmpty => "장치 이름을 입력하세요".to_owned(),
            Self::UnknownModel { model } => ModelProblem::UnknownModel {
                model: model.clone(),
            }
            .to_string(),
            Self::UnknownQuant { model, quant } => ModelProblem::UnknownQuant {
                model: model.clone(),
                quant: quant.clone(),
            }
            .to_string(),
            Self::LanguageNotPickable { value } => format!("화면에서 선택할 수 없는 언어입니다: `{value}`"),
            Self::TermEmpty => "용어를 입력하세요".to_owned(),
            Self::MatchEmpty => "찾을 말을 입력하세요".to_owned(),
            Self::ModelEmpty => "모델 이름을 입력하세요".to_owned(),
            Self::UrlEmpty => "주소를 입력하세요".to_owned(),
            Self::UrlInvalid => talkloft_llm::BuildError::InvalidBaseUrl.to_string(),
            Self::TypingCpmZero => "타이핑 속도는 1 이상이어야 합니다".to_owned(),
            Self::UnknownUiLanguage { value } => format!("알 수 없는 화면 언어입니다: `{value}`"),
            Self::PathNotAbsolute => "절대 경로만 사용할 수 있습니다".to_owned(),
            Self::PackNotHere { id } => format!("이 기기에 없는 언어 팩입니다: `{id}`"),
            Self::MixedNotInPack { value } => {
                format!("언어 팩에서 지원하지 않는 섞어 쓰는 언어입니다: `{value}`")
            }
            Self::TooManyMixed => format!(
                "섞어 쓰는 언어는 {}개까지 선택할 수 있습니다",
                talkloft_config::packs::MAX_MIXED
            ),
            Self::PackItemGone => "팩에 없는 항목입니다. 팩이 변경되었을 수 있습니다".to_owned(),
            Self::NoRelay => "릴레이를 먼저 연결하세요".to_owned(),
            Self::RelayId => talkloft_config::pipeline::relay_id_problem("")
                .unwrap_or_default()
                .to_owned(),
            Self::NewRelayId { id } => talkloft_runtime::settings::new_relay_id_message(id),
            Self::RelayUriScheme => "연결 링크는 `talkloft-relay:`로 시작해야 합니다".to_owned(),
            Self::RelayUriVersion => "연결 링크의 버전을 읽지 못했습니다".to_owned(),
            Self::RelayUriNewer => "새 버전의 연결 링크입니다. 앱을 업데이트하세요".to_owned(),
            Self::RelayUriToken => "연결 링크의 토큰을 읽지 못했습니다".to_owned(),
            Self::RelayUriAddress => "연결 링크의 릴레이 주소를 읽지 못했습니다".to_owned(),
            Self::RelayAddress => "`http`는 이 기기와 사설망(Tailscale 포함)에서만 쓸 수 있습니다. 다른 주소는 `https`를 쓰세요".to_owned(),
            Self::NoRemoteServer => super::stt::NO_REMOTE_SERVER.to_owned(),
            Self::ProfileNoRemoteServer => super::profiles::NO_REMOTE_SERVER.to_owned(),
            Self::NotRemoteProvider { id } => format!("원격 음성 인식 제공자가 아닙니다: {id}"),
            Self::NameEmpty => "이름을 입력하세요".to_owned(),
            Self::IdEmpty => "id를 입력하세요".to_owned(),
            Self::IdTaken { id } => format!(
                "이미 있거나 이 기기의 단축키 설정에 남아 있는 id입니다: `{id}` (대소문자 무시)"
            ),
            Self::CopySourceMissing => "복제할 프로필이 없습니다".to_owned(),
            Self::ProfileMissing { id } => format!("프로필이 없습니다: `{id}`"),
            Self::ProfileGone => "프로필이 없습니다. 다른 곳에서 삭제했을 수 있습니다".to_owned(),
            Self::BundleEmpty => "번들 ID를 입력하세요".to_owned(),
            Self::AppExists => "이미 추가한 앱입니다".to_owned(),
            Self::TitlePatternEmpty => "정규식을 입력하세요".to_owned(),
            Self::TitlePatternExists => "이미 추가한 정규식입니다".to_owned(),
            Self::PasteKeysEmpty => "붙여넣기 키를 입력하세요".to_owned(),
        }
    }

    /// 단축키 표기를 읽지 못한 까닭.
    pub fn of_keys(error: &KeysError) -> Self {
        match error {
            KeysError::Empty => Self::KeysEmpty,
            KeysError::EmptyPart => Self::KeysEmptyPart,
            KeysError::FnUnsupported => Self::KeysFnUnsupported,
            KeysError::Unknown(notation) => Self::KeysUnknown {
                notation: notation.clone(),
            },
        }
    }

    /// 늘 등록되는 단축키로 받지 않는 까닭(`record_key_refusal` 의 문장). 두 문장 밖이면 `None` 이다 — 그때는
    /// 문장만 싣는다.
    pub fn of_record_key_refusal(reason: &str) -> Option<Self> {
        if reason == talkloft_config::hotkey::TYPING_KEY_REFUSAL {
            Some(Self::TypingKey)
        } else if reason == talkloft_config::hotkey::MOUSE_BUTTON_REFUSAL {
            Some(Self::MouseButton)
        } else {
            None
        }
    }

    /// 패널 단축키로 받지 않는 까닭(config `panel_key_refusal` 의 문장).
    pub fn of_panel_key_refusal(reason: &str) -> Option<Self> {
        [
            Self::PanelKeyUnreadable,
            Self::PanelTypingKey,
            Self::PanelEditorKey,
        ]
        .into_iter()
        .find(|code| code.message() == reason)
    }

    /// 카탈로그 모델·양자화를 고르지 못한 까닭. `catalog_target` 이 돌려주는 둘 밖이면 `None` 이다.
    pub fn of_model_problem(problem: &ModelProblem) -> Option<Self> {
        match problem {
            ModelProblem::UnknownModel { model } => Some(Self::UnknownModel {
                model: model.clone(),
            }),
            ModelProblem::UnknownQuant { model, quant } => Some(Self::UnknownQuant {
                model: model.clone(),
                quant: quant.clone(),
            }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 변형마다 하나씩, 값이 있는 변형은 값 `x`(양자화는 `q8`)로 채운 코드.
    fn every_code() -> Vec<FieldErrorCode> {
        use FieldErrorCode::*;
        let x = || "x".to_owned();
        vec![
            KeysEmpty,
            KeysEmptyPart,
            KeysFnUnsupported,
            KeysUnknown { notation: x() },
            TypingKey,
            MouseButton,
            PanelKeyUnreadable,
            PanelTypingKey,
            PanelEditorKey,
            HotkeyTaken {
                by: YieldView::Hotkey {
                    name: crate::settings_screen::HotkeyName::Cancel,
                },
            },
            UnknownHotkeyMode { value: x() },
            UnknownValue { value: x() },
            InputDeviceEmpty,
            UnknownModel { model: x() },
            UnknownQuant {
                model: x(),
                quant: "q8".into(),
            },
            LanguageNotPickable { value: x() },
            TermEmpty,
            MatchEmpty,
            ModelEmpty,
            UrlEmpty,
            UrlInvalid,
            TypingCpmZero,
            UnknownUiLanguage { value: x() },
            PathNotAbsolute,
            NoRemoteServer,
            ProfileNoRemoteServer,
            NotRemoteProvider { id: x() },
            NameEmpty,
            IdEmpty,
            IdTaken { id: x() },
            CopySourceMissing,
            ProfileMissing { id: x() },
            ProfileGone,
            BundleEmpty,
            AppExists,
            TitlePatternEmpty,
            TitlePatternExists,
            PasteKeysEmpty,
            PackNotHere { id: x() },
            MixedNotInPack { value: x() },
            TooManyMixed,
            PackItemGone,
            NoRelay,
            RelayId,
            NewRelayId { id: "Home".into() },
            RelayUriScheme,
            RelayUriVersion,
            RelayUriNewer,
            RelayUriToken,
            RelayUriAddress,
            RelayAddress,
        ]
    }

    /// 코드마다의 셸 문장을 `ui/src/i18n/ko/fieldErrors.shell.json` 에 적어 두고, UI 시험(`settings/screen.test.ts`
    /// 「칸 거절 코드」)이 그 파일로 한국어 사전을 대조한다(`hotkey_taken` 만 빼고 — 화면은 키 경로 대신 줄 이름을 보인다). 셸 문장을 바꾸면 이 시험이, 한국어 사전만
    /// 바꾸면 UI 시험이 실패한다. 커밋된 파일은 코드를 달기 전의 문장 그대로다.
    ///
    /// 셸 문장을 일부러 바꿨으면 `TALKLOFT_WRITE_FIELD_ERRORS=1 cargo test -p talkloft-app field_error` 로 파일을 다시
    /// 쓰고 한국어 사전을 같이 고친다. 변형을 더했으면 `every_code` 에도 더한다(UI 시험이 사전 키와 파일 키가 같은지 본다).
    #[test]
    fn shell_sentences_match_the_committed_list() {
        let codes = every_code();
        let entries: Vec<serde_json::Value> = codes
            .iter()
            .map(|code| serde_json::json!({ "code": code, "message": code.message() }))
            .collect();
        let mut kinds: Vec<&str> = entries
            .iter()
            .map(|e| e["code"]["kind"].as_str().unwrap())
            .collect();
        kinds.sort_unstable();
        kinds.dedup();
        assert_eq!(
            kinds.len(),
            codes.len(),
            "every_code 에 같은 변형이 둘 있다"
        );
        let generated = serde_json::to_string_pretty(&entries).unwrap() + "\n";
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../ui/src/i18n/ko/fieldErrors.shell.json");
        if std::env::var_os("TALKLOFT_WRITE_FIELD_ERRORS").is_some() {
            std::fs::write(&path, &generated).unwrap();
        }
        let committed = std::fs::read_to_string(&path).unwrap_or_default();
        assert_eq!(
            committed,
            generated,
            "셸 문장이 {} 와 다르다. 일부러 바꿨으면 TALKLOFT_WRITE_FIELD_ERRORS=1 로 다시 쓰고 한국어 사전도 고친다",
            path.display()
        );
    }

    #[test]
    fn record_key_refusals_map_to_their_codes() {
        assert_eq!(
            FieldErrorCode::of_record_key_refusal(talkloft_config::hotkey::TYPING_KEY_REFUSAL),
            Some(FieldErrorCode::TypingKey)
        );
        assert_eq!(
            FieldErrorCode::of_record_key_refusal(talkloft_config::hotkey::MOUSE_BUTTON_REFUSAL),
            Some(FieldErrorCode::MouseButton)
        );
        assert_eq!(FieldErrorCode::of_record_key_refusal("다른 문장"), None);
        assert_eq!(
            FieldErrorCode::MouseButton.message(),
            talkloft_config::hotkey::typing_key_refusal("mouseleft").unwrap()
        );
        assert_eq!(
            FieldErrorCode::TypingKey.message(),
            talkloft_config::hotkey::typing_key_refusal("a").unwrap()
        );
    }
}
