//! 매니페스트 (evaluation.md 「매니페스트」, 기본 자리 `eval/manifest.yaml` — 저장소 밖 개인 파일, D-83).

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use talkloft_core::Sensitive;

use crate::yaml::{self, YamlError};

/// 이 크레이트가 읽는 매니페스트 형식 버전.
pub const MANIFEST_VERSION: u32 = 1;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub version: u32,
    pub items: Vec<ManifestItem>,
}

/// 발화 하나의 정보와 정답.
///
/// 모르는 키는 오류다. 오타 난 키(`keep_koran`)를 경고로 넘기면 그 발화의 지표가 빈 목록으로
/// 계산돼 조용히 좋아 보인다.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestItem {
    pub id: String,
    pub category: String,
    pub profile: String,
    pub split: Split,
    pub audio: AudioFiles,
    /// 녹음 전에는 `null`.
    #[serde(default)]
    pub duration_ms: Option<u64>,
    /// 말한 그대로. 녹음 전에는 `null`.
    #[serde(default, with = "crate::sensitive_serde")]
    pub verbatim: Option<Sensitive<String>>,
    /// 원하는 최종 결과. 녹음 전에는 `null`.
    #[serde(default, with = "crate::sensitive_serde")]
    pub expected: Option<Sensitive<String>>,
    #[serde(default)]
    pub terms: Vec<String>,
    #[serde(default)]
    pub keep_korean: Vec<String>,
    #[serde(default)]
    pub note: Option<String>,
}

// 정답 문장은 `Sensitive` 의 Debug 로 가려지고, 나머지는 메타데이터라 그대로 찍는다.
impl fmt::Debug for ManifestItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ManifestItem")
            .field("id", &self.id)
            .field("category", &self.category)
            .field("profile", &self.profile)
            .field("split", &self.split)
            .field("audio", &self.audio)
            .field("duration_ms", &self.duration_ms)
            .field("verbatim", &self.verbatim)
            .field("expected", &self.expected)
            .field("terms", &self.terms)
            .field("keep_korean", &self.keep_korean)
            .field("note", &self.note)
            .finish()
    }
}

impl ManifestItem {
    /// 그 마이크의 녹음 파일 이름(오디오 폴더 `TALKLOFT_EVAL_AUDIO` 기준 상대 경로).
    pub fn audio_file(&self, mic: Mic) -> Option<&str> {
        match mic {
            Mic::Builtin => Some(&self.audio.builtin),
            Mic::Usb => self.audio.usb.as_deref(),
        }
    }
}

/// `builtin` 은 기준이라 필수, `usb` 는 참고라 선택(evaluation.md 「마이크 비교」).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioFiles {
    pub builtin: String,
    #[serde(default)]
    pub usb: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Split {
    Dev,
    Holdout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mic {
    Builtin,
    Usb,
}

impl fmt::Display for Mic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Mic::Builtin => "builtin",
            Mic::Usb => "usb",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitFilter {
    Dev,
    Holdout,
    All,
}

impl SplitFilter {
    pub fn includes(self, split: Split) -> bool {
        matches!(
            (self, split),
            (SplitFilter::All, _)
                | (SplitFilter::Dev, Split::Dev)
                | (SplitFilter::Holdout, Split::Holdout)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MicFilter {
    Builtin,
    Usb,
    All,
}

impl MicFilter {
    pub fn includes(self, mic: Mic) -> bool {
        matches!(
            (self, mic),
            (MicFilter::All, _) | (MicFilter::Builtin, Mic::Builtin) | (MicFilter::Usb, Mic::Usb)
        )
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    /// 파일이 없다. 개인 평가 매니페스트는 저장소에 들어 있지 않으므로(D-83) 새 체크아웃에서 흔히 만난다.
    #[error(
        "매니페스트 `{path}`가 없습니다. 평가 매니페스트는 저장소에 들어 있지 않습니다. `eval/manifest.example.yaml`을 복사해 녹음한 발화의 정답으로 채워 이 위치에 두거나, 다른 위치의 파일을 `--manifest`로 지정하세요(eval/README.md ‘매니페스트’)",
        path = path.display()
    )]
    NotFound { path: PathBuf },
    #[error("`{path}`를 읽을 수 없습니다: {source}", path = path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("YAML 문법 오류 ({line}줄 {column}열): {message}")]
    Syntax {
        line: usize,
        column: usize,
        message: String,
    },
    #[error("`{path}`: {message}")]
    Invalid { path: String, message: String },
    #[error("매니페스트 버전 {0}은 읽을 수 없습니다 (읽을 수 있는 버전: {MANIFEST_VERSION})")]
    UnsupportedVersion(u64),
    #[error("발화 ID `{0}`가 두 번 나옵니다")]
    DuplicateId(String),
}

impl Manifest {
    pub fn load(path: &Path) -> Result<Self, ManifestError> {
        let text = std::fs::read_to_string(path).map_err(|source| {
            if source.kind() == std::io::ErrorKind::NotFound {
                ManifestError::NotFound {
                    path: path.to_path_buf(),
                }
            } else {
                ManifestError::Io {
                    path: path.to_path_buf(),
                    source,
                }
            }
        })?;
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let value = yaml::parse(text).map_err(|e| match e {
            YamlError::Syntax {
                line,
                column,
                message,
            } => ManifestError::Syntax {
                line,
                column,
                message,
            },
            YamlError::Invalid { path, message } => ManifestError::Invalid { path, message },
        })?;

        // 형식이 다른 버전이면 키 오류보다 버전 오류가 원인이다.
        match value.get("version").and_then(|v| v.as_u64()) {
            Some(v) if v == u64::from(MANIFEST_VERSION) => {}
            Some(v) => return Err(ManifestError::UnsupportedVersion(v)),
            None => {}
        }

        let manifest: Manifest =
            serde_path_to_error::deserialize(value).map_err(|e| ManifestError::Invalid {
                path: e.path().to_string(),
                message: crate::error::redact_serde_message(&e.inner().to_string()),
            })?;

        let mut seen = HashSet::new();
        for item in &manifest.items {
            if !seen.insert(item.id.as_str()) {
                return Err(ManifestError::DuplicateId(item.id.clone()));
            }
        }
        Ok(manifest)
    }

    pub fn get(&self, id: &str) -> Option<&ManifestItem> {
        self.items.iter().find(|item| item.id == id)
    }

    /// 그 split 의 발화를 매니페스트 순서대로.
    pub fn select(&self, split: SplitFilter) -> impl Iterator<Item = &ManifestItem> {
        self.items
            .iter()
            .filter(move |item| split.includes(item.split))
    }
}
