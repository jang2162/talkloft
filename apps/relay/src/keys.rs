//! 업스트림 API 키 참조(D-74 「업스트림과 라우팅」: 키는 `env:`·`file:` 참조만 받고 평문은 거부한다). 앱의
//! `SecretRef`(`keychain:`·`env:`)와 다르다 — 서버에는 OS 보안 저장소가 없고, 도커 시크릿은 파일로 온다.
//!
//! 오류 문구에는 참조 이름(변수 이름·파일 경로)만 싣고 값은 싣지 않는다. 평문 키가 잘못 들어와도 로그에 나가지 않는다.

use std::fmt;
use std::path::PathBuf;

use talkloft_llm::SecretString;

#[derive(Clone, PartialEq, Eq)]
pub enum KeyRef {
    /// 환경 변수 이름.
    Env(String),
    /// 파일 경로(도커 시크릿 `/run/secrets/<이름>`). 앞뒤 공백·줄바꿈은 뗀다.
    File(PathBuf),
}

impl fmt::Debug for KeyRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for KeyRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Env(name) => write!(f, "env:{name}"),
            Self::File(path) => write!(f, "file:{}", path.display()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyRefError {
    #[error(
        "API 키는 `env:<변수>` 또는 `file:<경로>` 참조만 쓸 수 있다. 평문 키는 거부한다 — 키는 환경 변수나 도커 시크릿 파일에 둔다"
    )]
    NotAReference,
    #[error(
        "릴레이에는 보안 저장소가 없다 — `keychain:` 대신 `env:<변수>` 또는 `file:<경로>` 를 쓴다"
    )]
    Keychain,
    #[error("`{prefix}` 뒤에 이름이 없다")]
    EmptyName { prefix: &'static str },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    #[error("환경 변수 `{0}` 이 없거나 비어 있다")]
    MissingEnv(String),
    #[error("키 파일 `{0}` 을 읽지 못했다")]
    Unreadable(String),
    #[error("키 파일 `{0}` 이 비어 있다")]
    EmptyFile(String),
}

impl KeyRef {
    pub fn parse(text: &str) -> Result<Self, KeyRefError> {
        if text.starts_with("keychain:") {
            return Err(KeyRefError::Keychain);
        }
        let (prefix, name, make): (_, _, fn(&str) -> Self) =
            if let Some(name) = text.strip_prefix("env:") {
                ("env:", name, |n| Self::Env(n.to_owned()))
            } else if let Some(name) = text.strip_prefix("file:") {
                ("file:", name, |n| Self::File(PathBuf::from(n)))
            } else {
                return Err(KeyRefError::NotAReference);
            };
        let name = name.trim();
        if name.is_empty() {
            return Err(KeyRefError::EmptyName { prefix });
        }
        Ok(make(name))
    }

    /// 키 값을 읽는다. 릴레이는 시작할 때(그리고 `SIGHUP` 으로 설정을 다시 읽을 때) 한 번 읽는다.
    pub fn resolve(&self) -> Result<SecretString, KeyError> {
        match self {
            Self::Env(name) => match std::env::var(name) {
                Ok(value) if !value.trim().is_empty() => Ok(SecretString::from(value.trim())),
                _ => Err(KeyError::MissingEnv(name.clone())),
            },
            Self::File(path) => {
                let shown = path.display().to_string();
                let text = std::fs::read_to_string(path)
                    .map_err(|_| KeyError::Unreadable(shown.clone()))?;
                let key = text.trim();
                if key.is_empty() {
                    return Err(KeyError::EmptyFile(shown));
                }
                Ok(SecretString::from(key))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use talkloft_llm::SecretString;

    fn expose(s: &SecretString) -> String {
        secrecy::ExposeSecret::expose_secret(s).to_owned()
    }

    #[test]
    fn only_env_and_file_references_are_accepted() {
        assert_eq!(
            KeyRef::parse("env:OPENAI_KEY"),
            Ok(KeyRef::Env("OPENAI_KEY".into()))
        );
        assert_eq!(
            KeyRef::parse("file:/run/secrets/anthropic"),
            Ok(KeyRef::File("/run/secrets/anthropic".into()))
        );
        assert_eq!(KeyRef::parse("keychain:openai"), Err(KeyRefError::Keychain));
        assert_eq!(
            KeyRef::parse("sk-PLAINTEXT-KEY"),
            Err(KeyRefError::NotAReference)
        );
        assert_eq!(
            KeyRef::parse("env: "),
            Err(KeyRefError::EmptyName { prefix: "env:" })
        );
        // 평문 키는 오류 문구에 나가지 않는다.
        let shown = KeyRef::parse("sk-PLAINTEXT-KEY").unwrap_err().to_string();
        assert!(!shown.contains("PLAINTEXT"), "{shown}");
    }

    #[test]
    fn file_keys_are_trimmed_and_empty_files_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("key");
        std::fs::write(&path, "  secret-value\n").unwrap();
        let key = KeyRef::File(path.clone()).resolve().unwrap();
        assert_eq!(expose(&key), "secret-value");
        std::fs::write(&path, "\n").unwrap();
        assert!(matches!(
            KeyRef::File(path).resolve(),
            Err(KeyError::EmptyFile(_))
        ));
        assert!(matches!(
            KeyRef::File(dir.path().join("missing")).resolve(),
            Err(KeyError::Unreadable(_))
        ));
    }
}
