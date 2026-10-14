use std::path::PathBuf;

use crate::manifest::ManifestError;
use crate::score::ItemKey;

#[derive(Debug, thiserror::Error)]
pub enum EvalError {
    #[error(transparent)]
    Manifest(#[from] ManifestError),
    #[error("`{path}`에 접근할 수 없다: {source}", path = path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// JSONL 한 줄이 형식에 맞지 않는다. 메시지에 줄 내용은 싣지 않는다(받아쓴 텍스트일 수 있다).
    #[error("{line}번째 줄: {message}")]
    Jsonl { line: usize, message: String },
    #[error("발화 `{0}`가 매니페스트에 없다")]
    UnknownItem(String),
    #[error("{0}가 두 번 나온다")]
    DuplicateOutput(ItemKey),
    #[error("실행 폴더 `{}`가 이미 있다", .0.display())]
    RunExists(PathBuf),
}

impl EvalError {
    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

/// serde 오류 메시지에서 값을 지운다. `invalid type: string "받아쓴 문장", expected ...` 처럼
/// serde 는 틀린 값을 메시지에 그대로 싣는다. 값 종류(`string`)만 남긴다.
pub(crate) fn redact_serde_message(message: &str) -> String {
    for prefix in ["invalid type: ", "invalid value: "] {
        if let Some(rest) = message.strip_prefix(prefix)
            && let Some(expected) = rest.find(", expected")
        {
            let kind = rest[..expected]
                .split_whitespace()
                .next()
                .unwrap_or("value");
            return format!("{prefix}{kind}{}", &rest[expected..]);
        }
    }
    message.to_owned()
}

#[cfg(test)]
mod tests {
    use super::redact_serde_message;

    #[test]
    fn redacts_values_from_serde_messages() {
        assert_eq!(
            redact_serde_message(
                "invalid type: string \"비밀 문장\", expected struct StageTexts at line 1 column 30"
            ),
            "invalid type: string, expected struct StageTexts at line 1 column 30"
        );
        assert_eq!(
            redact_serde_message("invalid type: integer `3`, expected a string"),
            "invalid type: integer, expected a string"
        );
        assert_eq!(
            redact_serde_message("missing field `id`"),
            "missing field `id`"
        );
    }
}
