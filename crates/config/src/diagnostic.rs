//! 설정 오류·경고와 그 위치(파일, 줄·열, 키 경로).
//!
//! 메시지에는 키 이름·제공자 ID·열거값 같은 구조 정보만 담는다. 사용자가 쓴 값(지시문, 예시
//! 문장, API 키 등)을 그대로 옮기지 않는다 — 진단은 알림과 로그로 나가기 때문이다(구현 안내
//! 규칙 3).

use std::fmt;
use std::path::PathBuf;

/// 키 경로의 한 마디.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Segment {
    Key(String),
    Index(usize),
}

/// `profiles[2].match.app` 같은 키 경로. 빈 경로는 파일 최상위다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyPath(Vec<Segment>);

impl KeyPath {
    pub fn root() -> Self {
        Self::default()
    }

    pub fn key(&self, key: impl Into<String>) -> Self {
        let mut segments = self.0.clone();
        segments.push(Segment::Key(key.into()));
        Self(segments)
    }

    pub fn index(&self, index: usize) -> Self {
        let mut segments = self.0.clone();
        segments.push(Segment::Index(index));
        Self(segments)
    }

    pub fn segments(&self) -> &[Segment] {
        &self.0
    }

    pub fn is_root(&self) -> bool {
        self.0.is_empty()
    }

    pub fn parent(&self) -> Option<Self> {
        let (_, rest) = self.0.split_last()?;
        Some(Self(rest.to_vec()))
    }

    /// `"stt.providers.local"`처럼 점으로 이은 문자열에서 만든다. 시험과 상수용이다.
    pub fn parse(dotted: &str) -> Self {
        let mut path = Self::root();
        for part in dotted.split('.').filter(|part| !part.is_empty()) {
            let (key, mut rest) = match part.find('[') {
                Some(at) => (&part[..at], &part[at..]),
                None => (part, ""),
            };
            if !key.is_empty() {
                path = path.key(key);
            }
            while let Some(stripped) = rest.strip_prefix('[') {
                let end = stripped.find(']').unwrap_or(stripped.len());
                if let Ok(index) = stripped[..end].parse() {
                    path = path.index(index);
                }
                rest = stripped.get(end + 1..).unwrap_or("");
            }
        }
        path
    }
}

impl fmt::Display for KeyPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, segment) in self.0.iter().enumerate() {
            match segment {
                Segment::Index(index) => write!(f, "[{index}]")?,
                Segment::Key(key) => {
                    let plain = !key.is_empty()
                        && key
                            .chars()
                            .all(|c| c.is_alphanumeric() || c == '_' || c == '-');
                    match (plain, i) {
                        (true, 0) => write!(f, "{key}")?,
                        (true, _) => write!(f, ".{key}")?,
                        (false, _) => write!(f, "[{key:?}]")?,
                    }
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

/// 부르는 쪽이 골라서 다루는 진단의 종류. 문구를 비교해 가르지 않게 한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticKind {
    General,
    /// `preview_once`·`finish_recording` 이 다른 단축키에 져서 쓰이지 않는다([`crate::ConfigSet::yielded_hotkeys`]).
    YieldedHotkey,
}

/// 1부터 세는 줄과 열.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Location {
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub kind: DiagnosticKind,
    pub file: PathBuf,
    /// 파일을 읽지 못했거나 위치를 모르면 없다.
    pub location: Option<Location>,
    pub path: KeyPath,
    pub message: String,
}

impl Diagnostic {
    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.file.display())?;
        if let Some(location) = self.location {
            write!(f, ":{}:{}", location.line, location.column)?;
        }
        let severity = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        write!(f, ": {severity}: ")?;
        if !self.path.is_root() {
            write!(f, "{}: ", self.path)?;
        }
        write!(f, "{}", self.message)
    }
}

/// 진단 여러 개. 검증은 한 번에 모아 보고한다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Diagnostics(pub Vec<Diagnostic>);

impl Diagnostics {
    pub fn errors(&self) -> impl Iterator<Item = &Diagnostic> {
        self.0.iter().filter(|d| d.is_error())
    }

    pub fn warnings(&self) -> impl Iterator<Item = &Diagnostic> {
        self.0.iter().filter(|d| !d.is_error())
    }

    pub fn has_errors(&self) -> bool {
        self.0.iter().any(Diagnostic::is_error)
    }
}

impl fmt::Display for Diagnostics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, diagnostic) in self.0.iter().enumerate() {
            if i > 0 {
                writeln!(f)?;
            }
            write!(f, "{diagnostic}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Diagnostics {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_path_displays_indices_in_brackets() {
        let path = KeyPath::root()
            .key("profiles")
            .index(2)
            .key("match")
            .key("app");
        assert_eq!(path.to_string(), "profiles[2].match.app");
    }

    #[test]
    fn key_path_quotes_keys_with_dots() {
        let path = KeyPath::root().key("prices").key("a.b");
        assert_eq!(path.to_string(), "prices[\"a.b\"]");
    }

    #[test]
    fn key_path_parse_round_trips() {
        let text = "profiles[2].match.window_title[0]";
        assert_eq!(KeyPath::parse(text).to_string(), text);
    }

    #[test]
    fn diagnostic_display_has_file_line_column_and_path() {
        let diagnostic = Diagnostic {
            severity: Severity::Error,
            kind: DiagnosticKind::General,
            file: PathBuf::from("profiles.yaml"),
            location: Some(Location { line: 7, column: 5 }),
            path: KeyPath::parse("profiles[2].match"),
            message: "boom".into(),
        };
        assert_eq!(
            diagnostic.to_string(),
            "profiles.yaml:7:5: error: profiles[2].match: boom"
        );
    }
}
