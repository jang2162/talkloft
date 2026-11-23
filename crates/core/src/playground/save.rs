//! 데스크톱 플레이그라운드의 「프로필로 저장」(D-69, playground.md 「프로필로 저장」)에서 core 가 맡는 것: 덮어쓰기
//! 경합을 가를 해시와 「저장 전 확인」(최근 발화를 바꾸기 전·후로 다시 돌림).
//!
//! 저장할 값을 설정 DB 에 쓰는 것은 앱이 쓰기 경로(runtime `settings::write_playground`)로 한다. 이 모듈은 아무 DB 에도
//! 쓰지 않는다 — 기록 DB 는 [`ReadOnlyStore`] 로만 받는다. 저장 전 확인의 지표·경고는 `prompt propose` 의 회귀 확인과
//! 같은 것([`VariantMetrics`]·[`compare`])이다.

use std::collections::{BTreeSet, HashMap};

use sha2::{Digest, Sha256};
use talkloft_config::ConfigSet;
use talkloft_config::settings::{Part, Settings};
use talkloft_store::{ReadOnlyStore, Utterance};

use super::bench::{PlaygroundValues, apply_values};
use super::experiment::{
    CallEstimate, Experiment, ExperimentKind, PreparedVariant, ReplayFrom, Subject, plan,
};
use super::patch::base_digest;
use super::proposal::{AFTER, BEFORE, ProposalWarning, Scorer, VariantMetrics, compare};
use super::variant::Variant;
use super::{LlmChains, PlaygroundError, RunReport, RunSink};

/// 저장 전 확인에 다시 돌릴 최근 발화 수(D-69 「프로필로 저장」).
pub const SAVE_CHECK_TRACES: usize = 20;

/// 덮어쓰기가 묶는 해시: 그 프로필 항목(`id` 와 저장된 본문)만 본다. 다른 프로필·공통 칸이 바뀌어도 그대로다 — 덮어쓰기는
/// 그 프로필의 칸만 쓰므로 그것만 같으면 실험이 본 값 위에 얹는다. 프로필 없음(`None`)은 늘 같은 값이고, 없는 프로필은
/// 있던 때와 다르다.
pub fn profile_digest(settings: &Settings, id: Option<&str>) -> String {
    let mut hasher = Sha256::new();
    match id {
        None => hasher.update(b"no-profile"),
        Some(id) => {
            hasher.update(id.as_bytes());
            hasher.update([0]);
            match settings.profiles.items.iter().find(|e| e.key == id) {
                Some(entry) => {
                    hasher.update(serde_json::to_vec(&entry.body).expect("값은 JSON 으로 바뀐다"))
                }
                None => hasher.update(b"missing"),
            }
        }
    }
    hex(hasher.finalize().as_slice())
}

/// 공통 지침을 함께 저장할 때 묶는 해시(공통 지침 몫, `prompt apply` 의 `base_digest` 와 같은 계산). 공통 지침은 통째로
/// 덮어쓰는 값이라 그사이 다른 곳에서 바뀌었으면 쓰지 않는다.
pub fn rules_digest(settings: &Settings) -> String {
    base_digest(settings, &[Part::PromptRules])
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::from("sha256:");
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// 저장 전 확인의 발화: 시작 프로필로 받아쓴 것(`None` 이면 프로필 없이 받아쓴 것) 중 STT 원문이 있는 것, 새것부터
/// `limit` 개. 원문이 없는 발화(실패·취소)는 사전 치환부터 다시 돌 글이 없어 빼고 다음 것을 고른다.
pub fn save_check_traces(
    store: &ReadOnlyStore,
    profile_id: Option<&str>,
    limit: usize,
) -> talkloft_store::Result<Vec<Utterance>> {
    let mut out = Vec::new();
    for utterance in store.recent_utterances(u32::MAX)? {
        if out.len() >= limit {
            break;
        }
        let f = &utterance.fields;
        if f.profile_id.as_deref() != profile_id
            || f.raw_text.is_none()
            || f.replaced_text.is_none()
        {
            continue;
        }
        out.push(utterance);
    }
    Ok(out)
}

/// 계획을 마친 저장 전 확인. 예상 호출 수를 보이고 [`SaveCheckPlan::run`] 으로 돌린다.
pub struct SaveCheckPlan {
    experiment: Experiment,
    traces: usize,
    /// 용어 정확도를 잴 사전 용어(변경 전·후 사전의 합집합).
    vocabulary: Vec<String>,
}

/// 변경 전(`before`: 시작 프로필의 저장값)과 변경 후(`after`: 저장할 값)를 두 변형으로, 고른 발화를 사전 치환부터 다시
/// 돌리는 계획. 두 변형 모두 시작 프로필로 고정한다 — 새 프로필은 아직 받아쓴 발화가 없어, 발화마다 그 프로필로 돌면
/// 변경 후가 변경 전과 같아진다. 기기 칸(약한 조각 문턱)은 STT 를 돌지 않으므로 쓰지 않는다. 네트워크를 쓰지 않는다.
pub fn plan_save_check(
    base: &ConfigSet,
    before: &PlaygroundValues,
    after: &PlaygroundValues,
    traces: Vec<Utterance>,
) -> Result<SaveCheckPlan, PlaygroundError> {
    let mut variants = Vec::with_capacity(2);
    let mut vocabulary = BTreeSet::new();
    for (name, values) in [(BEFORE, before), (AFTER, after)] {
        let (settings, profile) = apply_values(base, values)?;
        vocabulary.extend(settings.dictionary.vocabulary.iter().cloned());
        variants.push(PreparedVariant {
            name: name.to_owned(),
            variant: Variant::default(),
            settings,
            profile: Some(profile),
            weak_min_dbfs: None,
        });
    }
    let count = traces.len();
    let subjects = traces
        .into_iter()
        .map(|u| Subject::Trace(Box::new(u)))
        .collect();
    Ok(SaveCheckPlan {
        experiment: plan(
            ExperimentKind::Propose,
            ReplayFrom::Replace,
            variants,
            subjects,
        ),
        traces: count,
        vocabulary: vocabulary.into_iter().collect(),
    })
}

impl SaveCheckPlan {
    pub fn estimate(&self) -> CallEstimate {
        self.experiment.estimate()
    }

    /// 다시 돌릴 발화 수. 0 이면 확인할 것이 없다(저장은 막지 않는다).
    pub fn traces(&self) -> usize {
        self.traces
    }

    /// 돌린다. 100회를 넘으면 `confirmed` 가 있어야 한다(A 의 실험과 같다). 결과는 `sink`(`playground/runs/`)에 남는다.
    pub async fn run(
        self,
        confirmed: bool,
        chains: &dyn LlmChains,
        sink: &dyn RunSink,
        scorer: &dyn Scorer,
    ) -> Result<SaveCheck, PlaygroundError> {
        let report = self.experiment.run(confirmed, chains, sink).await?;
        let none = HashMap::new();
        let before = VariantMetrics::of(&report, BEFORE, &none, &self.vocabulary, scorer);
        let after = VariantMetrics::of(&report, AFTER, &none, &self.vocabulary, scorer);
        Ok(SaveCheck {
            traces: self.traces,
            warnings: compare(&before, &after),
            before,
            after,
            report,
        })
    }
}

/// 저장 전 확인의 결과. 경고가 있어도 사람이 저장을 누를 수 있다.
pub struct SaveCheck {
    pub traces: usize,
    pub before: VariantMetrics,
    pub after: VariantMetrics,
    pub warnings: Vec<ProposalWarning>,
    pub report: RunReport,
}
