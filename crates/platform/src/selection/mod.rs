//! 대상 앱의 선택 텍스트 읽기와, 맥락 방식에서 붙여넣기 전에 선택 해제하기(selection-context.md, D-20).
//!
//! - [`read_selection`]: 녹음 단축키를 누른 순간 접근성 API 로 한 번 읽는다(macOS `AXSelectedText`). 클립보드를 건드리지
//!   않는다. 접근성으로 못 읽으면 [`SelectionRead::Unsupported`] 이고, 복사 키 대체는 [`crate::Paster::copy_selection`]
//!   이 한다(붙여넣기 거래와 같은 문을 지나야 해서 그쪽에 있다).
//! - 비밀번호 칸·Secure Event Input 이면 읽지 않는다([`SelectionRead::Refused`]). 제외 앱 판정은 앱 이름만으로 되는
//!   정책이라 core(`talkloft_core::selection::excluded`)가 한다.
//! - 복사 키로 읽은 클립보드가 VS Code 계열 편집기의 「선택 없이 한 복사」(지금 줄)인지는 [`copied_without_selection`]
//!   이 가린다(D-62).
//! - 붙여넣기 직전 선택 해제는 `PasteOptions::keep_selection` 이 켜졌을 때 붙여넣기 거래 안에서
//!   [`collapse_selection`](접근성으로 읽은 편집 가능한 칸) 또는 [`collapse_by_arrow`](복사 키로 읽은 선택, D-62)
//!   가 한다(같은 앱 확인 뒤, 붙여넣기 키 바로 앞).
//!
//! 선택 텍스트는 받아쓴 텍스트처럼 로그에 남기지 않는다(규칙 3). [`SelectionRead`] 의 `Debug` 는 글자 수만 보인다.

use std::fmt;

#[cfg(target_os = "macos")]
mod macos;

/// 접근성 API 로 읽은 결과.
#[derive(Clone, PartialEq, Eq)]
pub enum SelectionRead {
    /// 선택 텍스트를 읽었다. `editable` 은 선택이 있던 요소가 편집 가능한가(macOS: `AXSelectedTextRange` 와 `AXValue`
    /// 를 둘 다 바꿀 수 있음). 판단할 수 없으면 `None`.
    Read {
        text: String,
        editable: Option<bool>,
    },
    /// 선택이 없다(빈 선택, 글자를 다루지 않는 요소, 권한 없음). 복사 키 대체도 하지 않는다.
    Nothing,
    /// 접근성 정보로 판단할 수 없다(포커스 요소를 못 읽음, 글자 요소인데 선택 텍스트를 주지 않음). 설정이 켜져 있으면
    /// 복사 키로 읽는다.
    Unsupported,
    /// 읽으면 안 되는 곳이다. 복사 키 대체도 하지 않는다.
    Refused(RefusedReason),
}

impl fmt::Debug for SelectionRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { text, editable } => f
                .debug_struct("Read")
                .field("chars", &text.chars().count())
                .field("editable", editable)
                .finish(),
            Self::Nothing => f.write_str("Nothing"),
            Self::Unsupported => f.write_str("Unsupported"),
            Self::Refused(reason) => f.debug_tuple("Refused").field(reason).finish(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusedReason {
    /// 포커스된 요소가 비밀번호 칸이다(macOS `AXSecureTextField`).
    SecureField,
    /// macOS Secure Event Input 이 켜져 있다.
    SecureInput,
}

/// macOS `AXSecureTextField`(역할 또는 하위 역할).
pub const SECURE_TEXT_FIELD: &str = "AXSecureTextField";

/// 글자를 다루지 않는 요소의 역할. 여기서 선택 텍스트를 주지 않는 것은 「선택 없음」이다 — 복사 키를 보내면 파일
/// 이름(Finder 목록)이나 표의 행처럼 글자가 아닌 선택을 맥락으로 읽게 된다.
pub const NON_TEXT_ROLES: &[&str] = &[
    "AXBrowser",
    "AXButton",
    "AXCell",
    "AXCheckBox",
    "AXColumn",
    "AXImage",
    "AXList",
    "AXMenu",
    "AXMenuBar",
    "AXMenuBarItem",
    "AXMenuButton",
    "AXMenuItem",
    "AXOutline",
    "AXPopUpButton",
    "AXRadioButton",
    "AXRow",
    "AXSlider",
    "AXTabGroup",
    "AXTable",
    "AXToolbar",
];

/// 포커스 요소에서 읽은 값으로 결과를 정한다(OS 없이 시험한다).
///
/// - `role`·`subrole` 이 [`SECURE_TEXT_FIELD`] 면 비밀번호 칸이라 읽지 않는다.
/// - `selected` 는 `AXSelectedText`. 공백뿐이면 선택 없음.
/// - 선택 텍스트를 주지 않으면(`None`) 글자를 다루지 않는 역할([`NON_TEXT_ROLES`])은 선택 없음, 그 밖(웹 영역·
///   Electron 의 그룹, 역할 모름)은 판단할 수 없음.
pub fn classify(
    role: Option<&str>,
    subrole: Option<&str>,
    selected: Option<String>,
    editable: bool,
) -> SelectionRead {
    if role == Some(SECURE_TEXT_FIELD) || subrole == Some(SECURE_TEXT_FIELD) {
        return SelectionRead::Refused(RefusedReason::SecureField);
    }
    match selected {
        Some(text) if text.trim().is_empty() => SelectionRead::Nothing,
        Some(text) => SelectionRead::Read {
            text,
            editable: Some(editable),
        },
        None if role.is_some_and(|r| NON_TEXT_ROLES.contains(&r)) => SelectionRead::Nothing,
        None => SelectionRead::Unsupported,
    }
}

/// 지금 앞에 있는 앱의 선택 텍스트를 접근성 API 로 읽는다. 읽기만 하고 포커스·클립보드를 바꾸지 않는다. 권한 요청
/// 창을 띄우지 않는다(권한이 없으면 [`SelectionRead::Nothing`]). 응답 없는 앱이면 요청마다 0.1초에서 끊는다.
///
/// - macOS: Secure Event Input → 앞 앱 `AXFocusedUIElement` → 역할·하위 역할 → `AXSelectedText`.
/// - Windows: UI Automation 은 Windows 지원 단계(D-40)에서 붙인다. 지금은 늘 [`SelectionRead::Nothing`] 이다 —
///   `Unsupported` 를 내면 복사 키 대체로 가는데, Windows 의 복사 키 Ctrl+C 는 터미널에서 인터럽트다.
pub fn read_selection() -> SelectionRead {
    #[cfg(target_os = "macos")]
    {
        macos::read()
    }
    #[cfg(not(target_os = "macos"))]
    {
        SelectionRead::Nothing
    }
}

/// VS Code 가 복사에 함께 싣는 편집기 정보의 형식 이름(JSON, `isFromEmptySelection` 등). VS Code 는 이것을 웹 복사
/// 이벤트의 사용자 형식으로 싣기 때문에 macOS 페이스트보드에는 보통 [`WEB_CUSTOM_DATA`] 안에 들어 있다. 같은 이름의
/// 페이스트보드 형식으로 오면 그것도 본다.
pub const VSCODE_EDITOR_DATA: &str = "vscode-editor-data";

/// Chromium(Electron)이 웹 복사의 사용자 형식들을 묶어 싣는 macOS 페이스트보드 형식. 내용은 Chromium `Pickle` 이다:
/// 머리 4바이트(본문 길이) 뒤에 항목 수, 그 뒤 (이름, 값)이 번갈아 온다. 문자열은 UTF-16 글자 수(`i32`) 뒤 UTF-16LE
/// 바이트이고 4바이트 경계로 채운다.
pub const WEB_CUSTOM_DATA: &str = "org.chromium.web-custom-data";

/// 복사 키 대체가 읽은 클립보드가 「선택 없이 한 복사」인가(D-62). VS Code 계열 편집기는 선택이 없을 때 복사 키를 받으면
/// 지금 줄을 복사하고(`editor.emptySelectionClipboard`), 편집기 정보 JSON 의 `isFromEmptySelection` 을 참으로 싣는다.
/// 그러면 선택 없음으로 본다. 표시가 없거나, 거짓이거나, 읽을 수 없으면(깨진 JSON·묶음) 지금처럼 복사한 글자를 쓴다.
///
/// `editor_data` 는 [`VSCODE_EDITOR_DATA`] 형식의 바이트, `web_custom_data` 는 [`WEB_CUSTOM_DATA`] 형식의 바이트다.
/// 내용은 로그에 남기지 않는다(규칙 3). 판정만 돌려준다.
pub fn copied_without_selection(
    editor_data: Option<&[u8]>,
    web_custom_data: Option<&[u8]>,
) -> bool {
    let from_custom =
        web_custom_data.and_then(|bytes| custom_data_value(bytes, VSCODE_EDITOR_DATA));
    editor_data
        .map(<[u8]>::to_vec)
        .into_iter()
        .chain(from_custom.map(String::into_bytes))
        .any(|json| is_from_empty_selection(&json))
}

fn is_from_empty_selection(json: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(json)
        .ok()
        .and_then(|value| value.get("isFromEmptySelection")?.as_bool())
        .unwrap_or(false)
}

/// Chromium 사용자 형식 묶음에서 `key` 의 값을 꺼낸다. 항목 수의 폭에 기대지 않으려고 (이름 길이, 이름) 바이트를 찾아
/// 그 바로 뒤의 값을 읽는다. 어긋나면 `None`.
fn custom_data_value(pickle: &[u8], key: &str) -> Option<String> {
    let key_units: Vec<u16> = key.encode_utf16().collect();
    let mut needle = i32::try_from(key_units.len()).ok()?.to_le_bytes().to_vec();
    needle.extend(key_units.iter().flat_map(|u| u.to_le_bytes()));
    // 머리(4바이트) 뒤의 본문에서만, 4바이트 경계에서만 찾는다.
    let start = (4..pickle.len())
        .step_by(4)
        .find(|&at| pickle[at..].starts_with(&needle))?;
    let value_at = start + padded(needle.len());
    let len = usize::try_from(i32::from_le_bytes(
        pickle.get(value_at..value_at + 4)?.try_into().ok()?,
    ))
    .ok()?;
    let bytes = pickle.get(value_at + 4..value_at + 4 + len.checked_mul(2)?)?;
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    String::from_utf16(&units).ok()
}

fn padded(len: usize) -> usize {
    len.div_ceil(4) * 4
}

/// 붙여넣기 직전 선택 해제를 어떻게 했나(로그용, 내용 없음).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collapse {
    /// 선택이 없었다. 아무것도 하지 않았다.
    NoSelection,
    /// 접근성 API 로 커서를 선택 끝으로 옮겼다.
    Accessibility,
    /// 접근성으로 못 해 오른쪽 화살표 키를 보냈다.
    ArrowKey,
    /// 화살표 키도 보내지 못했다.
    Failed,
}

/// 포커스된 요소의 선택을 해제하고 커서를 선택 끝으로 옮긴다(「맥락 방식의 입력 위치」). macOS: `AXSelectedTextRange`
/// 를 (선택 끝, 길이 0)으로, 범위를 읽지 못하거나 바꾸지 못하면 오른쪽 화살표. 다른 OS 는 오른쪽 화살표.
/// 붙여넣기 거래 안(메인 스레드, `enigo` 를 쥔 채)에서 부른다.
pub(crate) fn collapse_selection(enigo: &mut enigo::Enigo) -> Collapse {
    #[cfg(target_os = "macos")]
    {
        match macos::collapse_by_accessibility() {
            Some(true) => return Collapse::Accessibility,
            Some(false) => return Collapse::NoSelection,
            None => {}
        }
    }
    collapse_by_arrow(enigo)
}

/// 오른쪽 화살표 하나로 선택을 끝으로 접는다. 접근성이 모르는 선택(복사 키로 읽음, D-62)과 [`collapse_selection`] 의
/// 대체가 쓴다. 포커스가 편집할 수 없는 곳에 있으면 화살표는 그리로 간다(D-62 「대가」).
pub(crate) fn collapse_by_arrow(enigo: &mut enigo::Enigo) -> Collapse {
    match crate::paste::chord::send_right_arrow(enigo) {
        Ok(()) => Collapse::ArrowKey,
        Err(error) => {
            tracing::warn!(%error, "selection not collapsed before pasting");
            Collapse::Failed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_fields_are_refused_even_with_text() {
        assert_eq!(
            classify(
                Some("AXTextField"),
                Some(SECURE_TEXT_FIELD),
                Some("hunter2".into()),
                true
            ),
            SelectionRead::Refused(RefusedReason::SecureField)
        );
        assert_eq!(
            classify(Some(SECURE_TEXT_FIELD), None, None, false),
            SelectionRead::Refused(RefusedReason::SecureField)
        );
    }

    #[test]
    fn selected_text_is_read_with_editability() {
        assert_eq!(
            classify(Some("AXTextArea"), None, Some("Kim님".into()), true),
            SelectionRead::Read {
                text: "Kim님".into(),
                editable: Some(true)
            }
        );
        assert_eq!(
            classify(Some("AXStaticText"), None, Some("메시지".into()), false),
            SelectionRead::Read {
                text: "메시지".into(),
                editable: Some(false)
            }
        );
    }

    #[test]
    fn empty_selection_is_nothing() {
        assert_eq!(
            classify(Some("AXTextArea"), None, Some(" \n".into()), true),
            SelectionRead::Nothing
        );
    }

    #[test]
    fn unreadable_selection_needs_the_copy_fallback_only_where_text_can_be() {
        assert_eq!(
            classify(Some("AXWebArea"), None, None, false),
            SelectionRead::Unsupported
        );
        assert_eq!(
            classify(None, None, None, false),
            SelectionRead::Unsupported
        );
        assert_eq!(
            classify(Some("AXOutline"), None, None, false),
            SelectionRead::Nothing
        );
        assert_eq!(
            classify(Some("AXList"), None, None, false),
            SelectionRead::Nothing
        );
    }

    #[test]
    fn debug_never_shows_the_selection() {
        let read = SelectionRead::Read {
            text: "canary-91ab".into(),
            editable: None,
        };
        let printed = format!("{read:?}");
        assert!(!printed.contains("canary"), "{printed}");
        assert!(printed.contains("chars: 11"), "{printed}");
    }

    /// Chromium 이 싣는 꼴로 사용자 형식 묶음을 만든다(머리, 항목 수, (이름, 값) 번갈아, 4바이트 채움).
    fn web_custom_data(entries: &[(&str, &str)]) -> Vec<u8> {
        fn string16(out: &mut Vec<u8>, text: &str) {
            let units: Vec<u16> = text.encode_utf16().collect();
            out.extend(i32::try_from(units.len()).unwrap().to_le_bytes());
            out.extend(units.iter().flat_map(|u| u.to_le_bytes()));
            while !out.len().is_multiple_of(4) {
                out.push(0);
            }
        }
        let mut payload = u32::try_from(entries.len()).unwrap().to_le_bytes().to_vec();
        for (key, value) in entries {
            string16(&mut payload, key);
            string16(&mut payload, value);
        }
        let mut pickle = u32::try_from(payload.len()).unwrap().to_le_bytes().to_vec();
        pickle.extend(payload);
        pickle
    }

    const EMPTY: &str =
        r#"{"version":1,"isFromEmptySelection":true,"multicursorText":null,"mode":"rust"}"#;
    const SELECTED: &str =
        r#"{"version":1,"isFromEmptySelection":false,"multicursorText":null,"mode":"rust"}"#;

    #[test]
    fn a_vscode_copy_without_a_selection_is_no_selection() {
        // VS Code 가 실제로 싣는 자리: Chromium 사용자 형식 묶음. 앞 항목(홀수 길이 이름·값)이 채움을 만든다.
        let custom = web_custom_data(&[("text/uri-list", "x"), (VSCODE_EDITOR_DATA, EMPTY)]);
        assert!(copied_without_selection(None, Some(&custom)));
        // 같은 이름의 페이스트보드 형식으로 와도 같다.
        assert!(copied_without_selection(Some(EMPTY.as_bytes()), None));
    }

    #[test]
    fn a_vscode_copy_of_a_real_selection_is_used() {
        let custom = web_custom_data(&[(VSCODE_EDITOR_DATA, SELECTED)]);
        assert!(!copied_without_selection(None, Some(&custom)));
        assert!(!copied_without_selection(Some(SELECTED.as_bytes()), None));
        // 표시가 없는 JSON 도 선택이 있는 것으로 본다.
        assert!(!copied_without_selection(Some(br#"{"version":1}"#), None));
    }

    #[test]
    fn a_copy_without_the_editor_data_is_used() {
        assert!(!copied_without_selection(None, None));
        // 다른 웹 앱의 사용자 형식만 있으면 표시가 없다.
        let custom =
            web_custom_data(&[("application/x-slack", r#"{"isFromEmptySelection":true}"#)]);
        assert!(!copied_without_selection(None, Some(&custom)));
    }

    #[test]
    fn broken_editor_data_is_used_as_copied() {
        assert!(!copied_without_selection(
            Some(b"{\"isFromEmptySelection\": tru"),
            None
        ));
        let custom = web_custom_data(&[(VSCODE_EDITOR_DATA, "{isFromEmptySelection: true}")]);
        assert!(!copied_without_selection(None, Some(&custom)));
        // 묶음이 잘렸으면(값 길이만큼 바이트가 없음) 읽지 않는다.
        let whole = web_custom_data(&[(VSCODE_EDITOR_DATA, EMPTY)]);
        assert!(!copied_without_selection(
            None,
            Some(&whole[..whole.len() - 8])
        ));
        assert!(!copied_without_selection(None, Some(b"\x01\x02")));
    }

    /// 지금 앞에 있는 앱의 선택을 실제로 읽는다. 결과 종류와 글자 수만 출력한다.
    ///
    /// `cargo test -p talkloft-platform -- --ignored --nocapture reads_the_real_selection`
    #[test]
    #[ignore = "실제 OS의 선택 텍스트를 읽는다. 수동 확인용"]
    fn reads_the_real_selection() {
        println!("selection: {:?}", read_selection());
    }
}
