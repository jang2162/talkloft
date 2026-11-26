//! 칸 거절의 코드(D-70 「백엔드는 문장 대신 구조를 넘긴다」). 화면에서 직접 고칠 수 있는 칸의 거절 — 설정 화면
//! (`change_for`·`profiles::profile_change`·`stt::speech_change`)과 설정 도우미(`onboarding::picks`) — 만 코드를
//! 단다. 화면은 코드로 그 언어의 문장을 고르고(`settings/screen.ts` 의 `fieldErrorMessage`), 코드가 없는 거절(설정
//! 검증 진단, 쓰기 경로의 `EditError`)은 `message` 를 그대로 보인다.
//!
//! [`FieldErrorCode::message`] 는 코드를 달기 전의 한국어 문장 그대로다. 로그·시험·코드를 모르는 화면이 이 문장을 쓰고,
//! UI 의 한국어 사전(`i18n/ko/fieldErrors.ts`)도 같은 문장이다.

use serde::Serialize;
use specta::Type;
use talkloft_platform::hotkey::KeysError;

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
}

impl FieldErrorCode {
    /// 코드를 달기 전의 문장(「~다」체). 다른 크레이트가 문장을 가진 까닭은 그 크레이트의 `Display` 를 그대로 쓴다.
    pub fn message(&self) -> String {
        match self {
            Self::KeysEmpty => KeysError::Empty.to_string(),
            Self::KeysEmptyPart => KeysError::EmptyPart.to_string(),
            Self::KeysFnUnsupported => KeysError::FnUnsupported.to_string(),
            Self::KeysUnknown { notation } => KeysError::Unknown(notation.clone()).to_string(),
            Self::TypingKey => talkloft_config::hotkey::TYPING_KEY_REFUSAL.to_owned(),
            Self::MouseButton => talkloft_config::hotkey::MOUSE_BUTTON_REFUSAL.to_owned(),
            Self::UnknownHotkeyMode { value } => format!("모르는 방식 `{value}`"),
            Self::UnknownValue { value } => format!("모르는 값 `{value}`"),
            Self::InputDeviceEmpty => "장치 이름이 비었다".to_owned(),
            Self::UnknownModel { model } => ModelProblem::UnknownModel {
                model: model.clone(),
            }
            .to_string(),
            Self::UnknownQuant { model, quant } => ModelProblem::UnknownQuant {
                model: model.clone(),
                quant: quant.clone(),
            }
            .to_string(),
            Self::LanguageNotPickable { value } => format!("화면에서 고를 수 없는 언어 `{value}`"),
            Self::TermEmpty => "빈 용어는 더하지 않는다".to_owned(),
            Self::MatchEmpty => "`match` 가 비었다".to_owned(),
            Self::ModelEmpty => "모델 이름이 비었다".to_owned(),
            Self::UrlEmpty => "주소가 비었다".to_owned(),
            Self::UrlInvalid => talkloft_llm::BuildError::InvalidBaseUrl.to_string(),
            Self::TypingCpmZero => "타이핑 속도는 1 이상이어야 한다".to_owned(),
            Self::UnknownUiLanguage { value } => format!("모르는 화면 언어 `{value}`"),
            Self::PathNotAbsolute => "절대 경로만 쓴다".to_owned(),
            Self::NoRemoteServer => super::stt::NO_REMOTE_SERVER.to_owned(),
            Self::ProfileNoRemoteServer => super::profiles::NO_REMOTE_SERVER.to_owned(),
            Self::NameEmpty => "이름이 비었다".to_owned(),
            Self::IdEmpty => "`id` 가 비었다".to_owned(),
            Self::IdTaken { id } => format!(
                "`{id}` 는 이미 있는 프로필이나 남은 이 기기 단축키 덮어쓰기와 겹친다(대소문자 무시)"
            ),
            Self::CopySourceMissing => "복제할 프로필이 없다".to_owned(),
            Self::ProfileMissing { id } => format!("`{id}` 프로필이 없다"),
            Self::ProfileGone => "고치려는 프로필이 없다(다른 곳에서 지웠을 수 있다)".to_owned(),
            Self::BundleEmpty => "번들 ID 가 비었다".to_owned(),
            Self::AppExists => "이미 있는 앱이다".to_owned(),
            Self::TitlePatternEmpty => "정규식이 비었다".to_owned(),
            Self::TitlePatternExists => "이미 있는 정규식이다".to_owned(),
            Self::PasteKeysEmpty => "붙여넣기 키가 비었다".to_owned(),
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

    /// 코드마다 문장이 코드를 달기 전과 같다. UI 의 한국어 사전(`i18n/ko/fieldErrors.ts`)도 같은 표를 시험한다
    /// (`settings/screen.test.ts` 의 `fieldErrorMessage`).
    #[test]
    fn messages_are_the_sentences_before_codes() {
        let v = || "x".to_owned();
        for (code, message) in [
            (FieldErrorCode::KeysEmpty, "단축키 표기가 비었다"),
            (
                FieldErrorCode::KeysEmptyPart,
                "`+`로 나눈 단축키 표기에 빈 칸이 있다",
            ),
            (
                FieldErrorCode::KeysUnknown { notation: v() },
                "handy-keys가 읽지 못하는 단축키 표기다: x",
            ),
            (
                FieldErrorCode::UnknownHotkeyMode { value: v() },
                "모르는 방식 `x`",
            ),
            (
                FieldErrorCode::UnknownModel { model: v() },
                "모델 `x` 은 카탈로그에 없다",
            ),
            (
                FieldErrorCode::UnknownQuant {
                    model: v(),
                    quant: "q8".into(),
                },
                "모델 `x` 에 양자화 `q8` 가 없다",
            ),
            (
                FieldErrorCode::UrlInvalid,
                "base_url 이 올바른 http(s) 주소가 아니다",
            ),
            (
                FieldErrorCode::IdTaken { id: v() },
                "`x` 는 이미 있는 프로필이나 남은 이 기기 단축키 덮어쓰기와 겹친다(대소문자 무시)",
            ),
            (
                FieldErrorCode::NoRemoteServer,
                "원격 서버 주소와 모델을 먼저 저장한다",
            ),
            (
                FieldErrorCode::ProfileNoRemoteServer,
                "설정 화면의 음성 인식(STT) 방식에서 원격 서버를 먼저 저장한다",
            ),
        ] {
            assert_eq!(code.message(), message, "{code:?}");
        }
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
