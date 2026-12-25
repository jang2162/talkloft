//! 그 OS의 기본 YAML. 새 설정 DB의 처음 값이다 — 앱이 설정 DB를 만들 때 가져오기 길로 넣고, 앱 내장 기본값과
//! 같은 값은 거른다(`settings::initial_settings`, docs/guides/design/config.md 「기본 설정」). 내용은 config.md의
//! 예시 YAML을 그대로 옮긴 것이다(`defaults/*.yaml`). 문서와 갈라지면 `tests/doc_examples.rs`가 깨진다. Android 의
//! `config.android.yaml` 만 설계 예시가 아니다(D-72, 칸마다 출처 주석).

use std::borrow::Cow;

use crate::hotkey::PanelAction;
use crate::platform::Platform;
use crate::version::FileKind;

const CONFIG: &str = include_str!("../defaults/config.yaml");
/// Android 기본 설정(D-72 「Android 기본 설정」). 설계 예시가 아니라 따로 둔 파일이다 — 칸마다 출처를 주석으로 단다.
const CONFIG_ANDROID: &str = include_str!("../defaults/config.android.yaml");
const PROFILES: &str = include_str!("../defaults/profiles.yaml");
const DICTIONARY: &str = include_str!("../defaults/dictionary.yaml");

/// 기본 YAML이 있는 몫. `prompts/`는 선택이라 기본 파일이 없다.
pub const DEFAULT_FILES: [FileKind; 3] =
    [FileKind::Config, FileKind::Profiles, FileKind::Dictionary];

/// 그 OS의 기본 파일 내용. 기본 파일이 없는 종류(`prompts/`)는 `None`.
pub fn default_text(kind: FileKind, platform: Platform) -> Option<Cow<'static, str>> {
    match kind {
        FileKind::Config => Some(match platform {
            Platform::MacOs => Cow::Borrowed(CONFIG),
            Platform::Windows => Cow::Owned(windows_config()),
            Platform::Android => Cow::Borrowed(CONFIG_ANDROID),
        }),
        // 프로필은 기기 사이에 동기화되므로(D-71) Android 도 같은 파일이다. 데스크톱 전용 칸(전용 단축키, 이 기기 모델
        // `stt.provider`)은 Android 가 읽지도 검증하지도 않는다(D-72).
        FileKind::Profiles => Some(Cow::Borrowed(PROFILES)),
        FileKind::Dictionary => Some(Cow::Borrowed(DICTIONARY)),
        FileKind::Styles | FileKind::Examples => None,
    }
}

/// 설계 예시는 macOS 기준이다. Windows는 녹음 단축키(D-16)와 미리보기 패널 단축키(D-92)의 기본값만 다르다.
fn windows_config() -> String {
    let record = |platform: Platform| format!("keys: {}", platform.default_record_keys());
    let panel =
        |platform: Platform, name: &str| format!("{name}: {}+", platform.primary_modifier());
    let names = PanelAction::ALL.map(PanelAction::key);
    std::iter::once((record(Platform::MacOs), record(Platform::Windows)))
        .chain(names.map(|name| (panel(Platform::MacOs, name), panel(Platform::Windows, name))))
        .fold(CONFIG.to_owned(), |text, (mac, windows)| {
            debug_assert_eq!(text.matches(&mac).count(), 1);
            text.replacen(&mac, &windows, 1)
        })
}
