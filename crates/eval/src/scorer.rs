//! 회귀 확인의 채점기(core [`Scorer`]). `prompt propose`(CLI·MCP)와 설정 창 플레이그라운드의 「저장 전 확인」(D-69)이
//! 같은 것을 쓴다 — 회귀 확인의 CER·용어 판정이 `talkloft eval` 과 같은 정의여야 한다(playground.md 「안전장치」).

use talkloft_core::playground::Scorer;

use crate::metrics::{char_errors, term_accuracy};

/// `talkloft eval` 의 글자 오류율과 영어 용어 판정.
#[derive(Clone, Copy, Debug, Default)]
pub struct EvalScorer;

impl Scorer for EvalScorer {
    fn cer(&self, reference: &str, hypothesis: &str) -> Option<f64> {
        char_errors(reference, hypothesis).rate()
    }

    fn term_hits(&self, text: &str, terms: &[String]) -> usize {
        term_accuracy(text, terms).hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scorer_uses_the_eval_definitions() {
        assert_eq!(EvalScorer.cer("가나다라", "가나다마"), Some(0.25));
        assert_eq!(EvalScorer.cer("", "가"), None);
        let terms = vec!["React".to_owned(), "Vite".to_owned()];
        assert_eq!(EvalScorer.term_hits("React 와 vite", &terms), 1);
    }
}
