//! STT·LLM 제공자가 함께 쓰는 오류 분류 (providers.md 「체인과 폴백」).

use std::fmt;

use serde::Serialize;

/// 제공자 호출 한 건의 실패. 체인은 분류만 보고 다음 동작을 정한다.
///
/// 설명 문자열(`detail`)은 로그와 트레이스에 그대로 남는다. HTTP 상태 코드, 엔진 종료 코드처럼
/// 메타데이터만 넣고 요청·응답 본문이나 API 키를 넣지 않는다(D-24).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    /// 제공자별 타임아웃이나 남은 발화 예산을 넘었다. 다음 제공자로 간다.
    #[error("timeout")]
    Timeout,
    /// 연결 실패, HTTP 5xx·429, 엔진 워커 중단. 같은 발화 안에서 재시도하지 않고 다음 제공자로 간다.
    #[error("unavailable: {detail}")]
    Unavailable { detail: String },
    /// HTTP 401·403, 키 없음. 다음 제공자로 가고, 사용자 알림은 runtime 이 한 번만 띄운다.
    #[error("auth: {detail}")]
    Auth { detail: String },
    /// 빈 응답, 출력 검사 실패(D-12). 다음 제공자로 간다.
    #[error("invalid output: {detail}")]
    InvalidOutput { detail: String },
    /// 취소 단축키. 체인은 즉시 멈추고 아무것도 내지 않는다.
    #[error("cancelled")]
    Cancelled,
}

impl ProviderError {
    pub fn unavailable(detail: impl Into<String>) -> Self {
        Self::Unavailable {
            detail: detail.into(),
        }
    }

    pub fn auth(detail: impl Into<String>) -> Self {
        Self::Auth {
            detail: detail.into(),
        }
    }

    pub fn invalid_output(detail: impl Into<String>) -> Self {
        Self::InvalidOutput {
            detail: detail.into(),
        }
    }

    /// 설명 문자열. 시간 초과·취소에는 없다. 메타데이터뿐이라(위 타입 설명) 트레이스·평가 기록에 남겨도 된다.
    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Unavailable { detail }
            | Self::Auth { detail }
            | Self::InvalidOutput { detail } => Some(detail),
            Self::Timeout | Self::Cancelled => None,
        }
    }

    pub fn kind(&self) -> ErrorKind {
        match self {
            Self::Timeout => ErrorKind::Timeout,
            Self::Unavailable { .. } => ErrorKind::Unavailable,
            Self::Auth { .. } => ErrorKind::Auth,
            Self::InvalidOutput { .. } => ErrorKind::InvalidOutput,
            Self::Cancelled => ErrorKind::Cancelled,
        }
    }
}

/// [`ProviderError`] 의 분류만. 로그·트레이스·`llm_skipped_reason` 에 쓰는 이름이 여기서 나온다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Timeout,
    Unavailable,
    Auth,
    InvalidOutput,
    Cancelled,
}

impl ErrorKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Timeout => "timeout",
            Self::Unavailable => "unavailable",
            Self::Auth => "auth",
            Self::InvalidOutput => "invalid_output",
            Self::Cancelled => "cancelled",
        }
    }
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
