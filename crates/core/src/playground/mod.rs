//! 플레이그라운드 서비스 (D-17, playground.md 「전체 구조」). `talkloft` CLI 와 MCP 서버는 이 서비스를 얇게 감싼다.
//!
//! - [`prompt_view`]: 지금 적용되는 정리 프롬프트와 층별 출처(`prompt show`).
//! - [`select_traces`]·[`TraceQuery`]: 트레이스 고르기(`traces list` 의 거르기, `compare --traces`).
//! - [`plan_experiment`] → [`Experiment::run`]: 다시 돌리기·비교(`replay`·`compare`). 예상 호출 수와 확인
//!   ([`CALL_LIMIT`]), 결과 기록([`RunSink`])이 실행 안에 있어 건너뛰는 길이 없다.
//!
//! 이 서비스는 네트워크를 모른다(규칙 1): LLM 체인은 [`LlmChains`] 로, 결과를 남길 자리는 [`RunSink`] 로 받는다.
//! 기록 DB 는 [`ReadOnlyStore`](talkloft_store::ReadOnlyStore) 로만 받는다 — 다시 돌리기가 기록 DB 에 쓸 길이 타입에
//! 없다. 설정은 값([`ConfigSet`](talkloft_config::ConfigSet))으로 받고 쓰지 않는다.

mod experiment;
mod prompt_view;
mod query;
mod variant;

#[cfg(test)]
mod tests;

pub use experiment::{
    CALL_LIMIT, CallEstimate, Experiment, ExperimentKind, ExperimentRequest, LlmChains, Original,
    ReplayFrom, ReplayOutcome, Replayed, RunReport, RunResult, RunSink, VariantChains,
    plan_experiment,
};
pub use prompt_view::{ProfileSource, PromptView, prompt_view};
pub use query::{
    DEFAULT_TRACE_LIMIT, TraceFilter, TraceQuery, TraceRow, fell_back, parse_since, select_traces,
    tone_changed,
};
pub use variant::Variant;

use talkloft_config::Profile;

#[derive(Debug, thiserror::Error)]
pub enum PlaygroundError {
    #[error("{0}")]
    Query(String),
    #[error("발화 `{0}` 가 없다(지웠거나 다른 DB 의 발화)")]
    UnknownTrace(String),
    #[error("프로필 `{0}` 이 설정에 없다")]
    UnknownProfile(String),
    #[error("변형 `{name}`: {message}")]
    Variant { name: String, message: String },
    #[error("변형 이름 `{0}` 이 두 번 나온다")]
    DuplicateVariant(String),
    /// `--from stt`. 최근 오디오 보관이 들어오기 전까지(D-56) 오디오가 있는 트레이스가 없다.
    #[error(
        "보관된 오디오가 없다. STT 부터 다시 돌리려면 최근 오디오 보관이 있어야 한다(D-56). `--from replace` 나 `--from llm` 을 쓴다"
    )]
    NoAudio,
    /// 예상 호출 수가 [`CALL_LIMIT`] 를 넘는데 확인을 받지 않았다(playground.md 「안전장치」).
    #[error("예상 호출 수 {estimated}회가 한 번에 허용하는 {limit}회를 넘는다. 확인을 받아야 돈다")]
    TooManyCalls { estimated: u64, limit: u64 },
    #[error("정리 체인을 만들지 못했다: {0}")]
    Chain(String),
    #[error("실행 기록을 남기지 못했다: {0}")]
    Save(String),
    #[error("기록 DB: {0}")]
    Store(#[from] talkloft_store::Error),
}

/// 프로필 없음: 맞는 앱도 `default` 도 없을 때 앱이 쓰는 기본값(`id` 가 빈 프로필).
pub(crate) fn no_profile() -> Profile {
    serde_json::from_value(serde_json::json!({ "id": "" }))
        .expect("a profile with only an id has defaults for every other field")
}
