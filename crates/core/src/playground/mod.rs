//! 플레이그라운드 서비스 (D-17, playground.md 「전체 구조」). `talkloft` CLI 와 MCP 서버는 이 서비스를 얇게 감싼다.
//!
//! - [`prompt_view`]: 지금 적용되는 정리 프롬프트와 층별 출처(`prompt show`).
//! - [`select_traces`]·[`TraceQuery`]: 트레이스 고르기(`traces list` 의 거르기, `compare --traces`).
//! - [`trace_list_json`]·[`trace_detail`]·[`trace_diff`]: 트레이스 보기의 JSON(`traces list·show·diff`).
//! - [`plan_experiment`] → [`Experiment::run`]: 다시 돌리기·비교(`replay`·`compare`). 예상 호출 수와 확인
//!   ([`CALL_LIMIT`]), 결과 기록([`RunSink`])이 실행 안에 있어 건너뛰는 길이 없다.
//! - [`plan_playground`]: 데스크톱 플레이그라운드 화면의 실험(D-69). 실험 값 [`PlaygroundValues`] 를 저장된 설정에
//!   얹고([`apply_values`]) 같은 실행 경로로 돈다.
//! - [`Patch`] → [`ResolvedPatch`] → [`plan_proposal`] → [`ProposalPlan::run`]: 변경안 검증과 회귀 확인(`prompt
//!   propose`). 적용(`apply`)·되돌리기는 설정 DB 의 쓰기 경로를 지나므로 runtime 몫이다. [`export_pack`]: 프롬프트 팩.
//!
//! 이 서비스는 네트워크를 모른다(규칙 1): LLM 체인은 [`LlmChains`] 로, 결과를 남길 자리는 [`RunSink`] 로 받는다.
//! 기록 DB 는 [`ReadOnlyStore`](talkloft_store::ReadOnlyStore) 로만 받는다 — 다시 돌리기가 기록 DB 에 쓸 길이 타입에
//! 없다. 설정은 값([`ConfigSet`](talkloft_config::ConfigSet))으로 받고 쓰지 않는다.

mod bench;
mod experiment;
mod patch;
mod prompt_view;
mod proposal;
mod query;
mod save;
mod trace_view;
mod variant;

#[cfg(test)]
mod tests;

pub use bench::{
    PlaygroundRequest, PlaygroundSource, PlaygroundValues, ProfileFields, apply_values,
    plan_playground,
};
pub use experiment::{
    CALL_LIMIT, CallEstimate, Experiment, ExperimentKind, ExperimentRequest, LlmChains, Original,
    Probe, ReplaceHit, ReplaceStep, ReplayContext, ReplayFrom, ReplayOutcome, Replayed, RunReport,
    RunResult, RunSink, RunWriter, SttReplay, SttRerun, VariantChains, VariantStt, plan_experiment,
};
pub use patch::{
    Applied, DictionaryPatch, ExampleAdd, ExamplesPatch, MissingProfile, PACK_HEADER, Patch,
    PatchRecord, ProfilePatch, ReplacementAdd, ReplacementsAdd, ResolvedPatch, RulesPatch,
    ScopePatch, StylePatch, TermsAdd, USER_LAYER_PARTS, base_digest, export_pack,
};
pub use prompt_view::{ProfileSource, PromptView, prompt_view, prompt_view_with_language};
pub use proposal::{
    AFTER, ANSWER_CER, BEFORE, EvalSet, ProposalError, ProposalOutcome, ProposalPlan,
    ProposalRequest, ProposalWarning, Scorer, VariantMetrics, compare, plan_proposal,
    preview_warnings,
};
pub use query::{
    DEFAULT_TRACE_LIMIT, TraceFilter, TraceQuery, TraceRow, fell_back, parse_since, select_traces,
    tone_changed,
};
pub(crate) use query::{fell_back_parts, json_column, tone_changed_parts};
pub use save::{
    SAVE_CHECK_TRACES, SaveCheck, SaveCheckPlan, plan_save_check, profile_digest, rules_digest,
    save_check_traces,
};
pub use trace_view::{
    civil_from_days, format_utc, load_trace, trace_detail, trace_diff, trace_list_json,
};
pub use variant::Variant;

use talkloft_config::ConfigSet;
use talkloft_store::{DeviceId, NewPromptVersion, PromptVersionSource};

use crate::Cleaner;

/// 지금 설정의 모든 프로필과 프로필 없음 중, `after` 에서 조립한 system 이 `before` 와 다른 것의 프로필 버전 행
/// (playground.md 「프롬프트 버전」). `prompt apply`·`rollback` 이 앱보다 먼저 남겨, 앱이 그 버전을 처음 써도 행의
/// 출처가 `agent_apply`·`rollback` 으로 남게 한다. 같은 버전은 하나만.
pub fn changed_prompt_versions(
    before: &ConfigSet,
    after: &ConfigSet,
    source: PromptVersionSource,
    device_id: DeviceId,
) -> Vec<NewPromptVersion> {
    let cleaner = |set: &ConfigSet, profile: &Profile| Cleaner::for_set(profile, set, source);
    let mut profiles: Vec<Profile> = vec![no_profile()];
    profiles.extend(after.profiles.profiles.iter().cloned());
    let mut out: Vec<NewPromptVersion> = Vec::new();
    for profile in &profiles {
        let new = cleaner(after, profile);
        let old = if profile.id.is_empty() {
            Some(cleaner(before, profile))
        } else {
            before
                .profiles
                .profiles
                .iter()
                .find(|p| p.id == profile.id)
                .map(|p| cleaner(before, p))
        };
        let new = new.prompt();
        if old.as_ref().map(|o| o.prompt().version_id()) == Some(new.version_id()) {
            continue;
        }
        if out.iter().any(|v| &v.id == new.version_id()) {
            continue;
        }
        out.push(new.to_new_prompt_version(device_id));
    }
    out
}

use talkloft_config::Profile;

#[derive(Debug, thiserror::Error)]
pub enum PlaygroundError {
    #[error("{0}")]
    Query(String),
    #[error("발화 `{0}`가 없습니다(삭제했거나 다른 DB의 발화)")]
    UnknownTrace(String),
    #[error("프로필 `{0}`이 설정에 없습니다")]
    UnknownProfile(String),
    #[error("변형 `{name}`: {message}")]
    Variant { name: String, message: String },
    /// 데스크톱 플레이그라운드의 실험 값·입력이 맞지 않는다(D-69).
    #[error("실험 값: {0}")]
    Values(String),
    #[error("변형 이름 `{0}`이 두 번 나옵니다")]
    DuplicateVariant(String),
    /// `compare --from stt`. 설계의 `compare` 는 `replace`·`llm` 만 받는다(playground.md 「CLI」).
    #[error(
        "`compare`는 `--from stt`를 받지 않습니다(`replace`·`llm`). 보관 오디오로 STT부터 다시 돌리려면 `replay --from stt`를 사용하세요"
    )]
    SttCompare,
    /// `--from stt` 의 STT 를 만들지 못했다(모델 없음 등).
    #[error("STT를 만들지 못했습니다: {0}")]
    Stt(String),
    /// 예상 호출 수가 [`CALL_LIMIT`] 를 넘는데 확인을 받지 않았다(playground.md 「안전장치」).
    #[error(
        "예상 호출 수 {estimated}회가 한 번에 허용하는 {limit}회를 넘습니다. 확인을 받아야 돕니다"
    )]
    TooManyCalls { estimated: u64, limit: u64 },
    #[error("정리 체인을 만들지 못했습니다: {0}")]
    Chain(String),
    #[error("실행 기록을 남기지 못했습니다: {0}")]
    Save(String),
    #[error("기록 DB: {0}")]
    Store(#[from] talkloft_store::Error),
}

/// 프로필 없음: 맞는 앱도 `default` 도 없을 때 앱이 쓰는 기본값(`id` 가 빈 프로필).
pub(crate) fn no_profile() -> Profile {
    serde_json::from_value(serde_json::json!({ "id": "" }))
        .expect("a profile with only an id has defaults for every other field")
}
