//! 도구가 부르는 일. 구현은 `talkloft` CLI 가 한다 — CLI 명령과 같은 함수를 불러 같은 값(`--json`)을 낸다.
//!
//! 이 크레이트는 core 만 의존한다(workspace.md 「크레이트 의존 관계」). 설정 DB 쓰기(runtime)·평가 채점(eval)·
//! 실행 재료(키를 읽는 체인, `playground/runs/` 파일)는 CLI 가 만들어 넣으므로, 여기서는 그 일을 trait 으로만 본다.

use std::path::PathBuf;

use serde_json::Value;
use talkloft_core::playground::{ExperimentRequest, Patch, TraceFilter};
use talkloft_core::stats::GroupBy;

/// 도구 하나의 결과: CLI `--json` 과 같은 값, 또는 실패.
pub type BackendResult = Result<Value, BackendError>;

/// 실패 문구(CLI 가 표준 오류에 쓰는 것과 같다)와, 찾는 것(발화·프로필)이 없어서인지. 리소스 읽기는 없음을 MCP 의
/// 「리소스 없음」(`-32002`)으로, 그 밖의 실패를 내부 오류(`-32603`)로 돌린다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackendError {
    pub message: String,
    pub not_found: bool,
}

impl BackendError {
    /// 찾는 것이 없다.
    pub fn not_found(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            not_found: true,
        }
    }
}

impl From<String> for BackendError {
    fn from(message: String) -> Self {
        Self {
            message,
            not_found: false,
        }
    }
}

/// 쓰기 도구의 사용자 확인을 받았다는 표시. 이 크레이트 밖에서는 만들 수 없다 — 쓰기 메서드는 이 값을 받으므로
/// `confirm: true` 를 확인하지 않고 쓰기를 부를 길이 타입에 없다(playground.md 「안전장치」).
#[derive(Debug)]
pub struct Confirmed {
    _private: (),
}

impl Confirmed {
    pub(crate) fn new() -> Self {
        Self { _private: () }
    }
}

/// 제안 만들기(`prompt propose`).
#[derive(Debug)]
pub struct ProposeRequest {
    pub patch: Patch,
    /// `--traces` 와 같은 쿼리. 빈 문자열은 최근 20개.
    pub traces: String,
    pub eval_manifest: Option<PathBuf>,
    /// 예상 호출 수가 100회를 넘어도 돈다(CLI `--yes`).
    pub confirm_calls: bool,
}

/// 통계(`stats --json`)의 인자. 기간 문법(`7d`·`YYYY-MM-DD`)은 실행하는 기기의 시간대로 풀어야 해서 CLI 가 해석한다.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StatsRequest {
    pub since: Option<String>,
    pub until: Option<String>,
    pub group_by: Option<GroupBy>,
    pub profile: Option<String>,
    pub app: Option<String>,
}

pub trait Backend {
    /// `traces list --json`.
    fn list_traces(&self, filter: TraceFilter) -> BackendResult;
    /// `traces show <id> [--prompt] --json`.
    fn get_trace(&self, id: &str, prompt: bool) -> BackendResult;
    /// `traces diff <id> --json`.
    fn diff_trace(&self, id: &str) -> BackendResult;
    /// `prompt show [--profile] [--layers] --json`.
    fn get_prompt(&self, profile: Option<&str>, layers: bool) -> BackendResult;
    /// `replay`·`compare --json`. `confirm_calls` 는 CLI `--yes` 다.
    fn run_experiment(&self, request: ExperimentRequest, confirm_calls: bool) -> BackendResult;
    /// `prompt propose --json`. 회귀 확인 결과로만 제안 행을 넣는다.
    fn propose(&self, request: ProposeRequest) -> BackendResult;
    /// `prompt apply <id> [--force] --json`. 설정 DB 에 쓴다.
    fn apply(&self, confirmed: Confirmed, proposal_id: &str, force: bool) -> BackendResult;
    /// `prompt rollback <id> --yes --json`. 설정 DB 에 쓴다.
    fn rollback(&self, confirmed: Confirmed, change_id: &str) -> BackendResult;
    /// `prompt history --limit <n> --json`.
    fn history(&self, limit: u32) -> BackendResult;
    /// `stats [--since] [--until] [--by] [--profile] [--app] --json`. 읽기 전용.
    fn stats(&self, request: StatsRequest) -> BackendResult;
}
