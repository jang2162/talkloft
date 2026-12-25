//! 다시 돌리기·비교 실험 (playground.md 「CLI」 `replay`·`compare`, 「안전장치」, 「저장소 변경」 끝).
//!
//! 실험은 두 단계다. [`plan_experiment`] 가 트레이스를 읽고 (트레이스 × 변형)마다 시작 텍스트·프로필·정리기를 정해
//! 예상 호출 수를 낸다(네트워크 없음). [`Experiment::run`] 이 확인을 보고, 체인을 만들고, 앱과 같은 정리 경로
//! ([`clean_text`])로 돌린 뒤 결과를 [`RunSink`] 에 남긴다.
//!
//! 다시 돌리기는 기록 당시 설정을 되살리지 않는다. 지금 설정에 변형을 얹은 설정으로 돈다 — 기록에는 프롬프트 버전
//! ID 와 매개변수만 있고 그때의 설정 전체는 없다. 같은 프롬프트였는지는 결과의 `prompt_version_id` 로 본다.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Value, json};
use talkloft_config::{ConfigSet, Profile};
use talkloft_store::{PromptVersionSource, ReadOnlyStore, UnixMillis, Utterance, UtteranceMode};
use tokio::time::Instant;

use super::query::{TraceQuery, resolve};
use super::variant::Variant;
use super::{PlaygroundError, no_profile};
use crate::audio::AudioChunk;
use crate::cancel::CancelToken;
use crate::chain::{LlmChain, LlmOutput, SttChain};
use crate::cleaner::Cleaner;
use crate::replace::Replacer;
use crate::sensitive::Sensitive;
use crate::trace::{
    attempts_value, chunk_attempts_value, clean_text, guard_value, params_json, weak_chunks_value,
};
use crate::transcriber::{
    ContextTerms, StreamingTranscriber, SttSettings, Transcript, TranscriptStatus,
};

/// 한 번에 확인 없이 돌리는 예상 호출 수의 상한(playground.md 「안전장치」). 넘으면 [`Experiment::run`] 이
/// `confirmed` 없이는 거부한다.
pub const CALL_LIMIT: u64 = 100;

/// 어느 단계부터 다시 돌리나.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayFrom {
    /// 보관된 오디오(최근 오디오 보관, D-17)로 STT 부터: 지금 VAD 설정으로 다시 자르고 변형을 얹은 설정의 STT 로
    /// 받아쓴 뒤 사전 치환·LLM. 오디오가 없는 트레이스는 `skipped`(`no_audio`)다.
    Stt,
    /// 트레이스의 STT 원문(`raw_text`)에 지금(변형을 얹은) 사전 치환을 적용한 뒤 LLM.
    Replace,
    /// 트레이스의 치환 후 텍스트(`replaced_text`, 그때의 LLM 입력)로 LLM 만.
    Llm,
}

impl ReplayFrom {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Stt => "stt",
            Self::Replace => "replace",
            Self::Llm => "llm",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "stt" => Some(Self::Stt),
            "replace" => Some(Self::Replace),
            "llm" => Some(Self::Llm),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExperimentKind {
    Replay,
    Compare,
    /// `prompt propose` 의 회귀 확인(변경 전·후 두 변형).
    Propose,
}

impl ExperimentKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Replay => "replay",
            Self::Compare => "compare",
            Self::Propose => "propose",
        }
    }
}

/// 트레이스가 아닌 다시 돌리기 대상: 평가 세트 항목(playground.md 「안전장치」의 답변 함정 범주). 오디오가 없으므로
/// `raw` 를 STT 원문으로 보고 그 변형의 사전 치환부터 돈다.
#[derive(Clone, Debug)]
pub struct Probe {
    /// 평가 항목 ID(`code-001`). 내용이 아니라 로그에 실어도 된다.
    pub id: String,
    /// 항목의 프로필. 지금 설정에 없으면 프로필 없음 + `profile_missing`.
    pub profile_id: Option<String>,
    /// 말한 그대로(`verbatim`).
    pub raw: Sensitive<String>,
    /// 원하는 최종 결과(`expected`). 결과의 「원래」 자리에 보인다.
    pub expected: Option<Sensitive<String>>,
    /// 대소문자까지 나와야 하는 영어 용어.
    pub terms: Vec<String>,
}

/// 다시 돌릴 대상 하나.
pub(crate) enum Subject {
    Trace(Box<Utterance>),
    Probe(Probe),
    /// 데스크톱 플레이그라운드의 텍스트(D-69): 「텍스트」 입력, 또는 앞 단계의 지금 글로 ③·④부터 다시 돌 때. `from` 은
    /// `Replace`(사전 치환부터) 또는 `Llm`(그대로 LLM 입력)이다. `context` 는 맥락(선택 텍스트·명령 방식)을 가져올
    /// 트레이스다 — 지난 발화를 앞 단계부터 다시 돌 때 그 발화의 맥락을 그대로 싣는다.
    Text {
        text: Sensitive<String>,
        from: ReplayFrom,
        context: Option<Box<Utterance>>,
    },
    /// 데스크톱 플레이그라운드의 녹음(D-69): 메모리의 오디오를 음성 인식부터. `context` 는 텍스트와 같다.
    Recording {
        pcm: Arc<[f32]>,
        context: Option<Box<Utterance>>,
    },
}

impl Subject {
    fn profile_id(&self) -> Option<&str> {
        match self {
            Self::Trace(u) => u.fields.profile_id.as_deref(),
            Self::Probe(p) => p.profile_id.as_deref(),
            Self::Text { .. } | Self::Recording { .. } => None,
        }
    }

    /// 맥락 방식·명령 방식을 볼 발화: 트레이스 자신, 또는 텍스트가 맥락을 가져온 트레이스.
    fn context_utterance(&self) -> Option<&Utterance> {
        match self {
            Self::Trace(u) => Some(u),
            Self::Text { context, .. } | Self::Recording { context, .. } => context.as_deref(),
            Self::Probe(_) => None,
        }
    }

    /// 로그·결과에 싣는 ID. 텍스트는 내용이 아니라 고정된 이름이다.
    fn label(&self) -> String {
        match self {
            Self::Trace(u) => u.id.to_string(),
            Self::Probe(p) => format!("eval:{}", p.id),
            Self::Text { .. } => "text".to_owned(),
            Self::Recording { .. } => "recording".to_owned(),
        }
    }
}

/// 실험 요청. 변형 이름이 없으면 `v1`, `v2`… 로 채운다.
#[derive(Clone, Debug)]
pub struct ExperimentRequest {
    pub kind: ExperimentKind,
    pub traces: TraceQuery,
    pub variants: Vec<Variant>,
    pub from: ReplayFrom,
}

/// 예상 호출 수(playground.md 「안전장치」).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CallEstimate {
    /// (트레이스 × 변형) 실행 수.
    pub runs: u64,
    /// LLM 단계까지 가는 실행 수: 시작 텍스트가 있고, 건너뛰기(`disabled`·`short_utterance`)에 걸리지 않고, 체인이
    /// 비지 않은 것. 정상 경로의 호출 수이고 [`CALL_LIMIT`] 와 비교하는 값이다.
    pub estimated_calls: u64,
    /// 폴백이 끝까지 가면 실행마다 체인 칸 수만큼 부른다. 그 합.
    pub max_calls: u64,
}

impl CallEstimate {
    pub fn needs_confirmation(&self) -> bool {
        self.estimated_calls > CALL_LIMIT
    }
}

/// 설정으로 LLM 체인을 만든다. 네트워크를 아는 제공자는 runtime 이 만든다(규칙 1).
pub trait LlmChains: Send + Sync {
    /// 변형 하나의 설정으로 체인 만들 준비(제공자·키). 변형마다 한 번, 그 변형에 LLM 을 부를 실행이 있을 때만 부른다.
    fn prepare(&self, settings: Arc<ConfigSet>) -> Result<Box<dyn VariantChains>, String>;
}

/// 변형 하나의 체인들.
pub trait VariantChains: Send + Sync {
    /// 이름 순서대로 체인(`raw` 는 core 가 붙인다).
    fn chain(&self, names: &[String]) -> Result<LlmChain, String>;
    /// 사람에게 알릴 것(키를 얻지 못한 제공자 등). 내용은 없다.
    fn warnings(&self) -> Vec<String> {
        Vec::new()
    }
}

/// `--from stt` 의 재료: 보관된 오디오와 설정으로 만든 STT. 파일과 STT 엔진을 아는 쪽(runtime)이 만든다(규칙 1).
pub trait SttReplay: Send + Sync {
    /// 변형 하나의 설정으로 STT 만들 준비. 변형마다 한 번, 그 변형에 STT 부터 돌 실행이 있을 때만 부른다.
    /// `weak_min_dbfs` 는 그 변형의 약한 조각 문턱(D-67·D-69 기기 칸)이고 `None` 이면 내장값이다.
    fn prepare(
        &self,
        settings: Arc<ConfigSet>,
        weak_min_dbfs: Option<f32>,
    ) -> Result<Arc<dyn VariantStt>, String>;
}

/// 변형 하나의 STT. 두 메서드 모두 블로킹일 수 있다(모델 올리기, 녹음 전체에 VAD) — core 가 블로킹 스레드에서 부른다.
pub trait VariantStt: Send + Sync {
    /// 이 프로필(`None` 이면 프로필 없음)로 앱이 쓰는 STT 체인과 요청 설정(언어·용어). 맥락 용어는 core 가 채운다.
    fn stt(&self, profile: Option<&Profile>) -> Result<(Arc<SttChain>, SttSettings), String>;
    /// 기록의 `audio_path` 의 오디오를 지금 VAD 설정으로 자른 조각. 보관 오디오가 없으면(지워짐·다른 꼴의 경로)
    /// `None`.
    fn chunks(&self, audio_path: &str) -> Result<Option<Vec<AudioChunk>>, String>;
    /// 메모리의 녹음 전체(16 kHz 모노)를 지금 VAD 설정과 이 변형의 약한 조각 문턱으로 자른 조각(D-69 녹음 입력).
    fn segment(&self, pcm: &[f32]) -> Result<Vec<AudioChunk>, String>;
}

/// 실행 결과를 남길 자리(`playground/runs/`). 받아쓴 내용이 들어 있다.
///
/// 줄 단위로 남긴다: 첫 호출 전에 [`RunSink::open`] 으로 열어 머리 줄을 쓰고, 결과가 나올 때마다 한 줄을 덧붙이고,
/// 끝에 `{"type":"end",…}` 를 쓴다. 중간에 끊겨도(Ctrl-C) 이미 쓴 호출의 결과가 남고, 끝 줄이 없어 덜 끝난 실행인
/// 것을 안다(리뷰 사소 4).
pub trait RunSink: Send + Sync {
    /// 실행 하나의 기록을 연다. 열지 못하면 실행은 아무것도 부르지 않고 실패한다.
    fn open(&self, run_id: &str, kind: ExperimentKind) -> Result<Box<dyn RunWriter>, String>;
}

/// 열린 실행 기록 하나.
pub trait RunWriter: Send {
    /// JSON 한 줄(줄바꿈 없이)을 덧붙인다. 못 쓰면 실행은 다음 호출 전에 멈춘다.
    fn line(&mut self, line: &str) -> Result<(), String>;
    /// 끝낸다. 남긴 자리(파일 경로 등)를 돌려준다.
    fn finish(self: Box<Self>) -> Result<String, String>;
}

pub(crate) struct PreparedVariant {
    pub(crate) name: String,
    pub(crate) variant: Variant,
    pub(crate) settings: Arc<ConfigSet>,
    /// 대상과 상관없이 쓸 프로필(데스크톱 플레이그라운드의 시작 프로필에 실험 값을 얹은 것, D-69). `None` 이면
    /// 트레이스의 프로필을 지금 설정에서 찾는다(`replay`·`compare`·`propose`).
    pub(crate) profile: Option<Profile>,
    /// 약한 조각 문턱(데스크톱 플레이그라운드의 기기 칸). `None` 이면 내장값이다.
    pub(crate) weak_min_dbfs: Option<f32>,
}

/// 실행 하나를 어떻게 할지.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plan {
    Call,
    /// 부르지 않는다. 사유는 `no_input`(시작 텍스트 없음) 또는 [`crate::SkipReason`] 의 이름.
    Skip(&'static str),
}

struct Job {
    subject: usize,
    variant: usize,
    profile_id: Option<String>,
    profile_missing: bool,
    input: Option<Sensitive<String>>,
    dictionary_hits: Option<usize>,
    replace: Option<ReplaceStep>,
    cleaner: Cleaner,
    chain: Vec<String>,
    plan: Plan,
    context: Option<ReplayContext>,
    /// `--from stt`: 받아쓸 오디오(보관 오디오의 `audio_path` 나 화면의 녹음). 있으면 실행 때 STT 부터 돌아 `input` 을
    /// 채운다.
    audio: Option<JobAudio>,
    /// `--from stt`: STT 를 고를 프로필(앱의 녹음 시작과 같다). 프로필 없음이면 `None`.
    stt_profile: Option<Profile>,
    /// `--from stt`: 저장된 선택 텍스트에서 다시 뽑은 STT 맥락 용어(D-20 「STT 단계」, D-65).
    context_terms: Vec<String>,
}

/// STT 부터 받아쓸 오디오.
#[derive(Clone)]
enum JobAudio {
    /// 보관 오디오(`utterance.audio_path`).
    Kept(String),
    /// 화면의 녹음(메모리).
    Memory(Arc<[f32]>),
}

/// 맥락 방식(D-20)으로 기록된 발화를 어떻게 다시 돌렸나(selection-context.md 「기록」 끝 문단).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayContext {
    /// 저장된 선택 텍스트를 같은 자리(`<SELECTED_TEXT>`)에 실어 같은 조건으로.
    SelectedText,
    /// 선택 텍스트를 저장하지 않아(`history.store_context: false`) 맥락 없이.
    NotStored,
}

impl ReplayContext {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SelectedText => "selected_text",
            Self::NotStored => "not_stored",
        }
    }

    /// 트레이스가 맥락 방식이나 명령 방식이면 다시 돌릴 맥락과 그 선택 텍스트. 아니면 `None`.
    fn of(utterance: &Utterance) -> Option<(Self, Option<Sensitive<String>>)> {
        let f = &utterance.fields;
        if !matches!(
            f.mode,
            Some(UtteranceMode::DictateWithContext | UtteranceMode::Command)
        ) {
            return None;
        }
        Some(match &f.selected_text {
            Some(text) => (Self::SelectedText, Some(Sensitive::from(text.clone()))),
            None => (Self::NotStored, None),
        })
    }
}

/// 계획을 마친 실험. 예상 호출 수를 보이고 [`Experiment::run`] 으로 돌린다.
pub struct Experiment {
    id: String,
    kind: ExperimentKind,
    from: ReplayFrom,
    created_at: UnixMillis,
    variants: Vec<PreparedVariant>,
    subjects: Vec<Subject>,
    jobs: Vec<Job>,
    estimate: CallEstimate,
}

/// 트레이스를 읽고 실행을 계획한다. 네트워크를 쓰지 않는다. 없는 발화·변형 오류·`compare --from stt` 는 여기서
/// 실패한다.
pub fn plan_experiment(
    store: &ReadOnlyStore,
    settings: &ConfigSet,
    request: ExperimentRequest,
) -> Result<Experiment, PlaygroundError> {
    // `compare` 는 설계대로 `replace`·`llm` 만이다(playground.md 「CLI」). 변형은 STT 를 바꾸지 않아 변형마다 같은
    // 받아쓰기를 되풀이하게 된다.
    if request.from == ReplayFrom::Stt && request.kind != ExperimentKind::Replay {
        return Err(PlaygroundError::SttCompare);
    }
    let mut variants = Vec::with_capacity(request.variants.len());
    for (i, variant) in request.variants.into_iter().enumerate() {
        let name = variant
            .name
            .clone()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| format!("v{}", i + 1));
        if variants.iter().any(|v: &PreparedVariant| v.name == name) {
            return Err(PlaygroundError::DuplicateVariant(name));
        }
        let applied = variant
            .apply(settings)
            .map_err(|message| PlaygroundError::Variant {
                name: name.clone(),
                message,
            })?;
        variants.push(PreparedVariant {
            name,
            variant,
            settings: applied,
            profile: None,
            weak_min_dbfs: None,
        });
    }
    let traces = resolve(store, &request.traces)?;
    Ok(plan(
        request.kind,
        request.from,
        variants,
        traces
            .into_iter()
            .map(|u| Subject::Trace(Box::new(u)))
            .collect(),
    ))
}

/// 이름과 이미 만든 설정으로 실험을 계획한다(`prompt propose` 의 변경 전·후). 트레이스는 `--from replace` 로, 평가
/// 항목은 `raw` 에서 치환부터 돈다.
pub(crate) fn plan_settings(
    store: &ReadOnlyStore,
    kind: ExperimentKind,
    variants: Vec<(String, Arc<ConfigSet>)>,
    traces: &TraceQuery,
    probes: Vec<Probe>,
) -> Result<Experiment, PlaygroundError> {
    let variants = variants
        .into_iter()
        .map(|(name, settings)| PreparedVariant {
            name,
            variant: Variant::default(),
            settings,
            profile: None,
            weak_min_dbfs: None,
        })
        .collect();
    let mut subjects: Vec<Subject> = resolve(store, traces)?
        .into_iter()
        .map(|u| Subject::Trace(Box::new(u)))
        .collect();
    subjects.extend(probes.into_iter().map(Subject::Probe));
    Ok(plan(kind, ReplayFrom::Replace, variants, subjects))
}

pub(crate) fn plan(
    kind: ExperimentKind,
    from: ReplayFrom,
    variants: Vec<PreparedVariant>,
    subjects: Vec<Subject>,
) -> Experiment {
    // 치환기는 실행(변형)·프로필마다다: 프로필이 받아쓰기 언어를 바꾸면 합친 사전과 붙는 꼴 방식이 달라진다(D-76).
    let mut replacers: HashMap<(usize, String), Replacer> = HashMap::new();
    let mut cleaners: HashMap<(usize, String), Cleaner> = HashMap::new();
    let mut jobs = Vec::with_capacity(subjects.len() * variants.len());
    for (t, subject) in subjects.iter().enumerate() {
        for (v, prepared) in variants.iter().enumerate() {
            let set = &prepared.settings;
            let (profile, profile_missing) = match &prepared.profile {
                Some(fixed) => (fixed.clone(), false),
                None => trace_profile(set, subject.profile_id()),
            };
            let profile = prepared.variant.profile(profile);
            let cleaner = cleaners
                .entry((v, profile.id.clone()))
                .or_insert_with(|| {
                    // `source` 는 프롬프트 버전을 기록할 때만 쓰인다. 다시 돌리기는 기록하지 않는다.
                    Cleaner::for_set(&profile, set, PromptVersionSource::AppUpdate)
                })
                .clone();
            let replacer = replacers
                .entry((v, profile.id.clone()))
                .or_insert_with(|| Replacer::for_language(&set.resolve_language(Some(&profile))))
                .clone();
            // 맥락 방식 발화는 저장된 선택 텍스트로 재현한다. 짧은 발화 건너뛰기는 앱과 같이 맥락보다 먼저다.
            // 명령 방식(D-20) 발화는 명령 정리기로 다시 쓴다. 선택 텍스트를 저장하지 않았으면 다시 쓸 글이 없어 부르지
            // 않는다(맥락 없이 돌리면 정리 결과가 되어 비교할 수 없다).
            let command = subject
                .context_utterance()
                .is_some_and(|u| u.fields.mode == Some(UtteranceMode::Command));
            let (cleaner, context) = match subject.context_utterance().and_then(ReplayContext::of) {
                Some((context, Some(text))) if command => (Cleaner::command(text), Some(context)),
                Some((context, text)) => (cleaner.with_selected_text(text), Some(context)),
                None => (cleaner, None),
            };
            let no_selection = command && context == Some(ReplayContext::NotStored);
            // 앱은 전사가 이어지지 않으면(STT 실패·취소) 치환하지 않는다 — `replaced_text` 가 없다. `--from replace`
            // 도 그런 발화는 다시 돌리지 않는다.
            let (input, replace) = match (subject, from) {
                (Subject::Probe(probe), _) => {
                    let (text, step) = ReplaceStep::run(&replacer, &probe.raw);
                    (Some(text), Some(step))
                }
                (Subject::Text { text, from, .. }, _) => match from {
                    ReplayFrom::Llm => (Some(text.clone()), None),
                    // `plan_playground` 이 `Stt` 를 거부한다. 남는 것은 사전 치환부터다.
                    ReplayFrom::Replace | ReplayFrom::Stt => {
                        let (text, step) = ReplaceStep::run(&replacer, text);
                        (Some(text), Some(step))
                    }
                },
                (Subject::Trace(utterance), ReplayFrom::Llm) => (
                    utterance.fields.replaced_text.clone().map(Sensitive::from),
                    None,
                ),
                (Subject::Trace(utterance), ReplayFrom::Replace) => {
                    match (&utterance.fields.raw_text, &utterance.fields.replaced_text) {
                        (Some(raw), Some(_)) => {
                            let (text, step) =
                                ReplaceStep::run(&replacer, &Sensitive::from(raw.clone()));
                            (Some(text), Some(step))
                        }
                        _ => (None, None),
                    }
                }
                // 받아쓰기는 실행 때 한다(`Experiment::run_with_stt`).
                (Subject::Trace(_) | Subject::Recording { .. }, _) => (None, None),
            };
            let dictionary_hits = replace.as_ref().map(|r| r.hits.len());
            let input = input.filter(|t| !t.expose().trim().is_empty());
            let audio = match subject {
                Subject::Trace(utterance) if from == ReplayFrom::Stt => {
                    Some(utterance.fields.audio_path.clone().map(JobAudio::Kept))
                }
                Subject::Recording { pcm, .. } => Some(Some(JobAudio::Memory(Arc::clone(pcm)))),
                _ => None,
            };
            let plan = match (&audio, &input) {
                (Some(None), _) => Plan::Skip("no_audio"),
                (Some(Some(_)), _) if no_selection => Plan::Skip("no_selection"),
                (Some(Some(_)), _) => Plan::Call,
                (None, None) => Plan::Skip("no_input"),
                (None, Some(_)) if no_selection => Plan::Skip("no_selection"),
                (None, Some(text)) => match cleaner.skip_reason(text) {
                    Some(reason) => Plan::Skip(reason.as_str()),
                    None => Plan::Call,
                },
            };
            let context_terms = match subject.context_utterance() {
                Some(utterance) if audio.is_some() => ReplayContext::of(utterance)
                    .and_then(|(_, text)| text)
                    .map(|text| crate::selection::context_terms(text.expose()))
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            // 명령 방식은 앱과 같이 프로필 `command_chain` → `chain` → `llm.chain`(D-20 「설정」).
            let chain = if command {
                talkloft_config::command_chain(Some(&profile), &set.config.llm.chain).to_vec()
            } else {
                profile
                    .llm
                    .chain
                    .clone()
                    .unwrap_or_else(|| set.config.llm.chain.clone())
            };
            jobs.push(Job {
                subject: t,
                variant: v,
                profile_id: (!profile.id.is_empty()).then(|| profile.id.clone()),
                profile_missing,
                input,
                dictionary_hits,
                replace,
                cleaner,
                chain,
                plan,
                context,
                stt_profile: (audio.is_some() && !profile.id.is_empty()).then(|| profile.clone()),
                audio: audio.flatten(),
                context_terms,
            });
        }
    }
    let estimate = estimate(&jobs);
    Experiment {
        id: ulid::Ulid::from_datetime(std::time::SystemTime::now()).to_string(),
        kind,
        from,
        created_at: UnixMillis::now(),
        variants,
        subjects,
        jobs,
        estimate,
    }
}

/// 트레이스의 프로필을 지금 설정에서 찾는다. 기록이 프로필 없음(`NULL`)이면 앱처럼 프로필 없음, 그 프로필이 지금
/// 설정에 없으면(지웠다) 프로필 없음으로 돌고 `true` 를 함께 돌려준다.
fn trace_profile(settings: &ConfigSet, id: Option<&str>) -> (Profile, bool) {
    match id.filter(|id| !id.is_empty()) {
        None => (no_profile(), false),
        Some(id) => match settings.profiles.get(id) {
            Some(profile) => (profile.clone(), false),
            None => (no_profile(), true),
        },
    }
}

fn estimate(jobs: &[Job]) -> CallEstimate {
    let mut e = CallEstimate {
        runs: jobs.len() as u64,
        ..CallEstimate::default()
    };
    for job in jobs.iter().filter(|j| j.plan == Plan::Call) {
        if !job.chain.is_empty() {
            e.estimated_calls += 1;
        }
        e.max_calls += job.chain.len() as u64;
    }
    e
}

impl Experiment {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn estimate(&self) -> CallEstimate {
        self.estimate
    }

    /// 확인을 보고, 체인을 모두 만든 뒤(만들지 못하면 아무것도 부르지 않고 실패) 실행마다 정리하고, 결과를 `sink`
    /// 에 남긴다. 남기지 못하면 실패다 — 결과가 어디에도 없는 실행을 성공으로 보이지 않는다.
    ///
    /// `confirmed` 는 사람이 예상 호출 수를 보고 확인했는가(CLI 의 `--yes`)다. [`CALL_LIMIT`] 를 넘으면 필요하다.
    /// 한 실행씩 차례로 돈다 — 로컬 LLM 서버는 한 번에 하나를 처리한다.
    pub async fn run(
        self,
        confirmed: bool,
        chains: &dyn LlmChains,
        sink: &dyn RunSink,
    ) -> Result<RunReport, PlaygroundError> {
        self.run_with_stt(confirmed, chains, None, sink).await
    }

    /// [`Experiment::run`] 과 같되 `--from stt` 의 STT 를 받는다. STT 부터 돌 실행이 있는데 `stt` 가 없으면 아무것도
    /// 부르지 않고 실패한다. STT 체인도 LLM 체인처럼 첫 호출 전에 모두 만든다(못 만들면 아무것도 부르지 않는다).
    pub async fn run_with_stt(
        self,
        confirmed: bool,
        chains: &dyn LlmChains,
        stt: Option<&dyn SttReplay>,
        sink: &dyn RunSink,
    ) -> Result<RunReport, PlaygroundError> {
        self.run_cancellable(confirmed, chains, stt, sink, CancelToken::new())
            .await
    }

    /// [`Experiment::run_with_stt`] 과 같되 바깥에서 멈출 수 있다. 데스크톱 플레이그라운드는 받아쓰기가 시작되면 이
    /// 토큰을 울린다 — 받아쓰기가 이긴다(D-69). 울린 뒤의 실행은 STT·LLM 을 부르지 않고 `cancelled` 로 남으며, 결과는
    /// 그대로 기록한다.
    pub async fn run_cancellable(
        self,
        confirmed: bool,
        chains: &dyn LlmChains,
        stt: Option<&dyn SttReplay>,
        sink: &dyn RunSink,
        cancel: CancelToken,
    ) -> Result<RunReport, PlaygroundError> {
        if self.estimate.needs_confirmation() && !confirmed {
            return Err(PlaygroundError::TooManyCalls {
                estimated: self.estimate.estimated_calls,
                limit: CALL_LIMIT,
            });
        }
        let mut warnings = Vec::new();
        let mut prepared: Vec<Option<Box<dyn VariantChains>>> =
            self.variants.iter().map(|_| None).collect();
        let mut built: HashMap<(usize, Vec<String>), LlmChain> = HashMap::new();
        for job in self.jobs.iter().filter(|j| j.plan == Plan::Call) {
            let key = (job.variant, job.chain.clone());
            if built.contains_key(&key) {
                continue;
            }
            let variant = &self.variants[job.variant];
            let slot = &mut prepared[job.variant];
            if slot.is_none() {
                let chains = chains
                    .prepare(Arc::clone(&variant.settings))
                    .map_err(|e| PlaygroundError::Chain(format!("변형 `{}`: {e}", variant.name)))?;
                warnings.extend(chains.warnings());
                *slot = Some(chains);
            }
            let chain = slot
                .as_ref()
                .expect("prepared above")
                .chain(&job.chain)
                .map_err(|e| PlaygroundError::Chain(format!("변형 `{}`: {e}", variant.name)))?;
            built.insert(key, chain);
        }
        let mut stt_variants: Vec<Option<Arc<dyn VariantStt>>> =
            self.variants.iter().map(|_| None).collect();
        let mut stt_built: HashMap<(usize, String), (Arc<SttChain>, SttSettings)> = HashMap::new();
        for job in self
            .jobs
            .iter()
            .filter(|j| j.plan == Plan::Call && j.audio.is_some())
        {
            let variant = &self.variants[job.variant];
            let slot = &mut stt_variants[job.variant];
            if slot.is_none() {
                let replay = stt
                    .ok_or_else(|| PlaygroundError::Stt("이 실행에는 STT가 없습니다".to_owned()))?;
                *slot = Some(
                    replay
                        .prepare(Arc::clone(&variant.settings), variant.weak_min_dbfs)
                        .map_err(|e| {
                            PlaygroundError::Stt(format!("변형 `{}`: {e}", variant.name))
                        })?,
                );
            }
            let profile_id = job
                .stt_profile
                .as_ref()
                .map(|p| p.id.clone())
                .unwrap_or_default();
            let key = (job.variant, profile_id);
            if stt_built.contains_key(&key) {
                continue;
            }
            let prepared = Arc::clone(slot.as_ref().expect("prepared above"));
            let profile = job.stt_profile.clone();
            let built = tokio::task::spawn_blocking(move || prepared.stt(profile.as_ref()))
                .await
                .map_err(|e| PlaygroundError::Stt(e.to_string()))?
                .map_err(|e| PlaygroundError::Stt(format!("변형 `{}`: {e}", variant.name)))?;
            stt_built.insert(key, built);
        }
        let no_audio = self
            .jobs
            .iter()
            .filter(|j| j.plan == Plan::Skip("no_audio"))
            .count();
        if no_audio > 0 {
            warnings.push(format!(
                "보관된 오디오가 없는 트레이스 {no_audio}개는 건너뜁니다(`history.keep_recent_audio`를 켠 뒤의 최근 발화만 보관됩니다)"
            ));
        }
        warnings.dedup();

        let mut report = RunReport {
            id: self.id,
            kind: self.kind,
            from: self.from,
            created_at: self.created_at,
            variants: self
                .variants
                .iter()
                .map(|v| (v.name.clone(), v.variant.clone()))
                .collect(),
            trace_ids: self
                .subjects
                .iter()
                .filter_map(|s| match s {
                    Subject::Trace(u) => Some(u.id.to_string()),
                    Subject::Probe(_) | Subject::Text { .. } | Subject::Recording { .. } => None,
                })
                .collect(),
            eval_items: self
                .subjects
                .iter()
                .filter_map(|s| match s {
                    Subject::Probe(p) => Some(p.id.clone()),
                    Subject::Trace(_) | Subject::Text { .. } | Subject::Recording { .. } => None,
                })
                .collect(),
            estimate: self.estimate,
            warnings,
            results: Vec::with_capacity(self.jobs.len()),
            saved_to: None,
        };
        // 첫 호출 전에 연다 — 남길 자리가 없으면 아무것도 부르지 않는다.
        let mut writer = sink
            .open(&report.id, report.kind)
            .map_err(PlaygroundError::Save)?;
        writer
            .line(&report.head_json().to_string())
            .map_err(PlaygroundError::Save)?;

        tracing::info!(
            run = %report.id,
            kind = report.kind.as_str(),
            from = report.from.as_str(),
            subjects = self.subjects.len(),
            variants = self.variants.len(),
            estimated_calls = report.estimate.estimated_calls,
            "playground run started"
        );
        for job in &self.jobs {
            let subject = &self.subjects[job.subject];
            let trace_id = subject.label();
            let (mut plan, mut input, mut dictionary_hits, mut replace) = (
                job.plan,
                job.input.clone(),
                job.dictionary_hits,
                job.replace.clone(),
            );
            let mut stt_rerun = None;
            // 바깥 취소는 STT·LLM 체인이 토큰으로 본다(울린 뒤에는 부르지 않고 `cancelled`).
            if let (Plan::Call, Some(audio)) = (job.plan, &job.audio) {
                let prepared =
                    Arc::clone(stt_variants[job.variant].as_ref().expect("prepared above"));
                let audio = audio.clone();
                let memory = matches!(audio, JobAudio::Memory(_));
                let chunks = tokio::task::spawn_blocking(move || match audio {
                    JobAudio::Kept(path) => prepared.chunks(&path),
                    JobAudio::Memory(pcm) => prepared.segment(&pcm).map(Some),
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()));
                match chunks {
                    Ok(Some(chunks)) => {
                        let profile_id = job
                            .stt_profile
                            .as_ref()
                            .map(|p| p.id.clone())
                            .unwrap_or_default();
                        let (chain, base) = &stt_built[&(job.variant, profile_id)];
                        let rerun =
                            transcribe(chain, base, &job.context_terms, chunks, &cancel).await;
                        if rerun.transcript.status == TranscriptStatus::Complete {
                            let replacer = Replacer::for_language(
                                &self.variants[job.variant]
                                    .settings
                                    .resolve_language(job.stt_profile.as_ref()),
                            );
                            let (text, step) = ReplaceStep::run(&replacer, &rerun.transcript.text);
                            dictionary_hits = Some(step.hits.len());
                            replace = Some(step);
                            input = Some(text).filter(|t| !t.expose().trim().is_empty());
                        }
                        plan = match &input {
                            _ if rerun.transcript.status == TranscriptStatus::Cancelled => {
                                Plan::Skip(CANCELLED)
                            }
                            None => Plan::Skip("no_input"),
                            Some(text) => match job.cleaner.skip_reason(text) {
                                Some(reason) => Plan::Skip(reason.as_str()),
                                None => Plan::Call,
                            },
                        };
                        stt_rerun = Some(rerun);
                    }
                    Ok(None) => plan = Plan::Skip("no_audio"),
                    Err(error) => {
                        // 경로와 오류만 남는다(오디오 내용은 없다). 녹음(메모리)에는 읽을 파일이 없으므로 자르기 실패로 나눈다.
                        if memory {
                            tracing::warn!(run = %report.id, %error, "recorded audio not segmentable");
                        } else {
                            tracing::warn!(run = %report.id, utterance = %trace_id, %error, "kept audio not readable");
                        }
                        plan = Plan::Skip("audio_unreadable");
                    }
                }
            }
            let replay = match (plan, &input) {
                (Plan::Call, Some(input)) => {
                    let chain = &built[&(job.variant, job.chain.clone())];
                    // 발화 예산은 실행마다 이 순간부터 잰다(앱은 키를 뗀 순간부터).
                    let cleaned = clean_text(
                        chain,
                        &job.cleaner,
                        input,
                        Instant::now(),
                        &cancel,
                        &trace_id,
                    )
                    .await;
                    Replayed::from_cleaned(cleaned, input)
                }
                (Plan::Skip(CANCELLED), _) => Replayed::cancelled(&job.cleaner),
                (Plan::Skip(reason), _) => Replayed::skipped(reason, &job.cleaner),
                (Plan::Call, None) => Replayed::skipped("no_input", &job.cleaner),
            };
            // 로그에는 실행·발화 ID 와 변형 번호, 결과 종류만 남긴다(D-24). 변형 이름도 사람이 쓴 것이라 싣지 않는다.
            tracing::debug!(
                run = %report.id,
                utterance = %trace_id,
                variant = job.variant,
                outcome = replay.outcome.as_str(),
                "playground replay finished"
            );
            let (trace_id, eval_item, original) = match subject {
                Subject::Trace(u) => (Some(trace_id), None, Original::of(u)),
                Subject::Probe(p) => (None, Some(p.id.clone()), Original::of_probe(p)),
                // 텍스트·녹음에는 원래 결과가 없다. 맥락을 가져온 트레이스는 `trace_id` 로 싣는다.
                Subject::Text { context, .. } | Subject::Recording { context, .. } => (
                    context.as_ref().map(|u| u.id.to_string()),
                    None,
                    Original::none(),
                ),
            };
            let result = RunResult {
                trace_id,
                eval_item,
                variant: self.variants[job.variant].name.clone(),
                profile_id: job.profile_id.clone(),
                profile_missing: job.profile_missing,
                input,
                dictionary_hits,
                replace,
                original,
                replay,
                context: job.context,
                stt: stt_rerun,
            };
            // 결과마다 바로 남긴다. 못 남기면 다음 호출 전에 멈춘다 — 기록 없이 호출 비용을 쓰지 않는다.
            writer
                .line(&result.line_json().to_string())
                .map_err(PlaygroundError::Save)?;
            report.results.push(result);
        }

        writer
            .line(&report.end_json().to_string())
            .map_err(PlaygroundError::Save)?;
        let saved = writer.finish().map_err(PlaygroundError::Save)?;
        tracing::info!(run = %report.id, results = report.results.len(), "playground run finished");
        report.saved_to = Some(saved);
        Ok(report)
    }
}

/// 부르지 않은 실행을 바깥 취소로 표시하는 내부 사유. 결과에는 `cancelled` 종류로만 남는다.
const CANCELLED: &str = "cancelled";

/// 사전 치환 한 번: 걸린 규칙(`match` → `to`, 걸린 순서)과 걸린 시간.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplaceStep {
    pub hits: Vec<ReplaceHit>,
    pub elapsed_us: u64,
}

/// 걸린 치환 규칙 하나. 규칙 문자열이지 받아쓴 내용(`matched`)은 싣지 않는다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplaceHit {
    pub rule: String,
    pub to: String,
}

impl ReplaceStep {
    fn run(replacer: &Replacer, text: &Sensitive<String>) -> (Sensitive<String>, Self) {
        let started = std::time::Instant::now();
        let replaced = replacer.apply(text);
        let elapsed_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        let hits = replaced
            .hits
            .iter()
            .map(|h| ReplaceHit {
                rule: h.rule.clone(),
                to: h.to.clone(),
            })
            .collect();
        (replaced.text, Self { hits, elapsed_us })
    }
}

/// 원래 기록의 결과.
#[derive(Clone, Debug)]
pub struct Original {
    pub final_text: Option<Sensitive<String>>,
    /// STT 원문(`raw_text`). `--from stt` 결과와 견준다.
    pub raw_text: Option<Sensitive<String>>,
    pub replaced_text: Option<Sensitive<String>>,
    pub llm_provider: Option<String>,
    pub llm_model: Option<String>,
    pub llm_skipped_reason: Option<String>,
    pub prompt_version_id: Option<String>,
    pub tone_shift: Option<String>,
    pub ending_changes: Option<i64>,
}

impl Original {
    fn of(u: &Utterance) -> Self {
        let f = &u.fields;
        Self {
            final_text: f.final_text.clone().map(Sensitive::from),
            raw_text: f.raw_text.clone().map(Sensitive::from),
            replaced_text: f.replaced_text.clone().map(Sensitive::from),
            llm_provider: f.llm_provider.clone(),
            llm_model: f.llm_model.clone(),
            llm_skipped_reason: f.llm_skipped_reason.clone(),
            prompt_version_id: f.prompt_version_id.as_ref().map(|p| p.as_str().to_owned()),
            tone_shift: f.tone_shift.clone(),
            ending_changes: f.ending_changes,
        }
    }

    /// 원래 결과가 없는 대상(플레이그라운드의 텍스트).
    fn none() -> Self {
        Self {
            final_text: None,
            raw_text: None,
            replaced_text: None,
            llm_provider: None,
            llm_model: None,
            llm_skipped_reason: None,
            prompt_version_id: None,
            tone_shift: None,
            ending_changes: None,
        }
    }

    /// 평가 항목의 「원래」는 정답(`expected`)이다.
    fn of_probe(p: &Probe) -> Self {
        Self {
            final_text: p.expected.clone(),
            raw_text: Some(p.raw.clone()),
            replaced_text: None,
            llm_provider: None,
            llm_model: None,
            llm_skipped_reason: None,
            prompt_version_id: None,
            tone_shift: None,
            ending_changes: None,
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "final_text": self.final_text.as_ref().map(|t| t.expose()),
            "raw_text": self.raw_text.as_ref().map(|t| t.expose()),
            "replaced_text": self.replaced_text.as_ref().map(|t| t.expose()),
            "llm_provider": self.llm_provider,
            "llm_model": self.llm_model,
            "llm_skipped_reason": self.llm_skipped_reason,
            "prompt_version_id": self.prompt_version_id,
            "tone_shift": self.tone_shift,
            "ending_changes": self.ending_changes,
        })
    }
}

/// 다시 돌린 결과의 종류.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayOutcome {
    /// 제공자가 출력 검사를 통과한 결과를 냈다.
    Llm,
    /// 체인이 모두 실패해 치환 후 텍스트(`raw`)로 끝났다(규칙 10).
    Raw,
    /// 부르지 않았다(시작 텍스트 없음·건너뛰기).
    Skipped,
    Cancelled,
}

impl ReplayOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Llm => "llm",
            Self::Raw => "raw",
            Self::Skipped => "skipped",
            Self::Cancelled => "cancelled",
        }
    }
}

/// 다시 돌린 결과. 트레이스와 같은 정의의 값을 담는다(`llm_attempts_json`·`guard_json`·말투 변화).
#[derive(Clone, Debug)]
pub struct Replayed {
    pub outcome: ReplayOutcome,
    /// 입력했을 텍스트. 건너뛰었으면 앱처럼 시작 텍스트가 그대로 입력됐을 것이지만, 다시 돌린 것이 아니라 비운다.
    pub text: Option<Sensitive<String>>,
    pub provider: Option<String>,
    pub model: Option<String>,
    /// 건너뛴 사유(`no_input`·`disabled`·`short_utterance`) 또는 `raw` 로 끝난 사유(`fallback_*`).
    pub reason: Option<String>,
    pub prompt_version_id: String,
    pub raw_output: Option<Sensitive<String>>,
    pub attempts: Value,
    pub params: Value,
    pub guard: Value,
    /// LLM 입력(이번 시작 텍스트) → 결과의 말투 변화. LLM 이 결과를 냈을 때만(트레이스와 같은 규칙).
    pub tone_shift: Option<String>,
    pub ending_changes: Option<u32>,
    pub llm_ms: Option<u64>,
    pub input_tokens: Option<u32>,
    pub output_tokens: Option<u32>,
}

impl Replayed {
    /// 바깥 취소(받아쓰기가 시작됨)로 부르지 않았거나 받아쓰기를 멈췄다.
    fn cancelled(cleaner: &Cleaner) -> Self {
        Self {
            outcome: ReplayOutcome::Cancelled,
            reason: None,
            ..Self::skipped(CANCELLED, cleaner)
        }
    }

    fn skipped(reason: &str, cleaner: &Cleaner) -> Self {
        Self {
            outcome: ReplayOutcome::Skipped,
            text: None,
            provider: None,
            model: None,
            reason: Some(reason.to_owned()),
            prompt_version_id: cleaner.prompt().version_id().as_str().to_owned(),
            raw_output: None,
            attempts: Value::Array(Vec::new()),
            params: Value::Array(Vec::new()),
            guard: Value::Array(Vec::new()),
            tone_shift: None,
            ending_changes: None,
            llm_ms: None,
            input_tokens: None,
            output_tokens: None,
        }
    }

    fn from_cleaned(cleaned: crate::trace::Cleaned, input: &Sensitive<String>) -> Self {
        let llm = cleaned.llm;
        let (outcome, text, provider, model, reason, input_tokens, output_tokens) = match llm.output
        {
            LlmOutput::Provider { provider, result } => (
                ReplayOutcome::Llm,
                Some(result.text),
                Some(provider),
                Some(result.model),
                None,
                result.input_tokens,
                result.output_tokens,
            ),
            LlmOutput::Raw { text, reason } => (
                ReplayOutcome::Raw,
                Some(text),
                None,
                None,
                Some(reason.as_skipped_reason().to_owned()),
                None,
                None,
            ),
            LlmOutput::Cancelled => (ReplayOutcome::Cancelled, None, None, None, None, None, None),
        };
        debug_assert!(outcome != ReplayOutcome::Raw || text.as_ref() == Some(input));
        Self {
            outcome,
            text,
            provider,
            model,
            reason,
            prompt_version_id: llm.prompt.version_id().as_str().to_owned(),
            raw_output: llm.raw_output,
            attempts: attempts_value(&llm.attempts),
            params: params_json(&llm.params),
            guard: guard_value(&llm.guard),
            tone_shift: cleaned
                .tone
                .as_ref()
                .and_then(|t| t.shift.map(|s| s.to_string())),
            ending_changes: cleaned.tone.as_ref().map(|t| t.ending_changes),
            llm_ms: Some(llm.elapsed_ms),
            input_tokens,
            output_tokens,
        }
    }

    /// 말투 등급이나 종결 어미가 바뀌었다(`traces list --tone-changed` 와 같은 기준).
    pub fn tone_changed(&self) -> bool {
        self.tone_shift.is_some() || self.ending_changes.is_some_and(|n| n > 0)
    }

    /// 출력 검사에 걸린 응답 수.
    pub fn guard_rejections(&self) -> usize {
        self.guard
            .as_array()
            .map_or(0, |a| a.iter().filter(|g| g["passed"] == false).count())
    }

    fn to_json(&self) -> Value {
        json!({
            "outcome": self.outcome.as_str(),
            "text": self.text.as_ref().map(|t| t.expose()),
            "provider": self.provider,
            "model": self.model,
            "reason": self.reason,
            "prompt_version_id": self.prompt_version_id,
            "raw_output": self.raw_output.as_ref().map(|t| t.expose()),
            "attempts": self.attempts,
            "params": self.params,
            "guard": self.guard,
            "tone_shift": self.tone_shift,
            "ending_changes": self.ending_changes,
            "llm_ms": self.llm_ms,
            "input_tokens": self.input_tokens,
            "output_tokens": self.output_tokens,
        })
    }
}

/// (트레이스 × 변형) 하나의 결과.
#[derive(Clone, Debug)]
pub struct RunResult {
    /// 트레이스면 발화 ID.
    pub trace_id: Option<String>,
    /// 평가 항목이면 그 ID(`prompt propose` 의 답변 함정 범주). 「원래」는 정답(`expected`)이다.
    pub eval_item: Option<String>,
    pub variant: String,
    /// 이번에 쓴 프로필. 프로필 없음이면 `None`.
    pub profile_id: Option<String>,
    /// 트레이스의 프로필이 지금 설정에 없어 프로필 없음으로 돌았다.
    pub profile_missing: bool,
    /// 이번 LLM 입력(시작 텍스트). 없으면 `None`.
    pub input: Option<Sensitive<String>>,
    /// `--from replace` 에서 적용된 치환 규칙 수.
    pub dictionary_hits: Option<usize>,
    /// 이번에 사전 치환을 했으면 그 결과(걸린 규칙·걸린 시간). 데스크톱 플레이그라운드의 ③ 노드가 보인다. CLI 의
    /// `--json` 과 runs 파일에는 싣지 않는다(그 모양은 `dictionary_hits` 수로 정해져 있다).
    pub replace: Option<ReplaceStep>,
    pub original: Original,
    pub replay: Replayed,
    /// 맥락 방식 발화면 그 맥락을 어떻게 재현했나. 맥락 없는 발화·평가 항목은 `None`.
    pub context: Option<ReplayContext>,
    /// `--from stt` 로 다시 받아쓴 결과. 받아쓰지 않았으면 `None`.
    pub stt: Option<SttRerun>,
}

/// `--from stt` 로 다시 받아쓴 것. 트레이스의 `stt` 와 같은 정의의 값이다.
#[derive(Clone, Debug)]
pub struct SttRerun {
    pub transcript: Transcript,
    pub language: Option<String>,
    /// 용어 목록 앞에 둔 선택 텍스트 용어 수(D-20).
    pub context_terms: usize,
}

impl SttRerun {
    pub fn status(&self) -> &'static str {
        match self.transcript.status {
            TranscriptStatus::Complete => "complete",
            TranscriptStatus::Cancelled => "cancelled",
            TranscriptStatus::Failed(reason) => reason.as_skipped_reason(),
        }
    }

    fn to_json(&self) -> Value {
        let t = &self.transcript;
        json!({
            "text": t.text.expose(),
            "status": self.status(),
            "provider": t.provider,
            "model": t.model,
            "language": self.language,
            "chunks": t.chunks.iter().map(|c| json!({
                "start_ms": c.start_ms,
                "end_ms": c.end_ms,
                "text": c.text.expose(),
                "stt_ms": c.stt_ms,
                "provider": c.provider,
                "model": c.model,
            })).collect::<Vec<_>>(),
            "vocabulary_len": t.vocabulary.len(),
            "context_terms": self.context_terms,
            "vocabulary_echo_chunks": t.vocabulary_echo_chunks,
            "context_echo_chunks": t.context_echo_chunks,
            "failed_attempts": chunk_attempts_value(&t.failed_attempts),
            "weak_chunks": weak_chunks_value(&t.weak_chunks),
        })
    }
}

/// 보관 오디오의 조각을 앱과 같은 조각 전사기로 받아쓴다. 맥락 용어는 실행마다 새 목록에 넣는다 — 설정의
/// [`ContextTerms`] 는 복제본이 같은 목록을 보기 때문이다.
async fn transcribe(
    chain: &Arc<SttChain>,
    base: &SttSettings,
    context_terms: &[String],
    chunks: Vec<AudioChunk>,
    cancel: &CancelToken,
) -> SttRerun {
    let settings = SttSettings {
        language: base.language.clone(),
        vocabulary: base.vocabulary.clone(),
        context_terms: ContextTerms::default(),
        language_pack: base.language_pack.clone(),
    };
    settings.context_terms.set(context_terms.to_vec());
    let transcriber =
        StreamingTranscriber::start(Arc::clone(chain), settings.clone(), cancel.clone());
    for chunk in chunks {
        transcriber.push(chunk);
    }
    SttRerun {
        transcript: transcriber.finish().await,
        language: settings.language,
        context_terms: context_terms.len(),
    }
}

impl RunResult {
    /// 결과의 대상: 발화 ID 또는 평가 항목 ID.
    pub fn subject(&self) -> &str {
        self.trace_id
            .as_deref()
            .or(self.eval_item.as_deref())
            .unwrap_or_default()
    }

    /// 다시 돌린 텍스트가 원래 최종 텍스트와 같은가. 어느 한쪽이 없으면 `None`.
    pub fn same_as_original(&self) -> Option<bool> {
        match (&self.replay.text, &self.original.final_text) {
            (Some(new), Some(old)) => Some(new.expose() == old.expose()),
            _ => None,
        }
    }

    pub fn to_json(&self) -> Value {
        let mut value = json!({
            "trace_id": self.trace_id,
            "variant": self.variant,
            "profile_id": self.profile_id,
            "profile_missing": self.profile_missing,
            "input": self.input.as_ref().map(|t| t.expose()),
            "dictionary_hits": self.dictionary_hits,
            "same_as_original": self.same_as_original(),
            "original": self.original.to_json(),
            "replay": self.replay.to_json(),
            "context": self.context.map(|c| c.as_str()),
        });
        if let Some(stt) = &self.stt {
            value["stt"] = stt.to_json();
        }
        if let Some(item) = &self.eval_item {
            value["eval_item"] = Value::from(item.as_str());
        }
        value
    }

    fn line_json(&self) -> Value {
        let mut line = self.to_json();
        line["type"] = Value::from("result");
        line
    }
}

/// 실행 하나의 결과 전체.
#[derive(Clone, Debug)]
pub struct RunReport {
    pub id: String,
    pub kind: ExperimentKind,
    pub from: ReplayFrom,
    pub created_at: UnixMillis,
    /// (이름, 변형) 준 순서대로.
    pub variants: Vec<(String, Variant)>,
    pub trace_ids: Vec<String>,
    /// 평가 항목 ID(`prompt propose`). 다른 실험은 비어 있다.
    pub eval_items: Vec<String>,
    pub estimate: CallEstimate,
    pub warnings: Vec<String>,
    /// 트레이스 순서, 그 안에서 변형 순서.
    pub results: Vec<RunResult>,
    /// [`RunSink::save`] 가 돌려준 자리.
    pub saved_to: Option<String>,
}

impl RunReport {
    fn run_json(&self) -> Value {
        json!({
            "id": self.id,
            "kind": self.kind.as_str(),
            "from": self.from.as_str(),
            "created_at_ms": self.created_at.0,
            "runs": self.estimate.runs,
            "estimated_calls": self.estimate.estimated_calls,
            "max_calls": self.estimate.max_calls,
            "warnings": self.warnings,
        })
    }

    fn variants_json(&self) -> Value {
        Value::Array(
            self.variants
                .iter()
                .map(|(name, variant)| {
                    let mut v = serde_json::to_value(variant).unwrap_or(Value::Null);
                    v["name"] = Value::from(name.as_str());
                    v
                })
                .collect(),
        )
    }

    /// 변형마다 결과 수: 실행·종류별·원래와 다름·말투 변화·출력 검사에 걸린 응답.
    pub fn summary(&self) -> Vec<Value> {
        self.variants
            .iter()
            .map(|(name, _)| {
                let rs: Vec<&RunResult> = self.results.iter().filter(|r| &r.variant == name).collect();
                let count = |o: ReplayOutcome| rs.iter().filter(|r| r.replay.outcome == o).count();
                json!({
                    "variant": name,
                    "runs": rs.len(),
                    "llm": count(ReplayOutcome::Llm),
                    "raw": count(ReplayOutcome::Raw),
                    "skipped": count(ReplayOutcome::Skipped),
                    "cancelled": count(ReplayOutcome::Cancelled),
                    "changed": rs.iter().filter(|r| r.same_as_original() == Some(false)).count(),
                    "tone_changed": rs.iter().filter(|r| r.replay.tone_changed()).count(),
                    "guard_rejections": rs.iter().map(|r| r.replay.guard_rejections()).sum::<usize>(),
                })
            })
            .collect()
    }

    /// CLI·MCP 의 결과(`--json`). 받아쓴 내용이 들어 있다.
    pub fn to_json(&self) -> Value {
        let mut run = self.run_json();
        run["file"] = json!(self.saved_to);
        json!({
            "run": run,
            "variants": self.variants_json(),
            "traces": self.trace_ids,
            "eval_items": self.eval_items,
            "summary": self.summary(),
            "results": self.results.iter().map(RunResult::to_json).collect::<Vec<_>>(),
        })
    }

    /// `playground/runs/` 의 첫 줄 `{"type":"run",…}`(실행·변형·트레이스·예상 호출 수·경고).
    fn head_json(&self) -> Value {
        let mut head = self.run_json();
        head["type"] = Value::from("run");
        head["variants"] = self.variants_json();
        head["traces"] = json!(self.trace_ids);
        if !self.eval_items.is_empty() {
            head["eval_items"] = json!(self.eval_items);
        }
        head
    }

    /// 마지막 줄. 이 줄이 없는 파일은 중간에 끊긴 실행이다.
    fn end_json(&self) -> Value {
        json!({ "type": "end", "id": self.id, "results": self.results.len() })
    }

    /// `playground/runs/` 에 남는 JSONL 전체: 머리 줄, 결과마다 `{"type":"result",…}` 한 줄, 끝 줄
    /// `{"type":"end",…}`. 실행은 이것을 줄마다 [`RunWriter`] 에 덧붙인다.
    pub fn jsonl(&self) -> String {
        let mut out = self.head_json().to_string();
        out.push('\n');
        for r in &self.results {
            out.push_str(&r.line_json().to_string());
            out.push('\n');
        }
        out.push_str(&self.end_json().to_string());
        out.push('\n');
        out
    }
}
