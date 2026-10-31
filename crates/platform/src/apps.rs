//! 설치된 앱 목록(config.md 「설정 화면: 프로필」, D-49). 프로필의 대상 앱을 고르는 화면과 첫 실행 안내 7단계가 쓴다.
//!
//! macOS 표준 폴더 다섯 곳의 `.app` 에서 `Contents/Info.plist` 를 읽어 이름과 번들 ID 를 모은다. 이름은
//! `CFBundleDisplayName` → `CFBundleName` → 파일 이름 순이다. 폴더 바로 아래의 `.app` 과, `.app` 이 아닌 하위 폴더 한
//! 단계 아래의 `.app`(`/Applications/<회사>/<앱>.app`)까지 본다. macOS 밖에서는 빈 목록이다(D-40: `windows_exe` 는
//! 화면에서 고치지 않는다).
//!
//! 목록과 앱 이름은 로그에 남기지 않는다(이 기기에 무엇이 깔렸는지는 사용자 정보다). `Debug` 도 가린다.

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};

/// 설치된 앱 하나.
#[derive(Clone, PartialEq, Eq)]
pub struct InstalledApp {
    /// 사람이 읽는 이름.
    pub name: String,
    /// `CFBundleIdentifier`. 프로필 `match.macos_bundle` 에 쓰는 값이다.
    pub bundle_id: String,
}

impl fmt::Debug for InstalledApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("InstalledApp { .. }")
    }
}

/// 이 기기의 설치된 앱. 이름 순이고 같은 번들 ID(대소문자 무시)는 처음 것 하나다. macOS 밖에서는 빈 목록이다.
pub fn installed_apps() -> Vec<InstalledApp> {
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let apps = read_apps(&standard_folders(home.as_deref()));
        tracing::debug!(apps = apps.len(), "installed apps read");
        apps
    }
    #[cfg(not(target_os = "macos"))]
    {
        Vec::new()
    }
}

/// macOS 표준 앱 폴더(config.md 「설정 화면: 프로필」). 홈 폴더를 모르면 `~/Applications` 는 뺀다.
pub fn standard_folders(home: Option<&Path>) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = [
        "/Applications",
        "/Applications/Utilities",
        "/System/Applications",
        "/System/Applications/Utilities",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect();
    if let Some(home) = home {
        folders.push(home.join("Applications"));
    }
    folders
}

/// 폴더들의 `.app` 을 읽는다. 읽지 못하는 폴더·앱(없는 폴더, 번들 ID 없는 `Info.plist`)은 건너뛴다.
pub fn read_apps(folders: &[PathBuf]) -> Vec<InstalledApp> {
    let mut apps = Vec::new();
    for folder in folders {
        for entry in children(folder) {
            if is_app(&entry) {
                apps.extend(read_app(&entry));
            } else if entry.is_dir() {
                apps.extend(
                    children(&entry)
                        .iter()
                        .filter(|p| is_app(p))
                        .filter_map(|p| read_app(p)),
                );
            }
        }
    }
    let mut seen = HashSet::new();
    apps.retain(|app| seen.insert(app.bundle_id.to_lowercase()));
    apps.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.bundle_id.cmp(&b.bundle_id))
    });
    apps
}

fn children(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    paths
}

fn is_app(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
        && path.is_dir()
}

fn read_app(app: &Path) -> Option<InstalledApp> {
    let info = plist::Value::from_file(app.join("Contents").join("Info.plist")).ok()?;
    let dict = info.as_dictionary()?;
    let text = |key: &str| {
        dict.get(key)
            .and_then(plist::Value::as_string)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let bundle_id = text("CFBundleIdentifier")?;
    let name = text("CFBundleDisplayName")
        .or_else(|| text("CFBundleName"))
        .or_else(|| {
            app.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })?;
    Some(InstalledApp { name, bundle_id })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plist(entries: &[(&str, &str)]) -> String {
        let body: String = entries
            .iter()
            .map(|(k, v)| format!("<key>{k}</key><string>{v}</string>"))
            .collect();
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>{body}</dict></plist>"#
        )
    }

    fn app(folder: &Path, name: &str, entries: &[(&str, &str)]) {
        let contents = folder.join(name).join("Contents");
        std::fs::create_dir_all(&contents).unwrap();
        std::fs::write(contents.join("Info.plist"), plist(entries)).unwrap();
    }

    fn names(apps: &[InstalledApp]) -> Vec<(&str, &str)> {
        apps.iter()
            .map(|a| (a.name.as_str(), a.bundle_id.as_str()))
            .collect()
    }

    /// 이름은 `CFBundleDisplayName` → `CFBundleName` → 파일 이름. 번들 ID 가 없는 앱은 뺀다.
    #[test]
    fn names_fall_back_from_display_name_to_bundle_name_to_file_name() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        app(
            root,
            "Slack.app",
            &[
                ("CFBundleIdentifier", "com.tinyspeck.slackmacgap"),
                ("CFBundleDisplayName", "Slack"),
                ("CFBundleName", "Slack Name"),
            ],
        );
        app(
            root,
            "KakaoTalk.app",
            &[
                ("CFBundleIdentifier", "com.kakao.KakaoTalkMac"),
                ("CFBundleName", "카카오톡"),
            ],
        );
        app(
            root,
            "Bare.app",
            &[("CFBundleIdentifier", "org.example.bare")],
        );
        app(root, "NoId.app", &[("CFBundleName", "No Id")]);
        // .app 이 아닌 폴더·파일은 앱이 아니다.
        std::fs::create_dir_all(root.join("Notes")).unwrap();
        std::fs::write(root.join("readme.txt"), "x").unwrap();
        let apps = read_apps(&[root.to_path_buf()]);
        assert_eq!(
            names(&apps),
            [
                ("Bare", "org.example.bare"),
                ("Slack", "com.tinyspeck.slackmacgap"),
                ("카카오톡", "com.kakao.KakaoTalkMac"),
            ]
        );
    }

    /// `.app` 이 아닌 하위 폴더는 한 단계까지 본다. 같은 번들 ID 는 하나만 남기고, 없는 폴더는 건너뛴다.
    #[test]
    fn one_level_of_subfolders_is_read_and_duplicates_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Applications");
        app(
            &root.join("Vendor"),
            "Tool.app",
            &[("CFBundleIdentifier", "com.vendor.tool")],
        );
        app(
            &root.join("Vendor").join("Deeper"),
            "Hidden.app",
            &[("CFBundleIdentifier", "com.vendor.hidden")],
        );
        app(
            &root.join("Utilities"),
            "Terminal.app",
            &[("CFBundleIdentifier", "com.apple.Terminal")],
        );
        let folders = [
            root.clone(),
            root.join("Utilities"),
            dir.path().join("missing"),
        ];
        let apps = read_apps(&folders);
        assert_eq!(
            names(&apps),
            [
                ("Terminal", "com.apple.Terminal"),
                ("Tool", "com.vendor.tool")
            ]
        );
    }

    /// 이진 `Info.plist` 도 읽는다(시스템 앱 대부분이 이진이다).
    #[test]
    fn binary_info_plists_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let contents = dir.path().join("Mail.app").join("Contents");
        std::fs::create_dir_all(&contents).unwrap();
        let mut dict = plist::Dictionary::new();
        dict.insert("CFBundleIdentifier".into(), "com.apple.mail".into());
        dict.insert("CFBundleDisplayName".into(), "Mail".into());
        plist::Value::Dictionary(dict)
            .to_file_binary(contents.join("Info.plist"))
            .unwrap();
        assert_eq!(
            names(&read_apps(&[dir.path().to_path_buf()])),
            [("Mail", "com.apple.mail")]
        );
    }

    #[test]
    fn standard_folders_are_the_five_in_the_design() {
        assert_eq!(
            standard_folders(Some(Path::new("/Users/me"))),
            [
                "/Applications",
                "/Applications/Utilities",
                "/System/Applications",
                "/System/Applications/Utilities",
                "/Users/me/Applications",
            ]
            .map(PathBuf::from)
        );
        assert_eq!(standard_folders(None).len(), 4);
    }

    #[test]
    fn debug_hides_names_and_ids() {
        let app = InstalledApp {
            name: "비밀 앱".into(),
            bundle_id: "com.secret.app".into(),
        };
        let printed = format!("{app:?}");
        assert!(
            !printed.contains("비밀") && !printed.contains("secret"),
            "{printed}"
        );
    }
}
