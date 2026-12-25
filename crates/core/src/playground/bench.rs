//! 데스크톱 플레이그라운드 화면의 실험(D-69, playground.md 「데스크톱 화면」).
//!
//! 화면의 칸 값(실험 값)은 저장된 설정 위에 얹는 변형이다. CLI·MCP 의 [`Variant`](super::Variant) 는 YAML 문법이라
//! 넓히지 않고, 화면용 값 [`PlaygroundValues`] 를 따로 둔다 — 시작 프로필을 고르고 프로필 칸(STT·정리)까지 바꾼다.
//! 실행은 `replay` 와 같은 계획·정리 경로([`plan`])·결과 기록([`RunSink`](super::RunSink))·호출 수 확인
//! ([`CALL_LIMIT`](super::CALL_LIMIT))을 지난다. 기록 DB 는 [`ReadOnlyStore`] 로만 받고 설정은 값으로 받는다 — 실험
//! 값이 설정 DB·기록 DB 에 닿는 길이 타입에 없다.

use std::fmt;
use std::sync::Arc;

use talkloft_config::config_file::SttMode;
use talkloft_config::{ConfigSet, Profile, Replacement};
use talkloft_store::{ReadOnlyStore, UtteranceId};

use super::experiment::{Experiment, ExperimentKind, PreparedVariant, ReplayFrom, Subject, plan};
use super::query::{TraceQuery, resolve};
use super::variant::Variant;
use super::{PlaygroundError, no_profile};
use crate::sensitive::Sensitive;

/// 실험할 수 있는 프로필 칸 전체(D-69 표의 「프로필」 칸). 값의 모양은 [`Profile`] 의 그 칸과 같다 — 화면은 시작
/// 프로필에서 [`ProfileFields::of`] 로 읽은 값을 고쳐 돌려준다.
#[derive(Clone, PartialEq, Eq)]
pub struct ProfileFields {
    /// ② STT 방식(`stt.mode`). `None` 은 기본 방식 따름.
    pub stt_mode: Option<SttMode>,
    /// ② 이 기기 모델 제공자(`stt.provider`). `None` 은 기본 모델 따름.
    pub stt_provider: Option<String>,
    /// ② 언어(`stt.language`). `None` 은 기본 따름, `Some(None)` 은 자동 감지.
    pub stt_language: Option<Option<String>>,
    /// ④ 정리 방식: 켬(`llm.enabled`)과 체인(`llm.chain`, `None` 은 「기본 설정 따름」).
    pub llm_enabled: bool,
    pub llm_chain: Option<Vec<String>>,
    /// ④ 스타일(`llm.style`).
    pub style: Option<String>,
    /// ④ 프로필 지시문(`llm.instructions`).
    pub instructions: Option<String>,
}

impl ProfileFields {
    pub fn of(profile: &Profile) -> Self {
        Self {
            stt_mode: profile.stt.mode,
            stt_provider: profile.stt.provider.clone(),
            stt_language: profile.stt.language.clone(),
            llm_enabled: profile.llm.enabled,
            llm_chain: profile.llm.chain.clone(),
            style: profile.llm.style.clone(),
            instructions: profile.llm.instructions.clone(),
        }
    }
}

/// 지시문은 사람이 쓴 내용이라 로그에 싣지 않는다(D-24).
impl fmt::Debug for ProfileFields {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProfileFields")
            .field("stt_mode", &self.stt_mode)
            .field("stt_provider", &self.stt_provider)
            .field("stt_language", &self.stt_language)
            .field("llm_enabled", &self.llm_enabled)
            .field("llm_chain", &self.llm_chain)
            .field("style", &self.style)
            .field("instructions", &self.instructions.as_ref().map(String::len))
            .finish()
    }
}

/// 화면의 실험 값. 비운 칸(`None`·빈 목록)은 시작 프로필과 저장된 공통 값 그대로다.
#[derive(Clone, Default, PartialEq)]
pub struct PlaygroundValues {
    /// 시작 프로필. `None` 이면 프로필 없음(맞는 앱도 `default` 도 없을 때 앱이 쓰는 기본값).
    pub profile_id: Option<String>,
    /// 프로필 칸. `None` 이면 시작 프로필 그대로.
    pub profile: Option<ProfileFields>,
    /// ④ 공통 지침(`prompts/rules.md` 몫) 전체. 공통 칸이다. 빈 글은 공통 지침 없음.
    pub rules: Option<String>,
    /// ③ 실험용 치환. 저장된 사전 끝에 더한다(같은 `match` 가 있으면 바꾼다). 공통 칸이다.
    pub replacements_add: Vec<Replacement>,
    /// ② 약한 조각 문턱(dBFS, 기기 칸, D-67). 변형마다 따로다 — 「시작 프로필 그대로」는 `None`(내장값)이다.
    pub weak_min_dbfs: Option<f32>,
}

/// 공통 지침·치환은 사람이 쓴 내용이라 로그에 싣지 않는다(D-24).
impl fmt::Debug for PlaygroundValues {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlaygroundValues")
            .field("profile_id", &self.profile_id)
            .field("profile", &self.profile)
            .field("rules", &self.rules.as_ref().map(String::len))
            .field("replacements_add", &self.replacements_add.len())
            .field("weak_min_dbfs", &self.weak_min_dbfs)
            .finish()
    }
}

/// 저장된 설정 `base` 에 실험 값을 얹은 설정과, 실험 값을 얹은 시작 프로필. 없는 프로필·제공자·스타일은 오류다 —
/// 조용히 「지금 설정」으로 돌면 바꾸지 않은 것을 바꾼 것처럼 보인다.
pub fn apply_values(
    base: &ConfigSet,
    values: &PlaygroundValues,
) -> Result<(Arc<ConfigSet>, Profile), PlaygroundError> {
    let mut set = base.clone();
    let mut profile = match values.profile_id.as_deref().filter(|id| !id.is_empty()) {
        None => no_profile(),
        Some(id) => set
            .profiles
            .get(id)
            .cloned()
            .ok_or_else(|| PlaygroundError::UnknownProfile(id.to_owned()))?,
    };
    let invalid = |message: String| PlaygroundError::Values(message);
    if let Some(fields) = &values.profile {
        if let Some(provider) = &fields.stt_provider
            && !set.config.stt.providers.contains_key(provider)
        {
            return Err(invalid(format!(
                "STT 제공자 `{provider}`가 `stt.providers`에 없습니다"
            )));
        }
        for name in fields.llm_chain.iter().flatten() {
            if !set.config.llm.providers.contains_key(name) {
                return Err(invalid(format!(
                    "정리 체인의 `{name}`이 `llm.providers`에 없습니다"
                )));
            }
        }
        if let Some(style) = &fields.style
            && !set.prompts.has_style(style)
        {
            return Err(invalid(format!("스타일 `{style}`이 없습니다")));
        }
        profile.stt.mode = fields.stt_mode;
        profile.stt.provider = fields.stt_provider.clone();
        profile.stt.language = fields.stt_language.clone();
        profile.llm.enabled = fields.llm_enabled;
        profile.llm.chain = fields.llm_chain.clone();
        profile.llm.style = fields.style.clone();
        profile.llm.instructions = fields.instructions.clone().filter(|t| !t.trim().is_empty());
    }
    if let Some(rules) = &values.rules {
        set.prompts.rules = Some(rules.clone()).filter(|t| !t.trim().is_empty());
    }
    for add in &values.replacements_add {
        if add.pattern.trim().is_empty() {
            return Err(invalid("실험용 치환의 찾을 말이 비었습니다".to_owned()));
        }
        let rules = &mut set.dictionary.replacements;
        match rules.iter_mut().find(|r| r.pattern == add.pattern) {
            Some(rule) => *rule = add.clone(),
            None => rules.push(add.clone()),
        }
    }
    Ok((Arc::new(set), profile))
}

/// 화면이 무엇을 돌리나. `Debug` 는 녹음의 샘플을 싣지 않는다(길이만).
#[derive(Clone)]
pub enum PlaygroundSource {
    /// 지난 발화. `from` 은 `Stt`(보관 오디오가 있을 때) 또는 `Replace`(STT 원문부터). `context` 가 `false` 면
    /// 기록된 맥락(선택 텍스트·명령 방식)을 빼고 받아쓰기 방식으로 돈다(① 「선택 텍스트 맥락」 칸을 끈 실험).
    Trace {
        id: UtteranceId,
        from: ReplayFrom,
        context: bool,
    },
    /// 텍스트. `from` 은 `Replace`(「텍스트」 입력, 앞 단계 ②의 지금 글) 또는 `Llm`(앞 단계 ③의 지금 글). `context`
    /// 는 맥락을 가져올 지난 발화다.
    Text {
        text: Sensitive<String>,
        from: ReplayFrom,
        context: Option<UtteranceId>,
    },
    /// 화면에서 녹음한 오디오(16 kHz 모노, VAD 전 전체). 늘 음성 인식부터 돈다 — 변형마다 지금 VAD·약한 조각 문턱으로
    /// 다시 자른다. 메모리에만 있고 서비스도 디스크에 쓰지 않는다. `context` 는 맥락을 가져올 지난 발화다(텍스트와 같다).
    Recording {
        pcm: Arc<[f32]>,
        context: Option<UtteranceId>,
    },
}

impl fmt::Debug for PlaygroundSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Trace { id, from, context } => f
                .debug_struct("Trace")
                .field("id", id)
                .field("from", from)
                .field("context", context)
                .finish(),
            Self::Text {
                text,
                from,
                context,
            } => f
                .debug_struct("Text")
                .field("text", text)
                .field("from", from)
                .field("context", context)
                .finish(),
            Self::Recording { pcm, context } => f
                .debug_struct("Recording")
                .field("samples", &pcm.len())
                .field("context", context)
                .finish(),
        }
    }
}

/// 화면의 실행 하나. 변형은 (이름, 실험 값)이고 준 순서대로 돈다(「시작 프로필 그대로」와 「지금」).
#[derive(Clone, Debug)]
pub struct PlaygroundRequest {
    pub variants: Vec<(String, PlaygroundValues)>,
    pub source: PlaygroundSource,
}

/// 화면의 실행을 계획한다. 네트워크를 쓰지 않는다. 결과 파일은 `replay` 와 같은 종류다(`<ID>-replay.jsonl`).
pub fn plan_playground(
    store: &ReadOnlyStore,
    base: &ConfigSet,
    request: PlaygroundRequest,
) -> Result<Experiment, PlaygroundError> {
    let mut variants = Vec::with_capacity(request.variants.len());
    for (name, values) in &request.variants {
        if variants.iter().any(|v: &PreparedVariant| &v.name == name) {
            return Err(PlaygroundError::DuplicateVariant(name.clone()));
        }
        let (settings, profile) = apply_values(base, values)?;
        variants.push(PreparedVariant {
            name: name.clone(),
            variant: Variant::default(),
            settings,
            profile: Some(profile),
            weak_min_dbfs: values.weak_min_dbfs,
        });
    }
    let trace = |id: UtteranceId| -> Result<_, PlaygroundError> {
        resolve(store, &TraceQuery::Ids(vec![id]))?
            .into_iter()
            .next()
            .ok_or_else(|| PlaygroundError::UnknownTrace(id.to_string()))
    };
    let (from, subject) = match request.source {
        PlaygroundSource::Trace { id, from, context } => {
            if from == ReplayFrom::Llm {
                return Err(PlaygroundError::Values(
                    "지난 발화는 STT나 사전 치환부터 돕니다. LLM부터는 텍스트로 넘깁니다"
                        .to_owned(),
                ));
            }
            let mut utterance = trace(id)?;
            if !context {
                // 읽어 온 사본만 고친다(기록 DB 는 읽기 전용이다).
                without_context(&mut utterance);
            }
            (from, Subject::Trace(Box::new(utterance)))
        }
        PlaygroundSource::Text {
            text,
            from,
            context,
        } => {
            if from == ReplayFrom::Stt {
                return Err(PlaygroundError::Values(
                    "텍스트는 음성 인식을 건너뜁니다(사전 치환이나 LLM부터)".to_owned(),
                ));
            }
            let context = context.map(trace).transpose()?.map(Box::new);
            (
                from,
                Subject::Text {
                    text,
                    from,
                    context,
                },
            )
        }
        PlaygroundSource::Recording { pcm, context } => {
            let context = context.map(trace).transpose()?.map(Box::new);
            (ReplayFrom::Stt, Subject::Recording { pcm, context })
        }
    };
    Ok(plan(ExperimentKind::Replay, from, variants, vec![subject]))
}

/// 맥락을 끈 지난 발화: 받아쓰기 방식으로, 선택 텍스트 없이. STT 맥락 용어(D-65)·LLM 의 선택 텍스트·명령 정리가 모두
/// 빠진다.
fn without_context(utterance: &mut talkloft_store::Utterance) {
    let f = &mut utterance.fields;
    if f.mode.is_some() {
        f.mode = Some(talkloft_store::UtteranceMode::Dictate);
    }
    f.selected_text = None;
}
