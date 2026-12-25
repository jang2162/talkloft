//! 기기(`talkloft-llm` 의 `RelayPipeline`)와 모델 릴레이(`apps/relay`)가 함께 쓰는 와이어 타입(D-74 「와이어 프로토콜」).
//! 모양과 뜻은 docs/guides/design/relay.md 「프로토콜」이 원본이다.
//!
//! 여기에는 HTTP 도 오디오 코덱도 없다. 조각 본문은 `talkloft-opus` 의 틀(「길이 2바이트 + Opus 패킷」의 이어 붙임)이고
//! 이 크레이트는 바이트로만 안다. 설정 묶음은 `talkloft-config` 의 타입을 JSON 으로 실은 값이고 이 크레이트는 그 꼴을
//! 모른다([`ConfigBundle`]).
//!
//! 받아쓴 글·사전·말투 설정이 실리는 타입(`ConfigBundle`, [`PipelineOutcome`], [`ChunkRecord`])의 `Debug` 는 길이·개수만
//! 낸다(구현 안내 규칙 3). 릴레이도 기기도 이 값을 로그에 남기지 않는다.

use std::fmt;

use serde::{Deserialize, Serialize};

/// 프로토콜 판. JSON 본문에는 `protocol` 칸으로, 조각 요청(바이트 본문)에는 [`PROTOCOL_HEADER`] 로 싣는다. 모르는 판의
/// 요청은 릴레이가 [`ErrorCode::Protocol`] 로 거절하고, 기기는 그것을 `Unavailable`(`detail: protocol`)로 받아 단계별로
/// 폴백한다.
pub const PROTOCOL_VERSION: u32 = 1;

/// 조각 요청처럼 본문이 JSON 이 아닌 요청이 프로토콜 판을 싣는 헤더.
pub const PROTOCOL_HEADER: &str = "talkloft-relay-protocol";

/// 조각 요청 본문의 형식(`Content-Type`).
pub const CHUNK_CONTENT_TYPE: &str = "application/vnd.talkloft.opus-chunk";

/// 세션을 여는 요청 본문(JSON, 압축을 푼 뒤)의 상한(바이트). 사전 수백 항목이면 수십 KB 다(D-74 「설정 묶음」). 판단값이다.
pub const MAX_OPEN_BODY_BYTES: usize = 1024 * 1024;

/// 조각 요청 본문의 상한(바이트). 12초 조각은 24 kbps 에서 약 36 KB 다. Opus 의 가장 높은 비트율(510 kbps)로 30초
/// 조각을 실어도 넘지 않는 값이다. 판단값이다.
pub const MAX_CHUNK_BODY_BYTES: usize = 2 * 1024 * 1024;

/// 세션 열기·`finish`·취소 밖의 마지막 요청 뒤 이만큼 아무 요청이 없으면 릴레이가 세션을 버린다(D-74 「신뢰 경계」).
pub const SESSION_IDLE_SECS: u64 = 60;

/// 주소. 앞의 경로는 릴레이 주소에 붙인다(리버스 프록시의 경로 접두어를 쓸 수 있다). 모든 요청이
/// `Authorization: Bearer <릴레이 토큰>` 을 싣는다(건강 확인만 빼고). 게이트웨이 주소(`/v1/audio/transcriptions`,
/// `/v1/chat/completions`, `/v1/models`)는 OpenAI 호환 꼴이라 여기 적지 않는다.
pub mod path {
    /// 세션 열기(`POST`, [`OpenSession`](super::OpenSession) → 201 [`SessionOpened`](super::SessionOpened)).
    pub const SESSIONS: &str = "/v1/pipeline/sessions";
    /// 릴레이 정보(`GET` → [`RelayInfo`](super::RelayInfo)).
    pub const INFO: &str = "/v1/info";
    /// 살아 있는지(`GET`, 본문 `ok`). 컨테이너 상태 확인용이고 인증이 없다. 앱은 부르지 않는다.
    pub const HEALTH: &str = "/healthz";

    /// 조각 하나(`POST`, 바이트 본문 → [`ChunkAck`](super::ChunkAck)). `n` 은 0부터의 순번이고, 약한 조각(D-67)은 올리지
    /// 않으므로 세지 않는다.
    pub fn chunk(session_id: &str, n: u32) -> String {
        format!("{SESSIONS}/{session_id}/chunks/{n}")
    }

    /// 키를 뗐다(`POST`, [`FinishRequest`](super::FinishRequest) → [`PipelineOutcome`](super::PipelineOutcome)).
    pub fn finish(session_id: &str) -> String {
        format!("{SESSIONS}/{session_id}/finish")
    }

    /// 버림(`POST`, [`Empty`](super::Empty) → [`Empty`](super::Empty)). 최선 노력이라 기기는 답을 기다리지 않아도 된다.
    pub fn cancel(session_id: &str) -> String {
        format!("{SESSIONS}/{session_id}/cancel")
    }
}

/// 본문이 판뿐인 요청·응답.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Empty {
    pub protocol: u32,
}

impl Default for Empty {
    fn default() -> Self {
        Self {
            protocol: PROTOCOL_VERSION,
        }
    }
}

/// 세션 열기. 발화 하나에 하나다.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenSession {
    pub protocol: u32,
    pub bundle: ConfigBundle,
    pub utterance: UtteranceMeta,
}

/// 그 발화에 쓸 해석된 설정(D-74 「설정 묶음」): 프로필, 언어 팩 층을 얹은 사전, 프롬프트 사용자 층, STT 언어, 선택 텍스트
/// 맥락. 제공자 정의·API 키·기기 설정은 싣지 않는다.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigBundle {
    /// 설정 DB 스키마 판. 릴레이가 모르는 더 새 판이면 [`ErrorCode::Schema`] 로 거절한다.
    pub schema: u32,
    /// `talkloft-config` 의 타입을 JSON 으로 옮긴 값. 사용자가 쓴 말(용어·지시문·선택 텍스트)이 들어 있다.
    pub value: serde_json::Value,
}

// 사전·지시문·선택 텍스트가 들어 있어 판만 낸다.
impl fmt::Debug for ConfigBundle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConfigBundle")
            .field("schema", &self.schema)
            .finish_non_exhaustive()
    }
}

/// 발화의 메타데이터. 내용은 없다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UtteranceMeta {
    pub profile_id: Option<String>,
    /// macOS 번들 ID, Windows 실행 파일 이름, Android 패키지 이름.
    pub app_id: Option<String>,
    /// STT 언어(`"ko"`, `None` 이면 자동 감지).
    pub language: Option<String>,
    /// 녹음을 시작한 시각(유닉스 시각 밀리초, 기기 시계).
    pub started_at_ms: u64,
}

/// 세션을 열었다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionOpened {
    pub protocol: u32,
    /// 릴레이가 만든 세션 ID. 주소에 그대로 들어가므로 `[A-Za-z0-9_-]` 만 쓴다.
    pub session_id: String,
    /// 그 발화 정리 체인 맨 앞 업스트림이 준비 운전 중이다(D-54·D-60).
    pub warming: bool,
}

/// 조각 하나를 받았다. 전사를 기다리지 않고 답한다. 내용은 없다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChunkAck {
    pub protocol: u32,
    /// 지금까지 전사를 마친 조각 수.
    pub transcribed: u32,
    /// 정리 체인 맨 앞이 아직 준비 운전 중이다. 기기는 「모델을 올리는 중」을 보인다.
    pub warming: bool,
}

/// 키를 뗐다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinishRequest {
    pub protocol: u32,
    /// 이 요청을 보내는 때까지 키를 뗀 뒤 흐른 시간(밀리초, 기기 시계). 릴레이는 발화 예산(`budget_ms`)을 받은 시각에서 이
    /// 값을 뺀 때부터 잰다 — 두 시계를 맞추지 않아도 키를 뗀 시각을 기준으로 둔다.
    pub release_age_ms: u64,
    /// 기기가 올린 조각 수. 릴레이가 받은 수와 다르면(빠진 순번) [`ErrorCode::BadRequest`] 다.
    pub chunks: u32,
}

/// 발화 하나의 결과. 기기는 이것으로 기록을 쓴다(D-74 「누가 무엇을 하는가」).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PipelineOutcome {
    pub protocol: u32,
    /// 조각 글을 공백 하나로 이은 원문.
    pub raw_text: String,
    /// 사전 치환 뒤.
    pub replaced_text: String,
    /// 입력할 글. LLM 이 모두 실패했으면 `replaced_text` 와 같다(규칙 10).
    pub final_text: String,
    pub status: OutcomeStatus,
    pub trace: OutcomeTrace,
}

// 받아쓴 글이라 길이만 낸다.
impl fmt::Debug for PipelineOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PipelineOutcome")
            .field("protocol", &self.protocol)
            .field("raw_text_len", &self.raw_text.chars().count())
            .field("replaced_text_len", &self.replaced_text.chars().count())
            .field("final_text_len", &self.final_text.chars().count())
            .field("status", &self.status)
            .field("trace", &self.trace)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeStatus {
    /// LLM 정리를 거친 글(또는 정책으로 건너뛴 글, `llm_skipped_reason`).
    Ok,
    /// 받아쓴 것이 없다(무음).
    Empty,
    /// LLM 체인이 모두 실패해 `raw` 로 끝났다. 까닭은 `trace.llm_skipped_reason`(`fallback_<분류>`). 정상 결과다 — 기기는
    /// 폴백하지 않는다.
    Fallback,
}

/// 릴레이가 처리한 과정. 기기의 트레이스(`chunks_json`·`stt_params_json`·`llm_attempts_json` 등)에 옮긴다.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutcomeTrace {
    /// 올린 순서대로 조각마다 하나. 약한 조각은 올리지 않으므로 없다.
    pub chunks: Vec<ChunkRecord>,
    /// 실패한 STT 시도(`skipped_down` 포함)와 그 조각 순번.
    pub stt_failed_attempts: Vec<AttemptRecord>,
    /// LLM 체인의 칸마다 하나(끝의 `raw` 는 적지 않는다).
    pub llm_attempts: Vec<AttemptRecord>,
    /// 결과를 낸 LLM 업스트림과 모델. 정리하지 않았거나 모두 실패했으면 `None`.
    pub llm_upstream: Option<String>,
    pub llm_model: Option<String>,
    pub llm_ms: Option<u64>,
    pub llm_input_tokens: Option<u32>,
    pub llm_output_tokens: Option<u32>,
    /// `short_utterance`(정책) 또는 `fallback_<분류>`(체인이 모두 실패).
    pub llm_skipped_reason: Option<String>,
    /// 릴레이가 조립한 프롬프트의 판 ID. 기기는 같은 묶음으로 조립한 자기 ID 와 견주고, 다르면 경고만 남긴다.
    pub prompt_version_id: Option<String>,
}

/// 조각 하나의 STT 결과.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChunkRecord {
    /// 결과를 낸 업스트림 ID(릴레이 설정 `relay.yaml` 의 키).
    pub upstream: String,
    pub model: String,
    pub stt_ms: u64,
    /// STT 에 실제로 실은 용어 수.
    pub vocabulary_sent: u32,
    /// 이 조각의 글. 앞 문맥을 되풀이해 비운 조각(D-61)은 빈 글이다.
    pub text: String,
}

// 받아쓴 글이라 길이만 낸다.
impl fmt::Debug for ChunkRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChunkRecord")
            .field("upstream", &self.upstream)
            .field("model", &self.model)
            .field("stt_ms", &self.stt_ms)
            .field("vocabulary_sent", &self.vocabulary_sent)
            .field("text_len", &self.text.chars().count())
            .finish()
    }
}

/// 업스트림 한 칸의 시도. 내용은 없다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttemptRecord {
    /// STT 시도면 조각 순번, LLM 시도면 `None`.
    pub chunk: Option<u32>,
    pub upstream: String,
    /// `ok`, 오류 분류 이름(`timeout`·`unavailable`·`auth`·`invalid_output`), `skipped_budget`, `skipped_down`.
    pub outcome: String,
    pub elapsed_ms: u64,
}

/// `GET /v1/info`. 이 값은 릴레이의 자기 신고다(D-74 「업스트림과 라우팅」).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelayInfo {
    pub protocol: u32,
    /// 릴레이 라이브러리의 판(`talkloft-relay` 크레이트 판).
    pub relay_version: String,
    /// 릴레이가 읽는 가장 새 설정 묶음 스키마 판.
    pub bundle_schema: u32,
    pub upstreams: Vec<UpstreamInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpstreamInfo {
    pub id: String,
    pub role: UpstreamRole,
    pub destination: Destination,
    /// 주소의 호스트(포트까지). userinfo·경로·쿼리는 싣지 않는다.
    pub host: String,
    pub retention: Retention,
    pub status: UpstreamStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpstreamRole {
    Stt,
    Llm,
}

/// 오디오·글이 가는 곳(D-73 `SttDisclosure` 와 같은 값).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Destination {
    OwnServer,
    Cloud { vendor: String },
}

/// 그 업스트림이 받은 것을 남기는가(D-73 `SttDisclosure` 와 같은 값).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Retention {
    NotStored,
    VendorPolicy,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpstreamStatus {
    Up,
    Down,
    /// 클라우드 업스트림은 확인하지 않는다(요금, 요청 한도).
    Unchecked,
}

/// 오류 응답 본문. 모든 오류 상태가 이 꼴이다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ErrorResponse {
    /// 릴레이의 프로토콜 판.
    pub protocol: u32,
    pub error: ErrorCode,
    /// 사람이 읽을 설명(영어). 요청의 내용을 싣지 않는다.
    pub message: String,
}

/// 오류 분류. 기기는 [`ErrorCode::device_class`] 로 core 의 오류 분류에 옮긴다 — 어느 것이든 그 발화를 단계별로 폴백한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// 요청의 프로토콜 판을 모른다(400).
    Protocol,
    /// 설정 묶음의 스키마 판이 릴레이가 아는 것보다 새롭다(400).
    Schema,
    /// 릴레이 토큰이 없거나 무효다(401).
    Unauthorized,
    /// 세션이 없다(지났거나 버렸다, 404).
    NotFound,
    /// 본문 모양이 틀렸다, 순번이 빠졌다(400).
    BadRequest,
    /// 본문이 너무 크다(413).
    TooLarge,
    /// 살아 있는 업스트림이 없다(503). 세션 열기에서 돌려 기기가 조각을 올리기 전에 폴백한다.
    NoUpstream,
    /// 한 조각의 STT 체인이 모두 실패했다(502). 발화 실패다.
    SttFailed,
    /// 릴레이 쪽 실패(500).
    Internal,
    /// 계정의 한도를 다 썼다(402). 무엇인지는 머리말 [`limit::HEADER`], 언제 풀리는지는 `Retry-After` 다. 본문에 칸을
    /// 더하지 않는다 — 옛 앱은 모르는 칸이 든 응답을 통째로 읽지 못한다(D-99).
    LimitExceeded,
    /// 요청이 너무 잦다(429). 기다리면 풀린다.
    RateLimited,
}

/// 넘은 한도를 알리는 머리말과 그 값(D-99).
pub mod limit {
    pub const HEADER: &str = "talkloft-limit";
    /// 이번 달 음성 시간.
    pub const AUDIO: &str = "audio-month";
    /// 이번 달 정리 토큰.
    pub const TOKENS: &str = "tokens-month";
}

/// core 의 오류 분류 가운데 기기가 쓰는 것. 이 크레이트는 core 를 모르므로 이름만 둔다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceErrorClass {
    /// `ProviderError::Unavailable { detail }`.
    Unavailable { detail: &'static str },
    /// `ProviderError::Auth` (사용자 알림 한 번).
    Auth,
    /// `ProviderError::InvalidOutput`. 릴레이의 오류 응답에는 쓰지 않는다 — 기기가 읽지 못한 성공 본문(꼴이 틀림, 조각 수가
    /// 다름)에 쓴다.
    InvalidOutput,
}

impl ErrorCode {
    /// 기기가 이 오류를 받았을 때의 분류(D-74 「core 의 trait」).
    pub fn device_class(self) -> DeviceErrorClass {
        use DeviceErrorClass::*;
        match self {
            Self::Protocol => Unavailable { detail: "protocol" },
            Self::Schema => Unavailable { detail: "schema" },
            Self::Unauthorized => Auth,
            Self::NotFound => Unavailable { detail: "session" },
            // `talkloft-llm` 의 HTTP 분류(`classify_status`)와 같다: 401·403 밖의 4xx 는 「이 제공자로는 이번 발화를
            // 처리할 수 없다」라 `Unavailable` 이다. `InvalidOutput` 은 출력 검사 실패·읽지 못한 응답과 섞인다.
            Self::BadRequest => Unavailable {
                detail: "bad_request",
            },
            Self::TooLarge => Unavailable {
                detail: "too_large",
            },
            Self::NoUpstream => Unavailable {
                detail: "no_upstream",
            },
            Self::SttFailed => Unavailable {
                detail: "stt_failed",
            },
            Self::Internal => Unavailable { detail: "internal" },
            Self::LimitExceeded => Unavailable {
                detail: "limit_exceeded",
            },
            Self::RateLimited => Unavailable {
                detail: "rate_limited",
            },
        }
    }
}

/// 연결 URI 의 앞머리.
pub const URI_SCHEME: &str = "talkloft-relay:";

/// 연결 URI 의 판. 꼴을 바꾸면 올린다.
pub const URI_VERSION: u32 = 1;

/// 릴레이 토큰의 글자 수 범위. 토큰은 base64url 글자(`[A-Za-z0-9_-]`)만 쓴다.
pub const TOKEN_MIN_CHARS: usize = 16;
pub const TOKEN_MAX_CHARS: usize = 128;

/// 연결 URI(`talkloft-relay:<판>:<토큰>:<릴레이 주소>`). 서버의 `device create` 가 공개 주소가 있으면 글자와 QR 로 한 번 보이고,
/// Android 는 QR 로, 데스크톱은 글자 붙여넣기로 읽는다. 주소를 맨 뒤에 두어 주소 안의 `:` 를 따로 감싸지 않는다(토큰에는 `:` 가 없다).
///
/// 주소가 `https` 가 아니어도 되는지(루프백·사설망만)는 여기서 보지 않는다 — 설정 검증(`talkloft-config`)이 본다.
#[derive(Clone, PartialEq, Eq)]
pub struct ConnectUri {
    pub base_url: String,
    pub token: String,
}

// 토큰은 비밀이다.
impl fmt::Debug for ConnectUri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectUri")
            .field("base_url", &self.base_url)
            .field("token", &"<redacted>")
            .finish()
    }
}

/// 연결 URI 를 읽지 못한 까닭. 원래 글자(토큰이 들어 있다)를 싣지 않는다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UriError {
    /// `talkloft-relay:` 로 시작하지 않는다.
    Scheme,
    /// 판 번호가 없거나 숫자가 아니다.
    Version,
    /// 이 앱이 모르는 더 새 판이다. 앱을 올린다.
    NewerVersion(u32),
    /// 토큰이 없거나, 길이가 범위 밖이거나, base64url 밖의 글자가 있다.
    Token,
    /// 주소가 `http://`·`https://` 로 시작하지 않거나 호스트가 없다.
    BaseUrl,
}

impl fmt::Display for UriError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scheme => write!(f, "not a {URI_SCHEME} connection link"),
            Self::Version => f.write_str("the connection link has no version"),
            Self::NewerVersion(v) => write!(
                f,
                "the connection link is version {v}; this app reads up to {URI_VERSION}"
            ),
            Self::Token => f.write_str("the connection link has no valid token"),
            Self::BaseUrl => f.write_str("the connection link has no http(s) relay address"),
        }
    }
}

impl std::error::Error for UriError {}

impl ConnectUri {
    pub fn parse(text: &str) -> Result<Self, UriError> {
        let rest = text
            .trim()
            .strip_prefix(URI_SCHEME)
            .ok_or(UriError::Scheme)?;
        let (version, rest) = rest.split_once(':').ok_or(UriError::Version)?;
        let version: u32 = version.parse().map_err(|_| UriError::Version)?;
        if version > URI_VERSION {
            return Err(UriError::NewerVersion(version));
        }
        if version == 0 {
            return Err(UriError::Version);
        }
        let (token, base_url) = rest.split_once(':').ok_or(UriError::Token)?;
        if !is_token(token) {
            return Err(UriError::Token);
        }
        if !has_http_host(base_url) {
            return Err(UriError::BaseUrl);
        }
        Ok(Self {
            base_url: base_url.trim_end_matches('/').to_owned(),
            token: token.to_owned(),
        })
    }

    /// URI 글자. 토큰이 들어 있으므로 로그에 남기지 않는다.
    pub fn to_uri(&self) -> String {
        format!("{URI_SCHEME}{URI_VERSION}:{}:{}", self.token, self.base_url)
    }
}

/// 토큰 꼴(`[A-Za-z0-9_-]`, [`TOKEN_MIN_CHARS`]~[`TOKEN_MAX_CHARS`] 글자)인가.
pub fn is_token(text: &str) -> bool {
    (TOKEN_MIN_CHARS..=TOKEN_MAX_CHARS).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn has_http_host(url: &str) -> bool {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    rest.is_some_and(|r| {
        let host = r.split(['/', '?', '#']).next().unwrap_or("");
        !host.is_empty() && !host.contains('@') && !host.chars().any(char::is_whitespace)
    })
}

#[cfg(test)]
mod tests;
