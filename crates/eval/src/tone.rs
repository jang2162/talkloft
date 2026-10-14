//! 말투 등급 분류기를 받는 자리 (playground.md 「말투 변화 감지」, D-17).
//!
//! 분류 규칙은 core 가 갖는다(구현 안내 작업 4). eval 은 분류기를 만들지 않고 이 trait 으로 받는다 —
//! 평가와 앱의 말투 변화 표시가 같은 규칙을 써야 평가 결과가 앱 동작을 대변한다(D-14 「근거」).

/// 문장 끝 종결 어미로 정한 말투 등급.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Register {
    /// 합쇼체(-습니다, -습니까).
    Hapsyo,
    /// 해요체(-요).
    Haeyo,
    /// 해체(반말, -어/-아/-지/-거든 등).
    Hae,
    /// 판단 불가.
    Unknown,
}

/// 문장 하나의 분류 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentenceTone {
    pub register: Register,
    /// 종결 어미(예: `"거든요"`). 찾지 못했으면 `None`.
    pub ending: Option<String>,
}

/// 텍스트를 문장으로 나누고 문장마다 말투 등급과 종결 어미를 낸다.
pub trait ToneClassifier {
    fn classify(&self, text: &str) -> Vec<SentenceTone>;
}

impl<F> ToneClassifier for F
where
    F: Fn(&str) -> Vec<SentenceTone>,
{
    fn classify(&self, text: &str) -> Vec<SentenceTone> {
        self(text)
    }
}
