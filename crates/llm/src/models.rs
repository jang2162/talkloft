//! OpenAI 호환 서버의 모델 목록(`GET {base_url}/models`). 설정 화면 「정리 방식」의 「찾기」와 로컬 모델 고르기가
//! 쓴다(config.md 「설정 화면: 정리 방식(LLM)」).
//!
//! 응답 본문에서 모델 ID(`data[].id`) 말고는 읽지 않는다. 오류는 이유의 분류만 낸다 — 주소(`user:pass@`)·응답
//! 본문·`reqwest` 오류 문구는 옮기지 않는다(D-24). 요청은 사용자가 「찾기」를 누르거나 주소를 저장했을 때만 보낸다
//! (구현 안내 규칙 11). 부르는 쪽이 그것을 지킨다.

use std::time::Duration;

use reqwest::StatusCode;
use serde::Deserialize;

use crate::http;

/// 응답 본문을 이만큼까지만 읽는다. 모델 수백 개의 목록도 수십 KB 다.
const MAX_LIST_BYTES: usize = 1024 * 1024;

/// 모델 목록을 받지 못한 이유. 문구는 분류뿐이다(주소·본문 없음).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ListModelsError {
    #[error("주소가 올바른 http(s) 주소가 아닙니다")]
    InvalidUrl,
    #[error("시간 안에 응답하지 않았습니다")]
    Timeout,
    #[error("연결하지 못했습니다")]
    Connect,
    #[error("http {0}")]
    Status(u16),
    #[error("요청이 실패했습니다")]
    Request,
    #[error("모델 목록이 아닌 응답입니다")]
    Malformed,
    #[error("응답이 너무 큽니다")]
    TooLarge,
}

impl ListModelsError {
    /// 로그에 남기는 분류 이름. 값(주소 등)은 없다.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::InvalidUrl => "invalid_url",
            Self::Timeout => "timeout",
            Self::Connect => "connect",
            Self::Status(_) => "status",
            Self::Request => "request",
            Self::Malformed => "malformed",
            Self::TooLarge => "too_large",
        }
    }
}

#[derive(Deserialize)]
struct ModelList {
    data: Vec<ModelEntry>,
}

#[derive(Deserialize)]
struct ModelEntry {
    id: String,
}

/// `base_url`(버전 경로까지, `http://localhost:11434/v1`)의 `models` 를 읽어 모델 ID 를 서버가 준 순서대로 돌려준다.
/// 임베딩 모델처럼 정리에 쓸 수 없는 것도 거르지 않는다. `timeout` 은 연결부터 본문을 다 읽기까지다.
pub async fn list_models(
    base_url: &str,
    timeout: Duration,
) -> Result<Vec<String>, ListModelsError> {
    let base = http::base_url(base_url).map_err(|_| ListModelsError::InvalidUrl)?;
    let endpoint = http::endpoint(&base, "models").map_err(|_| ListModelsError::InvalidUrl)?;
    let client = http::client(http::is_loopback(&base)).map_err(|_| ListModelsError::Request)?;
    let call = async {
        let mut response = client.get(endpoint).send().await.map_err(transport)?;
        let status = response.status();
        if status != StatusCode::OK {
            // 오류 본문은 읽지 않는다.
            return Err(ListModelsError::Status(status.as_u16()));
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(transport)? {
            if body.len() + chunk.len() > MAX_LIST_BYTES {
                return Err(ListModelsError::TooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        let list: ModelList =
            serde_json::from_slice(&body).map_err(|_| ListModelsError::Malformed)?;
        Ok(list.data.into_iter().map(|m| m.id).collect())
    };
    tokio::time::timeout(timeout, call)
        .await
        .unwrap_or(Err(ListModelsError::Timeout))
}

/// 주소가 제공자로 쓸 수 있는 꼴인가(`http(s)`, 호스트 있음). 설정 화면이 저장하기 전에 본다.
pub fn check_base_url(base_url: &str) -> Result<(), crate::BuildError> {
    http::base_url(base_url).map(|_| ())
}

fn transport(error: reqwest::Error) -> ListModelsError {
    if error.is_timeout() {
        ListModelsError::Timeout
    } else if error.is_connect() {
        ListModelsError::Connect
    } else {
        ListModelsError::Request
    }
}
