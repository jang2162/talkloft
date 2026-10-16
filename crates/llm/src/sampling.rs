//! 표본 추출 매개변수(`temperature`)를 받는 모델인지 모델 이름으로 판정한다 (D-12 보완, 결정 3).
//!
//! 모델 목록을 고칠 곳은 이 파일 하나다. 두 제공자가 기본값의 방향이 반대다:
//!
//! - Anthropic 은 **받는 모델만 나열한다.** Claude 4.7 이후(Opus 4.7·4.8·5·5.5, Sonnet 5, Fable)는
//!   `temperature` 를 보내기만 해도, Sonnet 5.5·Haiku 5.5 는 기본값(1)이 아니면 400 이다. 새 모델일수록
//!   거부하므로 모르는 이름은 보내지 않는다 — 빠뜨려도 400 은 나지 않고 결정성만 잃는다.
//! - OpenAI 호환은 **거부하는 모델만 규칙으로 고른다.** Ollama·llama.cpp·LM Studio·Gemini 등 대부분이
//!   받는다. 거부하는 것은 OpenAI 추론 모델(o 계열, gpt-5 이후)이다.
//!
//! 설정에 모델별 덮어쓰기 칸을 두지 않은 이유: 결정 기록이 정한 선택 필드는 `effort`·`reasoning_effort`
//! 뿐이다. 이 목록이 낡아 400 이 나면 그 제공자는 `unavailable` 로 다음 제공자에 넘어가고, 트레이스
//! `llm_params_json` 에 보낸 `temperature` 가 남아 원인을 찾을 수 있다.

/// `temperature` 를 받는 Claude 모델의 이름 앞부분. 뒤에는 이름의 끝이나 `-`(날짜·`-v1:0`)·`@`(Vertex)만
/// 온다 — `claude-sonnet-4-6` 이 `claude-sonnet-4-60` 을 고르지 않게.
const ANTHROPIC_SAMPLING_MODELS: &[&str] = &[
    "claude-3",
    "claude-opus-4-20250514",
    "claude-sonnet-4-20250514",
    "claude-opus-4-0",
    "claude-sonnet-4-0",
    "claude-opus-4-1",
    "claude-opus-4-5",
    "claude-sonnet-4-5",
    "claude-haiku-4-5",
    "claude-opus-4-6",
    "claude-sonnet-4-6",
];

/// OpenAI 추론 모델 계열 중 가장 낮은 `gpt-` 주 버전. 이 버전 이후의 `gpt-N` 은 모두 추론 모델로 본다.
const OPENAI_FIRST_REASONING_GPT: u32 = 5;

/// Bedrock(`anthropic.…`, `us.anthropic.…`) 등 앞에 붙은 것을 떼고 `claude-` 부터 본다.
pub(crate) fn anthropic_accepts_temperature(model: &str) -> bool {
    let model = model.to_ascii_lowercase();
    let Some(start) = model.find("claude-") else {
        return false;
    };
    let name = &model[start..];
    ANTHROPIC_SAMPLING_MODELS.iter().any(|prefix| {
        name.strip_prefix(prefix)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(['-', '@']))
    })
}

/// OpenRouter 등의 `openai/…` 처럼 앞에 붙은 경로는 떼고 마지막 조각만 본다.
pub(crate) fn openai_accepts_temperature(model: &str) -> bool {
    let model = model.to_ascii_lowercase();
    let name = model.rsplit('/').next().unwrap_or(&model);
    !is_openai_reasoning_model(name)
}

/// `o1`·`o3-mini`·`o4-mini` 같은 o 계열과 `gpt-5`·`gpt-5.1`·`gpt-6` 이후. `gpt-oss` 는 주 버전이 없어
/// 해당하지 않는다(로컬 서버가 `temperature` 를 받는다).
fn is_openai_reasoning_model(name: &str) -> bool {
    if let Some(rest) = name.strip_prefix('o') {
        return rest.starts_with(|c: char| c.is_ascii_digit());
    }
    let Some(rest) = name.strip_prefix("gpt-") else {
        return false;
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits
        .parse::<u32>()
        .is_ok_and(|major| major >= OPENAI_FIRST_REASONING_GPT)
}
