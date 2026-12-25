//! 정리 프롬프트 조립과 출력 검사 (cleanup-prompt.md, D-12).
//!
//! [`Cleaner`] 는 프로필·사용자 층(`prompts/`)·사전으로 LLM 요청을 만들고, 받은 응답을 정리·검사한다.
//! 네트워크는 부르지 않는다 — 호출은 [`LlmChain`](crate::LlmChain) 이 하고, 이 검사가 체인 칸마다
//! 끼어든다([`Trace::run_llm`](crate::Trace::run_llm)). 검사는 끌 수 없다(규칙 9). 기준값만
//! [`GuardSettings`] 로 바꾼다(D-12 「평가로 조정할 것」).

mod guard;
mod prompt;

use talkloft_config::packs::LanguageLayer;
use talkloft_config::{Dictionary, Profile, Prompts};
use talkloft_store::PromptVersionSource;

use crate::edit::{EditPurpose, EditTarget};
use crate::llm::{ChatMessage, ChatRole, LlmRequest};
use crate::sensitive::Sensitive;

pub use guard::{Checked, GuardFailure, GuardReport, GuardSettings, RatioRange, Removed};
pub use prompt::{
    AssembledPrompt, BASE_PROMPT_VERSION, BaseStyle, COMMAND_PROMPT_VERSION,
    EDIT_ALL_PROMPT_VERSION, EDIT_SELECTION_PROMPT_VERSION, ResolvedStyle,
};

/// LLM 을 부르지 않은 이유. `utterance.llm_skipped_reason` 에 남는다(storage.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipReason {
    /// 프로필이 `llm.enabled: false` 다.
    Disabled,
    /// 사전 치환 후 단어 수가 `skip_llm_max_words` 이하다.
    ShortUtterance,
}

impl SkipReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::ShortUtterance => "short_utterance",
        }
    }
}

/// 프로필 하나에 대한 정리기. 설정을 다시 읽을 때 새로 만든다 — 조립된 프롬프트와 그 버전이 여기 고정된다.
///
/// `temperature` 는 D-12 대로 0 을 넣는다. 보낼지는 제공자가 모델을 보고 정한다(`LlmRequest::temperature`).
#[derive(Clone, Debug)]
pub struct Cleaner {
    prompt: std::sync::Arc<AssembledPrompt>,
    /// 출력 검사의 용어 보존에 쓴다. 프롬프트 내용이라 `Debug` 에 나가지 않게 감싼다.
    vocabulary: Sensitive<Vec<String>>,
    /// 프로필 `llm.enabled`. 꺼져 있으면 LLM 을 부르지 않는다(결정 14 의 `disabled`).
    llm_enabled: bool,
    skip_llm_max_words: u32,
    guard: GuardSettings,
    /// 맥락 방식의 선택 텍스트(D-20). 있으면 요청의 user 메시지 앞에 `<SELECTED_TEXT>` 로 싣고, 출력 검사가 베낀
    /// 구절을 본다. system 에는 넣지 않는다 — 프롬프트 버전(해시)과 `prompt_version` 행이 발화마다 바뀌고 선택
    /// 텍스트가 프롬프트 표에 남는다.
    selected_text: Option<Sensitive<String>>,
    task: Task,
}

/// 정리기가 하는 일. [`Task::Clean`] 밖에서는 입력이 받아쓴 내용이 아니라 지시다.
#[derive(Clone, Debug)]
enum Task {
    Clean,
    /// 명령 방식(D-20, [`Cleaner::command`]). `selected_text` 를 다시 쓴다.
    Command,
    /// 미리보기 패널의 글을 말로 고친다(D-92, [`Cleaner::edit`]).
    Edit {
        target: EditTarget,
        purpose: EditPurpose,
    },
}

impl Cleaner {
    /// `source` 는 이 프롬프트가 처음 생긴 이유(`prompt_version.source`)다. core 는 알 수 없어 부르는 쪽이 준다.
    ///
    /// 언어 층은 내장 기본값(`ko` + `[en]`, [`talkloft_config::packs::default_layer`])이고 사전은 받은 그대로다(팩 사전을
    /// 얹지 않는다). 설정에서 만들 때는 [`Cleaner::for_set`] 을 쓴다.
    pub fn new(
        profile: &Profile,
        prompts: &Prompts,
        dictionary: &Dictionary,
        source: PromptVersionSource,
    ) -> Self {
        Self::with_language(
            profile,
            prompts,
            dictionary,
            talkloft_config::packs::default_layer(),
            source,
        )
    }

    /// 설정에서 그 프로필의 받아쓰기 언어(언어 층과 합친 사전, D-76)를 골라 만든다. 앱·플레이그라운드·평가가 같은 길로
    /// 조립하도록 둔다 — `Cleaner::new(…, &set.dictionary, …)` 는 사용자 사전만 실어 팩 용어가 빠진다.
    pub fn for_set(
        profile: &Profile,
        set: &talkloft_config::ConfigSet,
        source: PromptVersionSource,
    ) -> Self {
        let language = set.resolve_language(Some(profile));
        Self::with_language(
            profile,
            &set.prompts,
            &language.dictionary,
            &language.layer,
            source,
        )
    }

    /// 언어 층(주 언어 팩 + 고른 혼용 칸, D-76)을 정해 만든다. 언어 층은 `<RULES>` 의 언어 자리, 내장 스타일 규칙 뒤,
    /// 고정·스타일 예시 자리에만 들어간다.
    pub fn with_language(
        profile: &Profile,
        prompts: &Prompts,
        dictionary: &Dictionary,
        language: &LanguageLayer,
        source: PromptVersionSource,
    ) -> Self {
        Self {
            prompt: std::sync::Arc::new(AssembledPrompt::assemble(
                profile, prompts, dictionary, language, source,
            )),
            vocabulary: Sensitive::new(dictionary.vocabulary.clone()),
            llm_enabled: profile.llm.enabled,
            skip_llm_max_words: profile.skip_llm_max_words,
            guard: GuardSettings::default(),
            selected_text: None,
            task: Task::Clean,
        }
    }

    /// 명령 방식(selection-context.md 「명령 방식」): 받아쓴 지시(사전 치환 후)대로 `selected_text` 를 다시 쓰는 정리기.
    /// system 은 고정 `<TASK>`([`COMMAND_PROMPT_VERSION`]), 지시와 선택 텍스트는 user 메시지다. 지시가 짧아도
    /// 건너뛰지 않고([`Cleaner::skip_reason`] 이 늘 `None`), 출력 검사는 빈 결과와 설명문만 거른다. 프로필의 정리
    /// 설정(스타일·지시문·`skip_llm_max_words`)은 쓰지 않는다 — 체인만 프로필 몫이다. `llm.enabled: false` 인 프로필은
    /// 앱이 명령을 시작하지 않는다(D-66).
    pub fn command(selected_text: Sensitive<String>) -> Self {
        Self {
            selected_text: Some(selected_text),
            ..Self::for_instructions(AssembledPrompt::command(), Task::Command)
        }
    }

    /// 미리보기 패널의 글을 말한 지시대로 고치는 정리기(D-92). 전체 내용 수정이면 결과가 새 글 전체이고, 선택영역
    /// 수정이면 [`EditTarget::range`] 자리에 그대로 넣을 글이다(선택의 앞뒤 공백을 되살렸다). `target` 과 지시는 user
    /// 메시지에만 싣는다. 지시가 짧아도 건너뛰지 않고, 프로필의 정리 설정은 쓰지 않는다([`Cleaner::command`] 와 같다).
    ///
    /// `purpose` 는 지시로 고치는 둘([`EditPurpose::is_instruction`])이고 바꿀 범위가 있어야 한다.
    pub fn edit(target: EditTarget, purpose: EditPurpose) -> Self {
        debug_assert!(
            purpose.is_instruction() && target.range(purpose).is_some(),
            "{} has no instruction or nothing to change",
            purpose.as_str()
        );
        Self::for_instructions(
            AssembledPrompt::edit(purpose),
            Task::Edit { target, purpose },
        )
    }

    fn for_instructions(prompt: AssembledPrompt, task: Task) -> Self {
        Self {
            prompt: std::sync::Arc::new(prompt),
            vocabulary: Sensitive::new(Vec::new()),
            llm_enabled: true,
            skip_llm_max_words: 0,
            guard: GuardSettings::default(),
            selected_text: None,
            task,
        }
    }

    /// 명령 방식의 정리기인가.
    pub fn is_command(&self) -> bool {
        matches!(self.task, Task::Command)
    }

    /// 입력이 받아쓴 내용이 아니라 지시인가(명령 방식, 패널의 음성 수정).
    pub(crate) fn takes_instruction(&self) -> bool {
        !matches!(self.task, Task::Clean)
    }

    /// 맥락 방식의 선택 텍스트를 싣는다(`None` 이면 맥락 없음). 짧은 발화는 [`Cleaner::skip_reason`] 이 먼저 걸러
    /// LLM 을 부르지 않으므로 선택 텍스트도 쓰이지 않는다(selection-context.md 「맥락 방식」).
    pub fn with_selected_text(mut self, text: Option<Sensitive<String>>) -> Self {
        debug_assert!(
            !self.takes_instruction(),
            "an instruction keeps the text it rewrites"
        );
        self.selected_text = text.filter(|t| !t.expose().trim().is_empty());
        self
    }

    pub fn selected_text(&self) -> Option<&Sensitive<String>> {
        self.selected_text.as_ref()
    }

    /// 출력 검사 기준을 바꾼다. 검사 자체를 끄는 방법은 없다.
    pub fn with_guard(mut self, guard: GuardSettings) -> Self {
        self.guard = guard;
        self
    }

    pub fn prompt(&self) -> &AssembledPrompt {
        &self.prompt
    }

    pub(crate) fn prompt_arc(&self) -> std::sync::Arc<AssembledPrompt> {
        std::sync::Arc::clone(&self.prompt)
    }

    pub fn style(&self) -> &ResolvedStyle {
        self.prompt.style()
    }

    pub fn guard_settings(&self) -> &GuardSettings {
        &self.guard
    }

    /// LLM 을 건너뛸지. 건너뛰면 정리 없이 치환 결과를 그대로 입력한다(cleanup-prompt.md 「짧은 발화 건너뛰기」).
    /// 꺼진 프로필을 길이보다 먼저 본다 — 통계가 「꺼짐」과 「짧아서 건너뜀」을 가르려면 꺼진 프로필의 짧은
    /// 발화도 `disabled` 여야 한다.
    pub fn skip_reason(&self, replaced: &Sensitive<String>) -> Option<SkipReason> {
        // 지시는 짧아도 LLM 을 부른다(「영어로」 한 낱말이 흔한 지시다).
        if self.takes_instruction() {
            return None;
        }
        if !self.llm_enabled {
            return Some(SkipReason::Disabled);
        }
        let words = replaced.expose().split_whitespace().count();
        (words <= self.skip_llm_max_words as usize).then_some(SkipReason::ShortUtterance)
    }

    /// 치환 후 텍스트로 요청을 만든다. few-shot 메시지(로드맵 7단계)는 아직 넣지 않는다 — 들어오면
    /// 마지막 user 메시지 앞에 예시 쌍으로 붙는다.
    ///
    /// 크레이트 밖에 보이지 않는다. 요청만 만들어 제공자에 직접 보내면 출력 검사를 건너뛰게 된다(규칙 9).
    pub(crate) fn request(&self, replaced: &Sensitive<String>) -> LlmRequest {
        if let Task::Edit { target, purpose } = &self.task {
            let [_, rewritten, _] = target.split(*purpose);
            // 「마크다운으로」「더 자세히」처럼 글이 늘어나는 지시가 잘리지 않게 명령 방식보다 넉넉히 잡는다.
            let tokens =
                estimate_tokens(replaced.expose()).saturating_add(estimate_tokens(rewritten));
            return LlmRequest {
                system: self.prompt.system().clone(),
                messages: vec![ChatMessage {
                    role: ChatRole::User,
                    content: Sensitive::new(prompt::wrap_edit(replaced.expose(), target)),
                }],
                temperature: 0.0,
                max_output_tokens: tokens.saturating_mul(3).saturating_add(256),
            };
        }
        if self.is_command() {
            let selected = self
                .selected_text
                .as_ref()
                .map_or("", |t| t.expose().as_str());
            // 다시 쓴 글은 선택 텍스트만큼(번역·목록이면 더) 길다. 지시만 세면 결과가 잘린다.
            let tokens =
                estimate_tokens(replaced.expose()).saturating_add(estimate_tokens(selected));
            return LlmRequest {
                system: self.prompt.system().clone(),
                messages: vec![ChatMessage {
                    role: ChatRole::User,
                    content: Sensitive::new(prompt::wrap_command(replaced.expose(), selected)),
                }],
                temperature: 0.0,
                max_output_tokens: tokens.saturating_mul(2).saturating_add(64),
            };
        }
        let tokens = estimate_tokens(replaced.expose());
        let transcript = prompt::wrap_transcript(replaced.expose());
        let content = match &self.selected_text {
            Some(selected) => format!(
                "{}\n\n{transcript}",
                prompt::wrap_selected_text(selected.expose())
            ),
            None => transcript,
        };
        LlmRequest {
            system: self.prompt.system().clone(),
            messages: vec![ChatMessage {
                role: ChatRole::User,
                content: Sensitive::new(content),
            }],
            temperature: 0.0,
            max_output_tokens: tokens.saturating_mul(2).saturating_add(64),
        }
    }

    /// 응답을 정리하고 검사한다(cleanup-prompt.md 「출력 검사」). `input` 은 LLM 에 넘긴 치환 후 텍스트다.
    pub fn check(&self, input: &Sensitive<String>, output: &Sensitive<String>) -> Checked {
        if let Task::Edit { target, purpose } = &self.task {
            return guard::check_edit(
                output.expose(),
                input.expose(),
                target,
                *purpose,
                &self.guard,
            );
        }
        if self.is_command() {
            let selected = self
                .selected_text
                .as_ref()
                .map_or("", |t| t.expose().as_str());
            return guard::check_command(output.expose(), selected, &self.guard);
        }
        guard::check(
            input.expose(),
            output.expose(),
            self.style().base(),
            self.vocabulary.expose(),
            self.selected_text.as_ref().map(|t| t.expose().as_str()),
            &self.guard,
        )
    }
}

/// `max_output_tokens` 를 정할 때와, 토큰 수를 알리지 않는 서버의 사용량을 어림할 때(릴레이) 쓰는 토큰 추정치. 모자라면 정리 결과가 잘리므로 넉넉히 잡는다 —
/// 공백을 뺀 ASCII 는 4글자에 1토큰, 그 밖의 글자(한글 등)는 1글자에 2토큰.
pub fn estimate_tokens(text: &str) -> u32 {
    let (ascii, other) =
        text.chars()
            .filter(|c| !c.is_whitespace())
            .fold((0u32, 0u32), |(a, o), c| {
                if c.is_ascii() {
                    (a.saturating_add(1), o)
                } else {
                    (a, o.saturating_add(1))
                }
            });
    ascii.div_ceil(4).saturating_add(other.saturating_mul(2))
}

#[cfg(test)]
mod tests;
