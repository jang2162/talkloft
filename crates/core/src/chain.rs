//! 제공자 순서대로 시도하는 체인 (providers.md 「체인과 폴백」).

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::Serialize;
use tokio::time::Instant;

use crate::cancel::CancelToken;
use crate::llm::{LlmProvider, LlmRequest, LlmResult};
use crate::provider::{ErrorKind, ProviderError};
use crate::sensitive::Sensitive;
use crate::stt::{SttProvider, SttRequest, SttResult};

/// 체인의 한 칸: 제공자와 그 제공자의 타임아웃.
pub struct ChainEntry<P: ?Sized> {
    pub provider: Arc<P>,
    /// `None` 이면 제공자별 타임아웃 없이 발화 예산만 적용한다.
    pub timeout: Option<Duration>,
}

impl<P: ?Sized> ChainEntry<P> {
    pub fn new(provider: Arc<P>, timeout: Option<Duration>) -> Self {
        Self { provider, timeout }
    }
}

impl<P: ?Sized> Clone for ChainEntry<P> {
    fn clone(&self) -> Self {
        Self {
            provider: Arc::clone(&self.provider),
            timeout: self.timeout,
        }
    }
}

/// 제공자 한 칸의 결과. 트레이스의 `llm_attempts_json` 이 이 목록이다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub provider: String,
    pub outcome: AttemptOutcome,
    /// 이 칸에 쓴 시간. 건너뛴 칸은 0.
    pub elapsed: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttemptOutcome {
    Succeeded,
    Failed(ProviderError),
    /// 발화 예산이 남지 않아 부르지 않았다.
    SkippedBudget,
}

impl AttemptOutcome {
    /// 트레이스에 남기는 이름: `ok`, 오류 분류 이름, `skipped_budget`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Succeeded => "ok",
            Self::Failed(e) => e.kind().as_str(),
            Self::SkippedBudget => "skipped_budget",
        }
    }
}

/// 어떤 제공자도 결과를 내지 못한 이유.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum FallbackReason {
    /// 체인에 제공자가 없다.
    NoProviders,
    /// 마지막으로 시도한 제공자의 오류. 뒤에 건너뛴 칸이 없을 때다.
    Failed(ErrorKind),
    /// 시도하지 못한 제공자가 남은 채로 예산이 끝났다.
    BudgetExhausted,
}

impl FallbackReason {
    /// `utterance.llm_skipped_reason` 값(storage.md). `fallback_<오류 분류>` 꼴이다.
    pub fn as_skipped_reason(&self) -> &'static str {
        match self {
            Self::NoProviders => "fallback_no_provider",
            Self::BudgetExhausted => "fallback_budget",
            Self::Failed(ErrorKind::Timeout) => "fallback_timeout",
            Self::Failed(ErrorKind::Unavailable) => "fallback_unavailable",
            Self::Failed(ErrorKind::Auth) => "fallback_auth",
            Self::Failed(ErrorKind::InvalidOutput) => "fallback_invalid_output",
            // 체인은 취소를 폴백으로 바꾸지 않으므로 이 값은 나오지 않는다.
            Self::Failed(ErrorKind::Cancelled) => "cancelled",
        }
    }
}

/// 체인 공통 실행 결과. `Ok((칸 번호, 결과))` 또는 실패 이유.
enum Run<T> {
    Done(usize, T),
    Fallback(FallbackReason),
    Cancelled,
}

type BoxFut<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// 칸마다 남은 예산과 제공자 타임아웃 중 짧은 쪽으로 자르고, 실패하면 다음 칸으로 간다.
async fn run_entries<P, T, C, V>(
    entries: &[ChainEntry<P>],
    deadline: Option<Instant>,
    cancel: &CancelToken,
    call: C,
    validate: V,
) -> (Run<T>, Vec<Attempt>)
where
    P: ?Sized + ProviderId,
    C: for<'a> Fn(&'a P, CancelToken) -> BoxFut<'a, Result<T, ProviderError>>,
    V: Fn(&P, &T) -> Result<(), ProviderError>,
{
    let mut attempts = Vec::with_capacity(entries.len());
    let mut last_error = None;
    for (i, entry) in entries.iter().enumerate() {
        if cancel.is_cancelled() {
            return (Run::Cancelled, attempts);
        }
        let id = entry.provider.provider_id().to_owned();
        let started = Instant::now();
        // 칸의 마감은 제공자 타임아웃과 발화 예산 중 이른 쪽이다.
        let limit = match (entry.timeout.map(|t| started + t), deadline) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        if limit.is_some_and(|limit| limit <= started) {
            // 예산이 끝났다. 남은 칸은 모두 건너뛴 것으로 남긴다.
            attempts.extend(entries[i..].iter().map(|e| Attempt {
                provider: e.provider.provider_id().to_owned(),
                outcome: AttemptOutcome::SkippedBudget,
                elapsed: Duration::ZERO,
            }));
            return (Run::Fallback(FallbackReason::BudgetExhausted), attempts);
        }

        // 취소 신호를 보지 않는 제공자도 있으므로, 체인이 취소를 직접 기다려 future 를 버린다.
        let attempt_token = cancel.child();
        let call_fut = call(&entry.provider, attempt_token.clone());
        let result = tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(ProviderError::Cancelled),
            r = with_limit(call_fut, limit) => r,
        };
        // 이 칸이 끝났다(성공·실패·타임아웃·예산 초과). future 를 버리는 것만으로는 블로킹 엔진이
        // 모르므로 넘긴 토큰을 켠다. 자식 토큰이라 세션과 다음 칸에는 번지지 않는다.
        attempt_token.cancel();
        let result = result.and_then(|value| validate(&entry.provider, &value).map(|()| value));
        let elapsed = started.elapsed();
        match result {
            Ok(value) => {
                attempts.push(Attempt {
                    provider: id,
                    outcome: AttemptOutcome::Succeeded,
                    elapsed,
                });
                return (Run::Done(i, value), attempts);
            }
            Err(error) => {
                let kind = error.kind();
                tracing::info!(provider = %id, error = %kind, elapsed_ms = elapsed.as_millis() as u64, "provider attempt failed");
                attempts.push(Attempt {
                    provider: id,
                    outcome: AttemptOutcome::Failed(error),
                    elapsed,
                });
                if kind == ErrorKind::Cancelled {
                    return (Run::Cancelled, attempts);
                }
                last_error = Some(kind);
            }
        }
    }
    let reason = last_error.map_or(FallbackReason::NoProviders, FallbackReason::Failed);
    (Run::Fallback(reason), attempts)
}

async fn with_limit<T>(
    fut: BoxFut<'_, Result<T, ProviderError>>,
    limit: Option<Instant>,
) -> Result<T, ProviderError> {
    match limit {
        Some(limit) => tokio::time::timeout_at(limit, fut)
            .await
            .unwrap_or(Err(ProviderError::Timeout)),
        None => fut.await,
    }
}

/// 체인이 칸 이름을 읽는 데만 쓰는 trait. 두 제공자 trait 의 `id` 를 한 모양으로 묶는다.
trait ProviderId {
    fn provider_id(&self) -> &str;
}

impl ProviderId for dyn LlmProvider {
    fn provider_id(&self) -> &str {
        self.id()
    }
}

impl ProviderId for dyn SttProvider {
    fn provider_id(&self) -> &str {
        self.id()
    }
}

// --- LLM ---

/// LLM 제공자 체인. 끝에는 항상 `raw` 가 있다(규칙 10): 어떤 실패에도 넘겨받은 원문을 낸다(취소 제외).
///
/// # 출력 검사를 건너뛰는 공개 경로는 없다(규칙 9)
///
/// 크레이트 밖에서 이 체인을 돌리는 길은 [`Trace::run_llm`](crate::Trace::run_llm) 하나다. 요청은
/// [`Cleaner`](crate::Cleaner) 가 만들고 모든 칸의 응답이 출력 검사(D-12)를 거친다.
///
/// ```
/// use talkloft_core::{CancelToken, Cleaner, LlmChain, Trace};
/// async fn clean(trace: &mut Trace, chain: &LlmChain, cleaner: &Cleaner, cancel: &CancelToken) {
///     trace.run_llm(chain, cleaner, cancel).await;
/// }
/// ```
///
/// 체인을 직접 부르는 메서드는 크레이트 밖에 보이지 않는다. 아래 `compile_fail` 시험은 컴파일이 **실패해야**
/// 통과한다 — 이 메서드들을 `pub` 으로 되돌리면 `cargo test` 가 깨진다.
///
/// ⚠ stable 의 rustdoc 은 `compile_fail` 뒤의 오류 코드를 검사하지 않는다(nightly 만). 그래서 이 시험은
/// 오타 같은 다른 컴파일 오류에도 통과한다. 바로 아래 대조 시험이 금지된 호출만 뺀 같은 준비 코드가
/// 컴파일되는지 본다 — `compile_fail` 블록을 고칠 때는 금지된 호출 한 줄만 다르게 유지한다.
///
/// ```
/// use talkloft_core::{CancelToken, Cleaner, LlmChain, LlmRequest, Sensitive};
/// async fn scaffold(chain: &LlmChain, req: &LlmRequest, cancel: &CancelToken, cleaner: &Cleaner) {
///     let at = tokio::time::Instant::now();
///     let _ = (chain, req, Sensitive::from("raw"), at, cancel);
///     let _ = cleaner.check(&"받아쓴 텍스트".into(), &"응답".into());
/// }
/// ```
///
/// ```compile_fail,E0624
/// use talkloft_core::{CancelToken, LlmChain, LlmRequest, Sensitive};
/// async fn bypass(chain: &LlmChain, req: &LlmRequest, cancel: &CancelToken) {
///     let at = tokio::time::Instant::now();
///     chain.run_guarded(req, Sensitive::from("raw"), at, cancel, |_, _| Ok(())).await;
/// }
/// ```
///
/// ```compile_fail,E0599
/// use talkloft_core::{CancelToken, LlmChain, LlmRequest, Sensitive};
/// async fn bypass(chain: &LlmChain, req: &LlmRequest, cancel: &CancelToken) {
///     let at = tokio::time::Instant::now();
///     chain.run(req, Sensitive::from("raw"), at, cancel).await;
/// }
/// ```
///
/// ```compile_fail,E0599
/// use talkloft_core::{CancelToken, LlmChain, LlmRequest, Sensitive};
/// async fn bypass(chain: &LlmChain, req: &LlmRequest, cancel: &CancelToken) {
///     let at = tokio::time::Instant::now();
///     chain.run_checked(req, Sensitive::from("raw"), at, cancel, |_| Ok(())).await;
/// }
/// ```
///
/// 정리 요청만 만들어 제공자에 직접 보내는 길도 닫는다(`LlmProvider::complete` 는 구현자용 trait 이라 열려 있다).
///
/// ```compile_fail,E0624
/// fn bypass(cleaner: &talkloft_core::Cleaner) {
///     let _ = cleaner.request(&"받아쓴 텍스트".into());
/// }
/// ```
#[derive(Clone)]
pub struct LlmChain {
    entries: Vec<ChainEntry<dyn LlmProvider>>,
    budget: Duration,
}

/// LLM 체인 결과.
#[derive(Debug)]
pub struct LlmChainOutcome {
    pub output: LlmOutput,
    pub attempts: Vec<Attempt>,
}

#[derive(Debug)]
pub enum LlmOutput {
    Provider {
        provider: String,
        result: LlmResult,
    },
    /// 모든 제공자가 실패했거나 예산이 끝났다. `text` 는 넘겨받은 원문(사전 치환까지 한 것)이다.
    Raw {
        text: Sensitive<String>,
        reason: FallbackReason,
    },
    /// 취소. 아무것도 입력하지 않는다.
    Cancelled,
}

impl LlmOutput {
    /// 입력할 텍스트. 취소면 `None`.
    pub fn text(&self) -> Option<&Sensitive<String>> {
        match self {
            Self::Provider { result, .. } => Some(&result.text),
            Self::Raw { text, .. } => Some(text),
            Self::Cancelled => None,
        }
    }
}

impl LlmChain {
    /// `budget` 은 키를 뗀 뒤부터 잰 발화 전체 예산(`llm.budget_ms`)이다.
    pub fn new(entries: Vec<ChainEntry<dyn LlmProvider>>, budget: Duration) -> Self {
        Self { entries, budget }
    }

    pub fn entries(&self) -> &[ChainEntry<dyn LlmProvider>] {
        &self.entries
    }

    pub fn budget(&self) -> Duration {
        self.budget
    }

    // 아래 셋은 크레이트 밖에 보이지 않는다 — 검사 없이 체인을 부르는 공개 경로를 남기지 않는다(규칙 9,
    // 이 타입의 문서 「출력 검사를 건너뛰는 공개 경로는 없다」). `run`·`run_checked` 는 체인 시험만 쓴다.

    /// 빈 응답만 `InvalidOutput` 으로 보고 다음 제공자로 간다.
    #[cfg(test)]
    pub(crate) async fn run(
        &self,
        req: &LlmRequest,
        raw: Sensitive<String>,
        released_at: Instant,
        cancel: &CancelToken,
    ) -> LlmChainOutcome {
        self.run_checked(req, raw, released_at, cancel, |_| Ok(()))
            .await
    }

    /// `check` 는 출력 검사(D-12) 자리다. 오류 설명을 돌려주면 그 응답을 `InvalidOutput` 으로 보고
    /// 다음 제공자로 간다. 설명에는 검사 항목 이름·수치만 넣는다.
    #[cfg(test)]
    pub(crate) async fn run_checked(
        &self,
        req: &LlmRequest,
        raw: Sensitive<String>,
        released_at: Instant,
        cancel: &CancelToken,
        check: impl Fn(&LlmResult) -> Result<(), String>,
    ) -> LlmChainOutcome {
        self.run_guarded(req, raw, released_at, cancel, |_, result| check(result))
            .await
    }

    /// `check` 는 출력 검사(D-12) 자리다. 오류 설명을 돌려주면 그 응답을 `InvalidOutput` 으로 보고 다음
    /// 제공자로 간다. 설명에는 검사 항목 이름·수치만 넣는다. 응답을 낸 제공자 ID 도 받아, 칸마다 검사 결과를
    /// 따로 남기는 [`Trace::run_llm`](crate::Trace::run_llm) 이 쓴다. 빈 응답은 `check` 에 오기 전에 걸러진다.
    pub(crate) async fn run_guarded(
        &self,
        req: &LlmRequest,
        raw: Sensitive<String>,
        released_at: Instant,
        cancel: &CancelToken,
        check: impl Fn(&str, &LlmResult) -> Result<(), String>,
    ) -> LlmChainOutcome {
        let deadline = released_at + self.budget;
        let (run, attempts) = run_entries(
            &self.entries,
            Some(deadline),
            cancel,
            |p: &(dyn LlmProvider + 'static), c| p.complete(req.clone(), c),
            |provider: &(dyn LlmProvider + 'static), result: &LlmResult| {
                if result.text.expose().trim().is_empty() {
                    return Err(ProviderError::invalid_output("empty response"));
                }
                check(provider.id(), result).map_err(ProviderError::invalid_output)
            },
        )
        .await;
        let output = match run {
            Run::Done(i, result) => LlmOutput::Provider {
                provider: self.entries[i].provider.id().to_owned(),
                result,
            },
            Run::Fallback(reason) => LlmOutput::Raw { text: raw, reason },
            Run::Cancelled => LlmOutput::Cancelled,
        };
        LlmChainOutcome { output, attempts }
    }
}

// --- STT ---

/// STT 제공자 체인. 칸은 발화의 STT 방식이 정한다(D-55, providers.md 「STT 방식과 체인」: `[이 기기 모델]`,
/// `[원격, 이 기기 모델]`, `[원격]`). `raw` 같은 마지막 칸은 없다 — 모두 실패하면 입력하지 않는다.
#[derive(Clone)]
pub struct SttChain {
    entries: Vec<ChainEntry<dyn SttProvider>>,
}

#[derive(Debug)]
pub struct SttChainOutcome {
    pub output: SttOutput,
    pub attempts: Vec<Attempt>,
}

#[derive(Debug)]
pub enum SttOutput {
    // `SttResult` 가 커서 다른 칸과 크기를 맞추려고 상자에 담는다.
    Provider {
        provider: String,
        result: Box<SttResult>,
        /// 이 제공자에게 실제로 실은 용어 목록. 제공자가 받지 않으면 비어 있다([`crate::SttCapabilities`]).
        vocabulary: Vec<String>,
    },
    Failed {
        reason: FallbackReason,
    },
    Cancelled,
}

impl SttChain {
    pub fn new(entries: Vec<ChainEntry<dyn SttProvider>>) -> Self {
        Self { entries }
    }

    pub fn entries(&self) -> &[ChainEntry<dyn SttProvider>] {
        &self.entries
    }

    /// 조각 하나를 전사한다. 제공자가 지원하지 않는 필드(용어 목록, 문맥 프롬프트)는 버린다(D-42: `debug` 한 줄).
    /// `deadline` 이 있으면 그 시각을 넘기지 않는다.
    pub async fn transcribe(
        &self,
        req: &SttRequest,
        deadline: Option<Instant>,
        cancel: &CancelToken,
    ) -> SttChainOutcome {
        self.transcribe_skipping(req, deadline, cancel, &HashSet::new())
            .await
    }

    /// [`Self::transcribe`] 와 같고, `skip` 에 든 제공자 ID 의 칸은 부르지 않는다(D-55: 한 발화 안에서 실패한 칸을
    /// 남은 조각에서 건너뛴다). 건너뛴 칸은 시도 목록에 넣지 않는다. 건너뛰는 기억은 부르는 쪽
    /// ([`crate::StreamingTranscriber`])이 녹음 세션마다 가진다 — 체인 하나를 여러 발화가 쓰는 곳(평가)에서 새지 않게.
    pub async fn transcribe_skipping(
        &self,
        req: &SttRequest,
        deadline: Option<Instant>,
        cancel: &CancelToken,
        skip: &HashSet<String>,
    ) -> SttChainOutcome {
        let entries: Vec<ChainEntry<dyn SttProvider>> = self
            .entries
            .iter()
            .filter(|e| !skip.contains(e.provider.id()))
            .cloned()
            .collect();
        // 칸은 차례로 부르고 성공하면 멈추므로, 마지막으로 부른 칸이 성공한 칸이다. 그 칸에 실은 용어를 남긴다.
        // 능력은 부를 때마다 다시 묻는다(첫 전사 때 모델을 올리는 제공자는 올리기 전에 용어를 받지 않는다).
        // 제공자가 길이 때문에 앞의 일부만 싣는다고 알리면(`vocabulary_sent`, D-55) 그만큼만 남긴다.
        let sent_vocabulary = Mutex::new(Vec::new());
        let (run, attempts) = run_entries(
            &entries,
            deadline,
            cancel,
            |p: &(dyn SttProvider + 'static), c| {
                let req = fit_request(p, req);
                let mut sent = req.vocabulary.clone();
                if let Some(n) = p.vocabulary_sent(&req) {
                    sent.truncate(n);
                }
                *sent_vocabulary
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = sent;
                p.transcribe(req, c)
            },
            |_, _| Ok(()),
        )
        .await;
        let output = match run {
            Run::Done(i, result) => SttOutput::Provider {
                provider: entries[i].provider.id().to_owned(),
                result: Box::new(result),
                vocabulary: sent_vocabulary
                    .into_inner()
                    .unwrap_or_else(PoisonError::into_inner),
            },
            Run::Fallback(reason) => SttOutput::Failed { reason },
            Run::Cancelled => SttOutput::Cancelled,
        };
        SttChainOutcome { output, attempts }
    }
}

/// 버리는 것은 `debug` 다(D-42). 모델이 영구히 받지 않는 기능이면(Whisper 의 용어 목록, D-39) 조각마다 생기는 정상
/// 동작이라, 그 사실은 제공자가 모델을 올릴 때 `info` 로 한 번 남긴다. 모델을 올리기 전이라 능력을 모르는 제공자
/// (앱의 첫 전사 때 올리는 제공자)가 버리는 것도 여기 같은 줄이다 — 트레이스가 실제로 실은 용어를 남긴다.
fn fit_request(provider: &dyn SttProvider, req: &SttRequest) -> SttRequest {
    let caps = provider.capabilities();
    let mut req = req.clone();
    if !caps.vocabulary && !req.vocabulary.is_empty() {
        tracing::debug!(
            provider = provider.id(),
            "provider ignores vocabulary; dropped"
        );
        req.vocabulary.clear();
        req.context_terms = 0;
    }
    if !caps.context_prompt && req.context_prompt.is_some() {
        tracing::debug!(
            provider = provider.id(),
            "provider ignores context prompt; dropped"
        );
        req.context_prompt = None;
    }
    req
}

#[cfg(test)]
mod tests;
