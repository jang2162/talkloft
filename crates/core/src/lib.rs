//! 파이프라인·trait·체인·프롬프트·출력 검사. OS·UI·네트워크·STT 엔진을 모른다.
//!
//! 오디오·STT·LLM 은 이 크레이트의 trait([`AudioSource`], [`SttProvider`], [`LlmProvider`])으로만
//! 쓴다(규칙 1). 받아쓴 내용은 [`Sensitive`] 로 다룬다(규칙 3).
//!
//! 플레이그라운드 서비스는 [`playground`](D-17), 사용 통계는 [`stats`](D-18)다.

mod audio;
mod cancel;
mod chain;
mod cleaner;
mod edit;
mod llm;
mod pipeline;
pub mod playground;
pub mod preview;
mod profile;
mod provider;
mod replace;
pub mod selection;
mod sensitive;
mod session;
pub mod stats;
mod stt;
pub mod tone;
mod trace;
mod transcriber;

#[cfg(test)]
mod fakes;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

pub use audio::{AudioChunk, AudioError, AudioSource, WeakChunk};
pub use cancel::CancelToken;
pub use chain::{
    Attempt, AttemptOutcome, ChainEntry, FallbackReason, LlmChain, LlmChainOutcome, LlmOutput,
    SttChain, SttChainOutcome, SttOutput,
};
pub use cleaner::{
    AssembledPrompt, BASE_PROMPT_VERSION, BaseStyle, COMMAND_PROMPT_VERSION, Checked, Cleaner,
    EDIT_ALL_PROMPT_VERSION, EDIT_SELECTION_PROMPT_VERSION, GuardFailure, GuardReport,
    GuardSettings, RatioRange, Removed, ResolvedStyle, SkipReason, estimate_tokens,
};
pub use edit::{EditPurpose, EditTarget, Utf16Range};
pub use llm::{
    ChatMessage, ChatRole, LlmCapabilities, LlmProvider, LlmRequest, LlmResult, TokenMeter,
};
pub use pipeline::{
    ChunkAck, IntegratedPipeline, PipelineAttempt, PipelineBundle, PipelineChunk, PipelineOutcome,
    PipelineProvider, PipelineResult, PipelineRun, PipelineSession, PipelineStart, PipelineStatus,
    PipelineTimeouts, PipelineTrace,
};
pub use profile::{ProfileChoice, ProfileMatcher, ProfileSource};
pub use provider::{ErrorKind, LimitHit, ProviderError, RelayLimit};
pub use replace::{DictionaryHit, PackTestFailure, Replaced, Replacer, run_pack_tests};
pub use sensitive::Sensitive;
pub use session::{RecordingSession, SessionOutput};
pub use stt::{SttCapabilities, SttProvider, SttRequest, SttResult};
pub use trace::{
    GuardRecord, LlmTrace, Outcome, PreviewRecord, RecordError, RecordHandle, SentParams, Trace,
    TraceContext, TraceRecorder,
};
pub use transcriber::{
    ChunkAttempt, ChunkTrace, ContextTerms, LanguagePackRef, StreamingTranscriber, SttProvenance,
    SttSettings, Transcript, TranscriptStatus, WeakChunkTrace,
};

// 다른 크레이트가 core 의 trait 을 구현하거나 부를 때 같은 버전을 쓰도록 다시 내보낸다.
pub use async_trait::async_trait;
// core 의 공개 API(`SessionOutput::id`, `Cleaner::new`)에 나오는 저장소 타입. 쓰는 쪽이 store 를 따로 의존하지 않게 한다.
pub use talkloft_store::{OutputMode, PromptVersionSource, UtteranceId};
