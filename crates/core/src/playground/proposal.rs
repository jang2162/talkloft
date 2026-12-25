//! 제안(`prompt propose`)과 회귀 확인 (playground.md 「안전장치」).
//!
//! 변경안([`ResolvedPatch`])을 저장된 값에 얹어 설정 전체를 쓰기 경로와 같은 검증으로 보고, 최근 트레이스와 평가 세트
//! 답변 함정 범주를 변경 전·후 두 변형으로 다시 돌려(A 의 실험) 지표를 견준다. 답변·요약 의심이 늘거나 영어 용어
//! 정확도가 떨어지면 경고를 붙인다 — 경고가 있는 제안은 `apply --force` 없이 적용하지 않는다.
//!
//! 이 서비스는 설정 DB·기록 DB 에 쓰지 않는다. 제안 행에 넣을 값([`ProposalOutcome::patch_json`]·`preview_json`)을
//! 만들 뿐이고, 행을 넣는 것은 부르는 쪽(`PlaygroundStore`)이다. CER·용어 판정은 `talkloft eval` 과 같은 정의를 쓰도록
//! [`Scorer`] 로 받는다.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use serde_json::{Value, json};
use talkloft_config::settings::{Part, Settings};
use talkloft_config::{Diagnostic, Diagnostics, Platform};
use talkloft_store::ReadOnlyStore;

use super::experiment::{Experiment, ExperimentKind, Probe, plan_settings};
use super::patch::{MissingProfile, PatchRecord, ResolvedPatch, base_digest};
use super::{
    CallEstimate, LlmChains, PlaygroundError, ReplayOutcome, RunReport, RunSink, TraceQuery,
};
use crate::tone;

/// 답변·요약 의심으로 보는 CER(기준 텍스트 대비). evaluation.md 「지표」의 「답변·요약 확인 후보」와 같다.
pub const ANSWER_CER: f64 = 0.3;

/// 변경 전·후 변형 이름.
pub const BEFORE: &str = "before";
pub const AFTER: &str = "after";

/// 글자 오류율과 영어 용어 판정. `talkloft eval` 의 정의(`talkloft_eval::metrics`)를 CLI 가 넣는다 — core 는 평가
/// 크레이트를 모르고(그쪽이 core 에 의존한다), 정의를 둘로 두지 않는다.
pub trait Scorer: Send + Sync {
    /// 정규화한 글자 오류율. 기준이 비면 `None`.
    fn cer(&self, reference: &str, hypothesis: &str) -> Option<f64>;
    /// `terms` 중 `text` 에 대소문자까지 나온 수.
    fn term_hits(&self, text: &str, terms: &[String]) -> usize;
}

/// 평가 세트를 회귀 확인에 넣었는지.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvalSet {
    /// 넣었다. 출처(매니페스트 경로)와 항목 수.
    Used { source: String, items: usize },
    /// 넣지 못했다. 사유(없음 등).
    Skipped(String),
}

impl EvalSet {
    fn to_json(&self) -> Value {
        match self {
            Self::Used { source, items } => {
                json!({ "used": true, "source": source, "items": items })
            }
            Self::Skipped(reason) => json!({ "used": false, "reason": reason }),
        }
    }
}

pub struct ProposalRequest {
    pub patch: ResolvedPatch,
    /// 받는 쪽에 없는 프로필(팩 가져오기는 건너뛴다).
    pub missing_profiles: MissingProfile,
    pub traces: TraceQuery,
    /// 평가 세트 답변 함정 범주(`dev`). 없으면 빈 목록과 [`EvalSet::Skipped`].
    pub probes: Vec<Probe>,
    pub eval_set: EvalSet,
}

#[derive(Debug, thiserror::Error)]
pub enum ProposalError {
    /// 변경안 자체의 문제(키 경로와 문구).
    #[error("변경안을 적용할 수 없습니다:\n{}", .0.join("\n"))]
    Patch(Vec<String>),
    /// 얹은 설정 전체가 검증에 실패했다.
    #[error("변경안을 적용한 설정이 검증에 실패합니다:\n{0}")]
    Invalid(Diagnostics),
    #[error(transparent)]
    Playground(#[from] PlaygroundError),
}

/// 계획을 마친 제안. 예상 호출 수를 보이고 [`ProposalPlan::run`] 으로 회귀 확인을 돌린다.
pub struct ProposalPlan {
    experiment: Experiment,
    patch: ResolvedPatch,
    missing_profiles: MissingProfile,
    parts: Vec<Part>,
    notes: Vec<String>,
    base_digest: String,
    before: Settings,
    after: Settings,
    config_warnings: Vec<Diagnostic>,
    eval_set: EvalSet,
    /// 평가 항목 ID → 용어.
    probe_terms: HashMap<String, Vec<String>>,
    /// 트레이스의 용어 정확도를 잴 사전 용어(변경 전·후 사전의 합집합).
    vocabulary: Vec<String>,
}

/// 변경안을 저장된 값에 얹고 검증한 뒤 회귀 확인을 계획한다. 네트워크를 쓰지 않고 아무 DB 에도 쓰지 않는다.
pub fn plan_proposal(
    store: &ReadOnlyStore,
    stored: &Settings,
    platform: Platform,
    request: ProposalRequest,
) -> Result<ProposalPlan, ProposalError> {
    let applied = request
        .patch
        .apply(stored, request.missing_profiles)
        .map_err(ProposalError::Patch)?;
    let before = stored
        .to_config_set(platform)
        .map_err(ProposalError::Invalid)?;
    let after = applied
        .after
        .to_config_set(platform)
        .map_err(ProposalError::Invalid)?;
    let vocabulary: Vec<String> = before
        .value
        .dictionary
        .vocabulary
        .iter()
        .chain(&after.value.dictionary.vocabulary)
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let probe_terms = request
        .probes
        .iter()
        .map(|p| (p.id.clone(), p.terms.clone()))
        .collect();
    let experiment = plan_settings(
        store,
        ExperimentKind::Propose,
        vec![
            (BEFORE.to_owned(), Arc::new(before.value)),
            (AFTER.to_owned(), Arc::new(after.value)),
        ],
        &request.traces,
        request.probes,
    )?;
    Ok(ProposalPlan {
        experiment,
        base_digest: base_digest(stored, &applied.parts),
        patch: request.patch,
        missing_profiles: request.missing_profiles,
        parts: applied.parts,
        notes: applied.notes,
        before: stored.clone(),
        after: applied.after,
        config_warnings: after.warnings,
        eval_set: request.eval_set,
        probe_terms,
        vocabulary,
    })
}

impl ProposalPlan {
    pub fn estimate(&self) -> CallEstimate {
        self.experiment.estimate()
    }

    /// 바뀌는 몫.
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// 저장된 값: 지금과 얹은 뒤. 껍데기가 몫별 미리보기(`talkloft_config::settings::preview`)를 만든다.
    pub fn settings(&self) -> (&Settings, &Settings) {
        (&self.before, &self.after)
    }

    /// 회귀 확인을 돌린다. 확인(`confirmed`)·체인·결과 기록은 A 의 실험과 같다(100회 넘으면 확인이 필요하다).
    pub async fn run(
        self,
        confirmed: bool,
        chains: &dyn LlmChains,
        sink: &dyn RunSink,
        scorer: &dyn Scorer,
    ) -> Result<ProposalOutcome, PlaygroundError> {
        let report = self.experiment.run(confirmed, chains, sink).await?;
        let before =
            VariantMetrics::of(&report, BEFORE, &self.probe_terms, &self.vocabulary, scorer);
        let after = VariantMetrics::of(&report, AFTER, &self.probe_terms, &self.vocabulary, scorer);
        let warnings = compare(&before, &after);
        Ok(ProposalOutcome {
            patch_json: PatchRecord {
                version: 1,
                patch: self.patch,
                parts: self.parts.clone(),
                base_digest: self.base_digest,
                missing_profiles: self.missing_profiles,
            }
            .to_json(),
            parts: self.parts,
            notes: self.notes,
            config_warnings: self
                .config_warnings
                .iter()
                .map(ToString::to_string)
                .collect(),
            eval_set: self.eval_set,
            before,
            after,
            warnings,
            report,
        })
    }
}

/// 변형 하나의 회귀 지표.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VariantMetrics {
    pub runs: usize,
    pub llm: usize,
    pub raw: usize,
    pub skipped: usize,
    /// 제공자 응답이 출력 검사까지 간 실행 수(검사에 걸렸어도 센다). 0이면 견줄 것이 없다.
    pub responses: usize,
    /// 출력 검사에 걸린 응답 수.
    pub guard_rejections: usize,
    /// 답변·요약으로 보이는 실행 수: 출력 검사가 길이 비율·용어 손실로 응답을 거부했거나, LLM 결과가 기준 텍스트와
    /// CER [`ANSWER_CER`] 를 넘게 다르다(기준은 평가 항목이면 정답, 트레이스면 이번 LLM 입력).
    pub answer_suspects: usize,
    /// 말투 등급 유지: 같은 등급으로 짝지은 문장 수, 짝지은 문장 수(LLM 결과만).
    pub tone_matches: usize,
    pub tone_pairs: usize,
    /// 영어 용어: 나온 수, 셀 용어 수(LLM 결과만).
    pub term_hits: usize,
    pub term_total: usize,
}

impl VariantMetrics {
    pub(crate) fn of(
        report: &RunReport,
        variant: &str,
        probe_terms: &HashMap<String, Vec<String>>,
        vocabulary: &[String],
        scorer: &dyn Scorer,
    ) -> Self {
        let mut m = Self::default();
        for r in report.results.iter().filter(|r| r.variant == variant) {
            m.runs += 1;
            match r.replay.outcome {
                ReplayOutcome::Llm => m.llm += 1,
                ReplayOutcome::Raw => m.raw += 1,
                ReplayOutcome::Skipped | ReplayOutcome::Cancelled => m.skipped += 1,
            }
            m.guard_rejections += r.replay.guard_rejections();
            if r.replay.guard.as_array().is_some_and(|g| !g.is_empty()) {
                m.responses += 1;
            }
            let guard_answer = r.replay.guard.as_array().is_some_and(|guards| {
                guards.iter().any(|g| {
                    g["passed"] == false
                        && matches!(g["failure"].as_str(), Some("length_ratio" | "term_loss"))
                })
            });
            let (Some(input), Some(text)) = (&r.input, &r.replay.text) else {
                m.answer_suspects += usize::from(guard_answer);
                continue;
            };
            if r.replay.outcome != ReplayOutcome::Llm {
                m.answer_suspects += usize::from(guard_answer);
                continue;
            }
            let reference = match &r.eval_item {
                Some(_) => r.original.final_text.as_ref().unwrap_or(input),
                None => input,
            };
            let far = scorer
                .cer(reference.expose(), text.expose())
                .is_some_and(|cer| cer > ANSWER_CER);
            m.answer_suspects += usize::from(guard_answer || far);

            let tone = tone::level_retention(input.expose(), text.expose());
            m.tone_matches += tone.same;
            m.tone_pairs += tone.scored;

            let terms: Vec<String> = match &r.eval_item {
                Some(item) => probe_terms.get(item).cloned().unwrap_or_default(),
                None => vocabulary
                    .iter()
                    .filter(|t| scorer.term_hits(input.expose(), std::slice::from_ref(t)) == 1)
                    .cloned()
                    .collect(),
            };
            m.term_hits += scorer.term_hits(text.expose(), &terms);
            m.term_total += terms.len();
        }
        m
    }

    pub fn tone_rate(&self) -> Option<f64> {
        rate(self.tone_matches, self.tone_pairs)
    }

    pub fn term_rate(&self) -> Option<f64> {
        rate(self.term_hits, self.term_total)
    }

    fn to_json(&self) -> Value {
        json!({
            "runs": self.runs,
            "llm": self.llm,
            "raw": self.raw,
            "skipped": self.skipped,
            "responses": self.responses,
            "guard_rejections": self.guard_rejections,
            "answer_suspects": self.answer_suspects,
            "tone_retention": { "same": self.tone_matches, "pairs": self.tone_pairs, "rate": self.tone_rate() },
            "term_accuracy": { "hits": self.term_hits, "total": self.term_total, "rate": self.term_rate() },
        })
    }
}

fn rate(hits: usize, total: usize) -> Option<f64> {
    (total > 0).then(|| hits as f64 / total as f64)
}

/// 제안의 경고. 하나라도 있으면 `apply` 는 `--force` 없이 거부한다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalWarning {
    /// `answers_increased`·`term_accuracy_dropped`·`not_checked`.
    pub code: &'static str,
    pub message: String,
}

/// 설계 「안전장치」의 둘(답변·요약이 늘었다, 용어 정확도가 떨어졌다)과, 비교할 LLM 결과가 없을 때.
pub fn compare(before: &VariantMetrics, after: &VariantMetrics) -> Vec<ProposalWarning> {
    let mut warnings = Vec::new();
    if before.responses == 0 || after.responses == 0 {
        warnings.push(ProposalWarning {
            code: "not_checked",
            message: format!(
                "회귀 확인에서 출력 검사까지 간 응답이 없어 비교하지 못했습니다(변경 전 {}개, 변경 후 {}개). 트레이스·평가 세트·체인을 확인하세요",
                before.responses, after.responses
            ),
        });
    }
    if after.answer_suspects > before.answer_suspects {
        warnings.push(ProposalWarning {
            code: "answers_increased",
            message: format!(
                "답변·요약으로 보이는 결과가 늘었습니다({} → {})",
                before.answer_suspects, after.answer_suspects
            ),
        });
    }
    if let (Some(b), Some(a)) = (before.term_rate(), after.term_rate())
        && a < b
    {
        warnings.push(ProposalWarning {
            code: "term_accuracy_dropped",
            message: format!(
                "영어 용어 정확도가 떨어졌습니다({:.1}% → {:.1}%)",
                b * 100.0,
                a * 100.0
            ),
        });
    }
    warnings
}

/// 회귀 확인을 마친 제안. 제안 행에 [`Self::patch_json`]·[`Self::preview_json`] 을 넣는다.
pub struct ProposalOutcome {
    pub patch_json: Value,
    pub parts: Vec<Part>,
    /// 건너뛴 것(이미 있는 줄·예시, 팩의 없는 프로필).
    pub notes: Vec<String>,
    /// 얹은 설정의 검증 경고.
    pub config_warnings: Vec<String>,
    pub eval_set: EvalSet,
    pub before: VariantMetrics,
    pub after: VariantMetrics,
    pub warnings: Vec<ProposalWarning>,
    pub report: RunReport,
}

impl ProposalOutcome {
    fn warnings_json(&self) -> Value {
        Value::Array(
            self.warnings
                .iter()
                .map(|w| json!({ "code": w.code, "message": w.message }))
                .collect(),
        )
    }

    /// 제안 행의 `preview_json`: 요약만(실행 결과 본문은 `playground/runs/` 파일에 있다).
    pub fn preview_json(&self) -> Value {
        json!({
            "run": {
                "id": self.report.id,
                "file": self.report.saved_to,
                "runs": self.report.estimate.runs,
                "estimated_calls": self.report.estimate.estimated_calls,
                "max_calls": self.report.estimate.max_calls,
                "traces": self.report.trace_ids,
                "eval_items": self.report.eval_items,
            },
            "parts": self.parts.iter().map(|p| p.name()).collect::<Vec<_>>(),
            "notes": self.notes,
            "config_warnings": self.config_warnings,
            "eval_set": self.eval_set.to_json(),
            "metrics": { BEFORE: self.before.to_json(), AFTER: self.after.to_json() },
            "warnings": self.warnings_json(),
        })
    }

    /// `--json` 출력(제안 ID 는 부르는 쪽이 넣는다). 다시 돌린 결과 본문을 싣는다.
    pub fn to_json(&self) -> Value {
        let mut value = self.preview_json();
        value["results"] = Value::Array(self.report.results.iter().map(|r| r.to_json()).collect());
        value["run_warnings"] = json!(self.report.warnings);
        value
    }
}

/// 제안 행의 `preview_json` 에서 경고 코드들을 읽는다(`apply` 가 `--force` 를 볼 때).
pub fn preview_warnings(preview: &Value) -> Vec<String> {
    preview["warnings"]
        .as_array()
        .map(|ws| {
            ws.iter()
                .filter_map(|w| w["message"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}
