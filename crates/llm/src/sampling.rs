//! 표본 추출 매개변수(`temperature`)를 받는지(D-29), 추론을 끌 수 있는지(D-95)를 모델 이름으로 판정한다.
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

/// `temperature` 를 받는 Claude 모델의 이름 앞부분.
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

/// 요청에 `thinking` 이 없으면 추론을 켜고, `{"type":"disabled"}` 로 끌 수 있는 Claude 모델. 끌 수
/// 없는 모델(Opus 5.5·Sonnet 5.5·Fable)에 보내면 400 이라 정리가 늘 실패하므로 확인한 모델만 넣는다.
/// Opus 5·Sonnet 5 도 끌 수 있지만 이 앱에서 재지 않아 넣지 않았다(D-95).
const ANTHROPIC_THINKING_OFF_MODELS: &[&str] = &["claude-haiku-5-5"];

/// OpenAI 추론 모델 계열 중 가장 낮은 `gpt-` 주 버전. 이 버전 이후의 `gpt-N` 은 모두 추론 모델로 본다.
const OPENAI_FIRST_REASONING_GPT: u32 = 5;

pub(crate) fn anthropic_accepts_temperature(model: &str) -> bool {
    is_anthropic_model(model, ANTHROPIC_SAMPLING_MODELS)
}

/// 요청에 `thinking: {"type":"disabled"}` 를 실을지. `effort` 는 요청에 싣는 값이고, 없으면 모델 기본값
/// (Haiku 5.5 는 `medium`)이다. `xhigh`·`max` 와 함께 끄면 API 가 400 을 내므로, 받는다고 확인한 값만
/// 고른다.
pub(crate) fn anthropic_thinking_off(model: &str, effort: Option<&str>) -> bool {
    matches!(effort, None | Some("low" | "medium" | "high"))
        && is_anthropic_model(model, ANTHROPIC_THINKING_OFF_MODELS)
}

/// Bedrock(`anthropic.…`, `us.anthropic.…`) 등 앞에 붙은 것을 떼고 `claude-` 부터 본다. 이름 뒤에는
/// 끝이나 `-`(날짜·`-v1:0`)·`@`(Vertex)만 온다 — `claude-sonnet-4-6` 이 `claude-sonnet-4-60` 을 고르지 않게.
fn is_anthropic_model(model: &str, names: &[&str]) -> bool {
    let model = model.to_ascii_lowercase();
    let Some(start) = model.find("claude-") else {
        return false;
    };
    let name = &model[start..];
    names.iter().any(|prefix| {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thinking_is_turned_off_only_where_the_api_accepts_it() {
        let cases = [
            ("claude-haiku-5-5", None, true),
            ("claude-haiku-5-5", Some("low"), true),
            ("claude-haiku-5-5", Some("medium"), true),
            ("claude-haiku-5-5", Some("high"), true),
            ("claude-haiku-5-5", Some("xhigh"), false),
            ("claude-haiku-5-5", Some("max"), false),
            // Bedrock·Vertex·날짜 꼴 이름도 같은 모델로 본다.
            ("anthropic.claude-haiku-5-5", None, true),
            ("us.anthropic.claude-haiku-5-5-v1:0", None, true),
            ("claude-haiku-5-5@default", None, true),
            ("Claude-Haiku-5-5", None, true),
            ("claude-haiku-5-50", None, false),
            ("claude-haiku-4-5", None, false),
            ("claude-opus-5-5", Some("low"), false),
            ("claude-sonnet-5-5", Some("low"), false),
            ("claude-fable-5-2", None, false),
            ("claude-fast", None, false),
        ];
        for (model, effort, off) in cases {
            assert_eq!(
                anthropic_thinking_off(model, effort),
                off,
                "{model} {effort:?}"
            );
        }
    }
}
