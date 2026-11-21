//! 말투 등급 분류기를 받는 자리 (playground.md 「말투 변화 감지」, D-17).
//!
//! 분류 규칙은 core(`talkloft_core::tone`)가 갖고 eval 은 분류기를 만들지 않는다 — 평가와 앱의 말투
//! 변화 표시가 같은 규칙을 써야 평가 결과가 앱 동작을 대변한다(D-14 「근거」). 이 trait 은 채점을
//! 분류기 없이(또는 가짜 분류기로) 돌릴 수 있게 하는 자리다.

use talkloft_core::tone;
pub use talkloft_core::tone::{
    LevelRetention, SentencePair, SentencePairing, SentenceTone, ToneComparison, ToneLevel,
    align_sentences, pair_sentences,
};

/// 두 텍스트를 문장으로 나누고 문장마다 말투 등급·종결 어미를 매겨 비교한다.
///
/// 문장은 core [`tone::split_sentences`] 와 같은 순서·개수로 나눠야 한다. 말투 등급 유지율의 짝
/// ([`pair_sentences`])이 그 문장 번호를 쓴다. 짝 짓기와 채점은 core 가 갖는다
/// ([`ToneComparison::level_retention`]) — 플레이그라운드 제안 비교와 같은 함수다.
pub trait ToneClassifier {
    fn compare(&self, input: &str, output: &str) -> ToneComparison;
}

/// core 의 분류기. 앱이 트레이스에 `tone_shift` 를 남길 때와 같은 규칙이다.
#[derive(Debug, Clone, Copy, Default)]
pub struct CoreToneClassifier;

impl ToneClassifier for CoreToneClassifier {
    fn compare(&self, input: &str, output: &str) -> ToneComparison {
        tone::compare(input, output)
    }
}

impl<F> ToneClassifier for F
where
    F: Fn(&str, &str) -> ToneComparison,
{
    fn compare(&self, input: &str, output: &str) -> ToneComparison {
        self(input, output)
    }
}
