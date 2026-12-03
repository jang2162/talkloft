//! 설정 창 「정보」(distribution.md 「라이선스 고지」): 앱 판과, 번들에 실린 라이선스 고지 원문.
//!
//! 고지 파일은 출시 번들 설정(`tauri.bundle.conf.json` 의 `bundle.resources`)이 `Contents/Resources/notices/` 에 넣는다.
//! 화면은 [`NoticeId`] 로만 고르고 경로를 보내지 않는다 — 이 명령이 리소스 폴더 밖 파일을 읽을 길이 없다.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::commands::{CommandError, CommandResult};

/// 번들에 실린 고지. 차례가 화면에 보이는 차례다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum NoticeId {
    /// 저장소에 복사해 넣은 코드(Handy)와 Silero VAD·opus-rs·ONNX Runtime 의 고지(`THIRD_PARTY_NOTICES.md`).
    ThirdParty,
    /// ONNX Runtime 1.24.2 `LICENSE`(MIT).
    OnnxRuntimeLicense,
    /// ONNX Runtime 1.24.2 `ThirdPartyNotices.txt`(정적으로 들어간 protobuf·abseil 등).
    OnnxRuntimeNotices,
    /// Cargo 의존 목록(`notices/cargo-licenses.txt`, `scripts/gen-licenses.sh`).
    CargoLicenses,
    /// 화면 코드의 npm 의존 목록(`notices/npm-licenses.txt`).
    NpmLicenses,
}

impl NoticeId {
    pub const ALL: [NoticeId; 5] = [
        Self::ThirdParty,
        Self::OnnxRuntimeLicense,
        Self::OnnxRuntimeNotices,
        Self::CargoLicenses,
        Self::NpmLicenses,
    ];

    /// 번들 안 `notices/` 아래 파일 이름(`scripts/check-bundle-notices.sh` 의 표와 같다).
    pub fn file_name(self) -> &'static str {
        match self {
            Self::ThirdParty => "THIRD_PARTY_NOTICES.md",
            Self::OnnxRuntimeLicense => "onnxruntime-LICENSE.txt",
            Self::OnnxRuntimeNotices => "onnxruntime-ThirdPartyNotices.txt",
            Self::CargoLicenses => "cargo-licenses.txt",
            Self::NpmLicenses => "npm-licenses.txt",
        }
    }

    /// 저장소 안 원본(저장소 루트 기준). 개발 실행(`tauri dev`)은 번들 리소스가 없어 이것을 읽는다.
    pub fn repo_source(self) -> &'static str {
        match self {
            Self::ThirdParty => "THIRD_PARTY_NOTICES.md",
            Self::OnnxRuntimeLicense => {
                "apps/android/app/src/main/assets/notices/onnxruntime-LICENSE.txt"
            }
            Self::OnnxRuntimeNotices => {
                "apps/android/app/src/main/assets/notices/onnxruntime-ThirdPartyNotices.txt"
            }
            Self::CargoLicenses => "notices/cargo-licenses.txt",
            Self::NpmLicenses => "notices/npm-licenses.txt",
        }
    }
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct AboutView {
    /// 앱 판(Cargo 작업 공간 판, 앱·CLI 가 같다).
    pub version: String,
    pub notices: Vec<NoticeId>,
}

/// 리소스 폴더(번들의 `Contents/Resources`)에서 고지를 읽는다. 없으면 [`CommandError::NoticeMissing`].
pub fn read_notice(resource_dir: Option<&Path>, id: NoticeId) -> CommandResult<String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = resource_dir {
        candidates.push(dir.join("notices").join(id.file_name()));
    }
    // 개발 빌드만 저장소 원본으로 물러선다. 출시 빌드는 번들에 실린 것만 보인다(빠졌으면 빠졌다고 보이게).
    if cfg!(debug_assertions) {
        candidates.push(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../..")
                .join(id.repo_source()),
        );
    }
    for path in candidates {
        match std::fs::read_to_string(&path) {
            Ok(text) => return Ok(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            // 경로에는 사용자 이름이 들 수 있어 로그에 남기지 않는다(logging.md 「구현 규칙」).
            Err(_) => {
                tracing::warn!(notice = ?id, "license notice unreadable");
                return Err(CommandError::NoticeMissing);
            }
        }
    }
    tracing::warn!(notice = ?id, "license notice missing from the bundle");
    Err(CommandError::NoticeMissing)
}

#[tauri::command]
#[specta::specta]
pub fn about_view() -> AboutView {
    AboutView {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        notices: NoticeId::ALL.to_vec(),
    }
}

/// 고지 원문 하나. 큰 것(ONNX Runtime 고지 약 320 KB, Cargo 목록 약 380 KB)도 있어 화면이 펼칠 때만 부른다.
#[tauri::command]
#[specta::specta]
pub async fn license_notice(app: AppHandle, id: NoticeId) -> CommandResult<String> {
    let resource_dir = app.path().resource_dir().ok();
    tauri::async_runtime::spawn_blocking(move || read_notice(resource_dir.as_deref(), id))
        .await
        .map_err(|e| CommandError::Internal.logged(e))?
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUNDLE_CONF: &str = include_str!("../tauri.bundle.conf.json");

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
    }

    /// 화면이 고를 수 있는 고지는 모두 출시 번들 설정이 `notices/<이름>` 으로 싣는다 — 그 원본이 이 표의 원본이다.
    #[test]
    fn every_notice_is_mapped_into_the_bundle_from_its_repo_source() {
        let conf: serde_json::Value = serde_json::from_str(BUNDLE_CONF).unwrap();
        let resources = conf["bundle"]["resources"]
            .as_object()
            .expect("bundle.resources map");
        let src_tauri = Path::new(env!("CARGO_MANIFEST_DIR"));
        for id in NoticeId::ALL {
            let target = format!("notices/{}", id.file_name());
            let (from, _) = resources
                .iter()
                .find(|(_, to)| to.as_str() == Some(&target))
                .unwrap_or_else(|| {
                    panic!("{target} is not in tauri.bundle.conf.json bundle.resources")
                });
            let mapped = src_tauri.join(from).canonicalize().unwrap();
            assert_eq!(
                mapped,
                repo_root().join(id.repo_source()).canonicalize().unwrap(),
                "{target}"
            );
        }
    }

    /// 데스크톱 앱이 실제로 링크하는 ONNX Runtime 판: `Cargo.lock` 의 `ort-sys` 가 받는 pyke 미리 빌드본(`dist.txt` 의
    /// `aarch64-apple-darwin` 줄의 `ms@<판>`). 크레이트 소스는 빌드가 이미 받아 둔 cargo 레지스트리에서 읽는다.
    fn linked_onnx_runtime_version() -> String {
        let lock = std::fs::read_to_string(repo_root().join("Cargo.lock")).unwrap();
        let ort_sys = lock
            .split("[[package]]")
            .find(|p| p.contains("\nname = \"ort-sys\"\n"))
            .and_then(|p| p.lines().find_map(|l| l.strip_prefix("version = \"")))
            .and_then(|v| v.strip_suffix('"'))
            .expect("Cargo.lock 에 ort-sys 가 없다")
            .to_owned();
        let cargo_home = std::env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap()).join(".cargo"));
        let dist = std::fs::read_dir(cargo_home.join("registry/src"))
            .unwrap()
            .map(|e| {
                e.unwrap()
                    .path()
                    .join(format!("ort-sys-{ort_sys}/build/download/dist.txt"))
            })
            .find(|p| p.is_file())
            .unwrap_or_else(|| {
                panic!("ort-sys-{ort_sys} 의 dist.txt 를 cargo 레지스트리에서 찾지 못했다")
            });
        let dist = std::fs::read_to_string(dist).unwrap();
        let line = dist
            .lines()
            .find(|l| l.starts_with("none\taarch64-apple-darwin\t"))
            .expect("dist.txt 에 aarch64-apple-darwin 줄이 없다");
        line.split("ms@")
            .nth(1)
            .and_then(|r| r.split('/').next())
            .unwrap()
            .to_owned()
    }

    /// 고지의 판(화면 문구·번들 검사·`THIRD_PARTY_NOTICES.md`·Android 판 파일)이 실제로 링크하는 ONNX Runtime 판과 같다.
    /// `ort` 를 올려 판이 바뀌면 여기서 실패한다 — 고지 원문(자산 두 파일)과 sha256 을 새 판으로 바꾸고 이 문구들을 함께 고친다.
    #[test]
    fn the_onnx_runtime_notice_matches_the_linked_version() {
        let version = linked_onnx_runtime_version();
        let root = repo_root();
        let read = |rel: &str| std::fs::read_to_string(root.join(rel)).unwrap();
        for (file, expected) in [
            (
                "apps/desktop/ui/src/i18n/ko/settings/about.ts",
                format!("ONNX Runtime {version} 라이선스"),
            ),
            (
                "apps/desktop/ui/src/i18n/ko/settings/about.ts",
                format!("ONNX Runtime {version} 제3자 고지"),
            ),
            (
                "apps/desktop/ui/src/i18n/en/settings/about.ts",
                format!("ONNX Runtime {version} license"),
            ),
            (
                "apps/desktop/ui/src/i18n/en/settings/about.ts",
                format!("ONNX Runtime {version} third-party notices"),
            ),
            (
                "apps/desktop/src-tauri/src/about.rs",
                format!("ONNX Runtime {version} `LICENSE`"),
            ),
            (
                "apps/desktop/src-tauri/src/about.rs",
                format!("ONNX Runtime {version} `ThirdPartyNotices.txt`"),
            ),
            (
                "scripts/check-bundle-notices.sh",
                format!("ONNX Runtime {version} 원문의 sha256"),
            ),
            ("THIRD_PARTY_NOTICES.md", format!("(태그 `v{version}`)")),
            (
                "scripts/onnxruntime-android.env",
                format!("\nORT_VERSION={version}\n"),
            ),
        ] {
            assert!(
                read(file).contains(&expected),
                "{file} 에 `{expected}` 가 없다(링크하는 ONNX Runtime 은 {version})"
            );
        }
    }

    #[test]
    fn reads_a_notice_from_the_bundle_resources() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("notices")).unwrap();
        std::fs::write(
            dir.path().join("notices/cargo-licenses.txt"),
            "bundled list",
        )
        .unwrap();
        assert_eq!(
            read_notice(Some(dir.path()), NoticeId::CargoLicenses).unwrap(),
            "bundled list"
        );
    }

    /// 시험은 개발 빌드라 번들에 없으면 저장소 원본으로 물러선다. 원본이 실제로 있고 내용이 맞는지도 함께 본다.
    #[test]
    fn a_dev_build_falls_back_to_the_repo_source() {
        let dir = tempfile::tempdir().unwrap();
        let text = read_notice(Some(dir.path()), NoticeId::OnnxRuntimeLicense).unwrap();
        assert!(
            text.contains("Copyright (c) Microsoft Corporation"),
            "{text}"
        );
        for id in NoticeId::ALL {
            assert!(!read_notice(None, id).unwrap().is_empty(), "{id:?}");
        }
    }
}
