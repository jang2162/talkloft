use std::path::PathBuf;

use crate::manifest::ManifestError;
use crate::score::ItemKey;

#[derive(Debug, thiserror::Error)]
pub enum EvalError {
    #[error(transparent)]
    Manifest(#[from] ManifestError),
    #[error("`{path}`에 접근할 수 없습니다: {source}", path = path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// JSONL 한 줄이 형식에 맞지 않는다. 메시지에 줄 내용은 싣지 않는다(받아쓴 텍스트일 수 있다).
    #[error("{line}번째 줄: {message}")]
    Jsonl { line: usize, message: String },
    #[error("발화 `{0}`가 매니페스트에 없습니다")]
    UnknownItem(String),
    #[error("{0}가 두 번 나옵니다")]
    DuplicateOutput(ItemKey),
    #[error("실행 폴더 `{}`가 이미 있습니다", .0.display())]
    RunExists(PathBuf),
    /// 평가 오디오를 읽을 수 없거나 형식이 다르다.
    #[error("`{path}`: {message}", path = path.display())]
    Audio { path: PathBuf, message: String },
    /// 매니페스트 원문을 고칠 수 없다(`talkloft eval durations`). 메시지에는 발화 ID 만 넣는다.
    #[error("매니페스트를 수정할 수 없습니다: {0}")]
    ManifestEdit(String),
    /// 설정·제공자 준비 실패. 메시지에는 설정 이름·경로 같은 메타데이터만 넣는다.
    #[error("{0}")]
    Pipeline(String),
}

impl EvalError {
    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

/// serde 오류 메시지에서 값을 지운다. serde 는 틀린 값을 메시지에 그대로 싣고
/// (`invalid type: string "받아쓴 문장", expected ...`), 그 값은 받아쓴 텍스트나 정답일 수 있다.
///
/// 아는 형식만 남기고 나머지는 통째로 버린다. 문자열을 고쳐 쓰는 방식은 모르는 형식에서 값을 흘린다.
pub(crate) fn redact_serde_message(message: &str) -> String {
    // `<앞말><값>, expected <스키마>`. 스키마 쪽에는 ", expected" 가 없으므로 마지막 것이 구분자다 —
    // 첫 것을 잡으면 값 안의 ", expected" 에 걸려 그 뒤 값이 남는다.
    for (prefix, keep_kind) in [
        ("invalid type: ", true),
        ("invalid value: ", true),
        ("unknown variant ", false),
    ] {
        if let Some(rest) = message.strip_prefix(prefix)
            && let Some(sep) = rest.rfind(", expected")
        {
            let head = if keep_kind {
                let kind = rest.split_whitespace().next().unwrap_or("value");
                format!("{prefix}{}", kind.trim_end_matches(','))
            } else {
                prefix.trim_end().to_owned()
            };
            return format!("{head}{}", &rest[sep..]);
        }
    }
    // 키 이름과 길이만 싣는 형식. 키는 사람이 쓴 설정 이름이지 내용이 아니다.
    let safe = [
        "missing field ",
        "unknown field ",
        "duplicate field ",
        "invalid length ",
    ];
    if safe.iter().any(|p| message.starts_with(p)) {
        return message.to_owned();
    }
    "형식에 맞지 않는 값".to_owned()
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
        assert_eq!(
            redact_serde_message("invalid type: string \"비밀, expected 카나리아\", expected u64"),
            "invalid type: string, expected u64"
        );
        assert_eq!(
            redact_serde_message("unknown variant `카나리아`, expected `builtin` or `usb`"),
            "unknown variant, expected `builtin` or `usb`"
        );
        assert_eq!(
            redact_serde_message("카나리아 custom"),
            "형식에 맞지 않는 값"
        );
    }
}
