//! 화면 언어(D-70 「언어 고르기」). 기기 설정 `ui.language` 와 OS 선호 언어로 셸이 언어를 하나 정하고, 열려 있는 창에
//! 이벤트로 알린다(창은 UI 사전으로 다시 그린다). 셸 자신의 문구(트레이 메뉴, Secure Input 경고, 파일 고르기 창 제목)는
//! 여기의 언어별 표에서 고른다 — 열 개 남짓이라 번역 라이브러리를 들이지 않는다(D-70 「번역 형식」).
//!
//! 받아쓰기 흐름은 이 값을 모른다(`talkloft_runtime::settings::LoadedSettings::check` 가 떼어 낸다).

use std::sync::atomic::{AtomicU8, Ordering};

use serde::Serialize;
use specta::Type;
use talkloft_config::config_file::UiLanguage;
use tauri_specta::Event;

/// 셸이 정한 화면 언어. `system` 은 여기 오기 전에 풀린다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Lang {
    Ko,
    En,
}

/// 화면 언어가 바뀌었다. 열려 있는 창(설정 창·알약·미리보기)이 다시 그린다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, Event)]
pub struct UiLanguageChanged {
    pub language: Lang,
}

/// 설정 값과 OS 선호 언어 목록(앞이 먼저)으로 언어를 정한다. `system` 이면 `ko`·`en` 으로 시작하는 첫 언어, 둘 다
/// 없으면 영어다.
pub fn resolve(setting: UiLanguage, preferred: &[String]) -> Lang {
    match setting {
        UiLanguage::Ko => Lang::Ko,
        UiLanguage::En => Lang::En,
        UiLanguage::System => preferred
            .iter()
            .find_map(|tag| {
                let primary = tag.split(['-', '_']).next().unwrap_or_default();
                if primary.eq_ignore_ascii_case("ko") {
                    Some(Lang::Ko)
                } else if primary.eq_ignore_ascii_case("en") {
                    Some(Lang::En)
                } else {
                    None
                }
            })
            .unwrap_or(Lang::En),
    }
}

/// OS 선호 언어 목록(BCP 47, `ko-KR`·`en-US` 꼴). macOS 는 `NSLocale.preferredLanguages` 다.
#[cfg(target_os = "macos")]
pub fn preferred_languages() -> Vec<String> {
    objc2_foundation::NSLocale::preferredLanguages()
        .iter()
        .map(|tag| tag.to_string())
        .collect()
}

/// Windows 는 확인하지 않는다(D-40). 목록이 비면 영어다.
#[cfg(not(target_os = "macos"))]
pub fn preferred_languages() -> Vec<String> {
    Vec::new()
}

/// 지금 언어. 셸이 시작할 때와 설정이 바뀔 때 [`replace`] 로 정한다. 정하기 전에는 한국어다(원문).
static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn current() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::En,
        _ => Lang::Ko,
    }
}

/// 언어를 바꾼다. 바뀌었으면 `true`.
pub fn replace(lang: Lang) -> bool {
    let value = match lang {
        Lang::Ko => 0,
        Lang::En => 1,
    };
    CURRENT.swap(value, Ordering::Relaxed) != value
}

/// 셸의 고정 문구.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    /// 트레이 맨 위, 준비 상태를 아직 모를 때.
    TrayChecking,
    TrayReady,
    TrayOpen,
    TrayHistory,
    TrayQuit,
    /// 내용 디버그 모드 항목(끝 시각을 모를 때).
    ContentDebugOn,
    /// macOS 메뉴 막대에서 아이콘 옆에 붙는 짧은 글자.
    ContentDebugTitle,
    /// 파일 고르기 창 제목: 가져올 설정.
    PickImport,
    /// 파일 저장 창 제목: 진단 정보.
    SaveDiagnostics,
    /// 파일 고르기 창 제목: STT 모델 파일.
    PickSttModel,
    /// 폴더 고르기 창 제목: 설정을 내보낼 폴더.
    PickExportFolder,
    /// 파일 고르기 창의 거르개 이름: 설정 파일.
    FilterSettings,
    /// 파일 고르기 창의 거르개 이름: GGUF 모델.
    FilterGguf,
}

impl Text {
    pub fn get(self, lang: Lang) -> &'static str {
        use Lang::{En, Ko};
        match (self, lang) {
            (Self::TrayChecking, Ko) => "준비 상태 확인 중",
            (Self::TrayChecking, En) => "Checking readiness",
            (Self::TrayReady, Ko) => "준비됨",
            (Self::TrayReady, En) => "Ready",
            (Self::TrayOpen, Ko) => "설정 열기",
            (Self::TrayOpen, En) => "Open Settings",
            (Self::TrayHistory, Ko) => "기록",
            (Self::TrayHistory, En) => "History",
            (Self::TrayQuit, Ko) => "Talkloft 종료",
            (Self::TrayQuit, En) => "Quit Talkloft",
            (Self::ContentDebugOn, Ko) => "내용 디버그 모드 켜짐",
            (Self::ContentDebugOn, En) => "Content debug mode on",
            (Self::ContentDebugTitle, Ko) => "내용 기록",
            (Self::ContentDebugTitle, En) => "Logging content",
            (Self::PickImport, Ko) => "가져올 설정",
            (Self::PickImport, En) => "Settings to import",
            (Self::SaveDiagnostics, Ko) => "진단 정보 저장",
            (Self::SaveDiagnostics, En) => "Save diagnostics",
            (Self::PickSttModel, Ko) => "음성 인식 모델 파일 선택",
            (Self::PickSttModel, En) => "Choose an STT model file",
            (Self::PickExportFolder, Ko) => "설정을 내보낼 폴더",
            (Self::PickExportFolder, En) => "Folder to export settings to",
            (Self::FilterSettings, Ko) => "talkloft 설정",
            (Self::FilterSettings, En) => "talkloft settings",
            (Self::FilterGguf, Ko) => "GGUF 모델",
            (Self::FilterGguf, En) => "GGUF model",
        }
    }
}

/// 트레이 맨 위: 남은 할 일 수.
pub fn tray_todos(count: usize, lang: Lang) -> String {
    match lang {
        Lang::Ko => format!("할 일 {count}개"),
        Lang::En if count == 1 => "1 thing to do".to_owned(),
        Lang::En => format!("{count} things to do"),
    }
}

/// 내용 디버그 모드 항목(끝 시각이 있을 때).
pub fn content_debug_until(until: &str, lang: Lang) -> String {
    match lang {
        Lang::Ko => format!("내용 디버그 모드 켜짐 ({until}까지)"),
        Lang::En => format!("Content debug mode on (until {until})"),
    }
}

/// Secure Input 경고 줄의 조각.
pub fn secure_input_uncovered(names: &str, lang: Lang) -> String {
    match lang {
        Lang::Ko => format!("{names} 동작 안 함"),
        Lang::En => format!("{names} not working"),
    }
}

pub fn secure_input_degraded(names: &str, lang: Lang) -> String {
    match lang {
        Lang::Ko => format!("{names} 좌우 구분 없음"),
        Lang::En => format!("{names} can't tell left from right"),
    }
}

pub fn secure_input_on(holder: &str, parts: &str, lang: Lang) -> String {
    match lang {
        Lang::Ko => format!("Secure Input 켜짐{holder}: {parts}"),
        Lang::En => format!("Secure Input on{holder}: {parts}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn system_picks_the_first_korean_or_english_tag_else_english() {
        let system = UiLanguage::System;
        assert_eq!(resolve(system, &tags(&["ko-KR", "en-US"])), Lang::Ko);
        assert_eq!(
            resolve(system, &tags(&["ja-JP", "en-GB", "ko-KR"])),
            Lang::En
        );
        assert_eq!(resolve(system, &tags(&["ja-JP", "ko_KR"])), Lang::Ko);
        assert_eq!(resolve(system, &tags(&["ja-JP", "fr-FR"])), Lang::En);
        assert_eq!(resolve(system, &[]), Lang::En);
        // `kok`(콘칸어)는 `ko` 로 시작하지만 다른 언어다.
        assert_eq!(resolve(system, &tags(&["kok-IN", "ko"])), Lang::Ko);
        assert_eq!(resolve(system, &tags(&["kok-IN"])), Lang::En);
    }

    #[test]
    fn a_chosen_language_ignores_the_system() {
        let korean_mac = tags(&["ko-KR"]);
        assert_eq!(resolve(UiLanguage::En, &korean_mac), Lang::En);
        assert_eq!(resolve(UiLanguage::Ko, &tags(&["en-US"])), Lang::Ko);
    }

    #[test]
    fn english_todo_count_is_plural_aware() {
        assert_eq!(tray_todos(1, Lang::En), "1 thing to do");
        assert_eq!(tray_todos(3, Lang::En), "3 things to do");
        assert_eq!(tray_todos(3, Lang::Ko), "할 일 3개");
    }
}
