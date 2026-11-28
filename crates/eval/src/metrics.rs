//! 지표 함수 (evaluation.md 「지표」). 모두 텍스트만 받는 순수 함수라 STT·LLM 없이 시험한다.
//!
//! 발화 사이의 합산은 비율의 평균이 아니라 분자·분모를 따로 더한다([`CharErrors`], [`Ratio`] 의 `+`).
//! 글자 수가 많은 발화와 짧은 발화가 같은 무게를 갖지 않게 하기 위해서다.

use std::collections::HashMap;
use std::hash::Hash;
use std::ops::Add;

use serde::{Deserialize, Serialize};
use unicode_general_category::{GeneralCategory, get_general_category};
use unicode_normalization::UnicodeNormalization;

use crate::tone::{SentencePairing, SentenceTone, ToneComparison};

/// 글자 오류 수와 정규화한 정답의 글자 수.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "CharErrorsJson", from = "CharErrorsJson")]
pub struct CharErrors {
    pub edits: usize,
    pub reference_len: usize,
}

impl CharErrors {
    pub fn new(edits: usize, reference_len: usize) -> Self {
        Self {
            edits,
            reference_len,
        }
    }

    /// 글자 오류율. 정답이 비었으면 정의하지 않는다(`None`).
    pub fn rate(&self) -> Option<f64> {
        (self.reference_len > 0).then(|| self.edits as f64 / self.reference_len as f64)
    }
}

impl Add for CharErrors {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(
            self.edits + other.edits,
            self.reference_len + other.reference_len,
        )
    }
}

// JSON 에는 사람이 바로 읽도록 `rate` 를 함께 쓴다. 읽을 때는 분자·분모만 믿는다.
#[derive(Serialize, Deserialize)]
struct CharErrorsJson {
    edits: usize,
    reference_len: usize,
    #[serde(default, skip_deserializing)]
    rate: Option<f64>,
}

impl From<CharErrors> for CharErrorsJson {
    fn from(e: CharErrors) -> Self {
        Self {
            edits: e.edits,
            reference_len: e.reference_len,
            rate: e.rate(),
        }
    }
}

impl From<CharErrorsJson> for CharErrors {
    fn from(e: CharErrorsJson) -> Self {
        Self::new(e.edits, e.reference_len)
    }
}

/// 맞힌 수 / 전체 수. 용어 정확도에서는 맞힌 용어, 과잉 복원율에서는 영어로 바뀐 낱말,
/// 말투·어미 유지율에서는 유지된 문장을 센다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "RatioJson", from = "RatioJson")]
pub struct Ratio {
    pub hits: usize,
    pub total: usize,
}

impl Ratio {
    pub fn new(hits: usize, total: usize) -> Self {
        Self { hits, total }
    }

    /// 전체가 0이면 정의하지 않는다(`None`).
    pub fn rate(&self) -> Option<f64> {
        (self.total > 0).then(|| self.hits as f64 / self.total as f64)
    }
}

impl Add for Ratio {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(self.hits + other.hits, self.total + other.total)
    }
}

#[derive(Serialize, Deserialize)]
struct RatioJson {
    hits: usize,
    total: usize,
    #[serde(default, skip_deserializing)]
    rate: Option<f64>,
}

impl From<Ratio> for RatioJson {
    fn from(r: Ratio) -> Self {
        Self {
            hits: r.hits,
            total: r.total,
            rate: r.rate(),
        }
    }
}

impl From<RatioJson> for Ratio {
    fn from(r: RatioJson) -> Self {
        Self::new(r.hits, r.total)
    }
}

/// CER 계산 전 정규화: NFC, 문장부호(유니코드 일반 범주 P) 삭제, 공백 삭제, 소문자.
///
/// 기호(S 범주: `+`, `~`, `$` 등)는 남긴다. `C++` 를 `C` 로 받아쓴 것은 오류로 세야 하기 때문이다.
pub fn normalize_for_cer(text: &str) -> String {
    text.nfc()
        .filter(|&c| !c.is_whitespace() && !is_punctuation(c))
        .flat_map(char::to_lowercase)
        .collect()
}

fn is_punctuation(c: char) -> bool {
    use GeneralCategory::*;
    matches!(
        get_general_category(c),
        ConnectorPunctuation
            | DashPunctuation
            | OpenPunctuation
            | ClosePunctuation
            | InitialPunctuation
            | FinalPunctuation
            | OtherPunctuation
    )
}

/// 정규화한 두 텍스트의 글자 단위 편집 거리(삽입·삭제·치환 각 1).
pub fn char_errors(reference: &str, hypothesis: &str) -> CharErrors {
    let reference: Vec<char> = normalize_for_cer(reference).chars().collect();
    let hypothesis: Vec<char> = normalize_for_cer(hypothesis).chars().collect();
    CharErrors::new(edit_distance(&reference, &hypothesis), reference.len())
}

/// 단어 오류 수와 정규화한 정답의 단어 수. [`CharErrors`] 와 같은 꼴(편집 수 / 정답 길이)이고 단위만 단어다.
pub type WordErrors = CharErrors;

/// WER 계산 전 정규화: NFC, 문장부호(유니코드 일반 범주 P) 삭제, 소문자, 공백으로 나눔.
///
/// CER 정규화([`normalize_for_cer`])와 같지만 공백을 지우지 않고 단어 경계로 쓴다. 문장부호는 지우기만 하고 경계로
/// 쓰지 않는다 — `don't`·`Next.js` 가 한 단어로 남는다. 띄어 쓰는 언어(영어 팩, D-76 「평가」)에만 낸다.
pub fn normalize_for_wer(text: &str) -> Vec<String> {
    let cleaned: String = text
        .nfc()
        .filter(|&c| !is_punctuation(c))
        .flat_map(char::to_lowercase)
        .collect();
    cleaned.split_whitespace().map(str::to_owned).collect()
}

/// 정규화한 두 텍스트의 단어 단위 편집 거리(삽입·삭제·치환 각 1).
pub fn word_errors(reference: &str, hypothesis: &str) -> WordErrors {
    let reference = normalize_for_wer(reference);
    let hypothesis = normalize_for_wer(hypothesis);
    CharErrors::new(edit_distance(&reference, &hypothesis), reference.len())
}

fn edit_distance<T: PartialEq>(a: &[T], b: &[T]) -> usize {
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        current[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let substitution = previous[j] + usize::from(ca != cb);
            current[j + 1] = substitution.min(previous[j + 1] + 1).min(current[j] + 1);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()]
}

/// `terms` 중 `text` 에 대소문자까지 정확히 나온 수.
///
/// 용어 앞뒤가 ASCII 영숫자로 이어지면 더 긴 낱말의 일부로 보고 맞힌 것으로 세지 않는다
/// (`ReactNative` 안의 `React`). 한글 조사는 바로 붙어도 된다(`React에서`).
pub fn term_accuracy(text: &str, terms: &[String]) -> Ratio {
    let text: String = text.nfc().collect();
    let hits = terms
        .iter()
        .filter(|term| contains_term(&text, &term.nfc().collect::<String>()))
        .count();
    Ratio::new(hits, terms.len())
}

fn contains_term(text: &str, term: &str) -> bool {
    if term.is_empty() {
        return false;
    }
    let is_word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
    let starts_word = is_word(term.chars().next());
    let ends_word = is_word(term.chars().next_back());
    text.match_indices(term).any(|(start, _)| {
        let before = text[..start].chars().next_back();
        let after = text[start + term.len()..].chars().next();
        !(starts_word && is_word(before)) && !(ends_word && is_word(after))
    })
}

/// `keep_korean` 중 `final_text` 에 한글로 남지 않은 수.
///
/// 결과에서 그 낱말이 사라졌으면 영어로 바뀐 것으로 센다. 영어로 바뀐 것과 아예 빠진 것을
/// 가르지 않는 근사치다 — 가르려면 외래어 ↔ 영어 대응표가 필요하다.
pub fn over_restoration(final_text: &str, keep_korean: &[String]) -> Ratio {
    let text: String = final_text.nfc().collect();
    let restored = keep_korean
        .iter()
        .filter(|word| !text.contains(word.nfc().collect::<String>().as_str()))
        .count();
    Ratio::new(restored, keep_korean.len())
}

/// LLM 입력과 최종 결과의 말투 등급 유지: 등급이 같은 결과 문장 / 채점한 결과 문장, 그리고 그중 짝이
/// 없어 입력의 대표 등급과 비교한 결과 문장 / 채점한 결과 문장.
///
/// 채점 규칙은 core [`ToneComparison::level_retention`] 그대로다(evaluation.md 「지표」).
pub fn tone_retention(comparison: &ToneComparison, pairing: &SentencePairing) -> (Ratio, Ratio) {
    let r = comparison.level_retention(pairing);
    (
        Ratio::new(r.same, r.scored),
        Ratio::new(r.unpaired, r.scored),
    )
}

/// `expected` 와 최종 결과의 종결 어미 유지: 어미 분포의 겹침 / 어미가 많은 쪽의 수.
/// 어미를 찾지 못한 문장(판단 불가)은 뺀다. `comparison` 은 `expected` → 최종 결과 비교다.
pub fn ending_retention(comparison: &ToneComparison) -> Ratio {
    let endings = |tones: &[SentenceTone]| -> Vec<String> {
        tones
            .iter()
            .filter_map(|t| t.ending.as_ref().map(|e| e.expose().clone()))
            .collect()
    };
    multiset_overlap(endings(&comparison.input), endings(&comparison.output))
}

fn multiset_overlap<T: Eq + Hash>(a: Vec<T>, b: Vec<T>) -> Ratio {
    let total = a.len().max(b.len());
    let mut counts: HashMap<T, usize> = HashMap::new();
    for x in a {
        *counts.entry(x).or_default() += 1;
    }
    let mut overlap = 0;
    for x in b {
        if let Some(n) = counts.get_mut(&x).filter(|n| **n > 0) {
            *n -= 1;
            overlap += 1;
        }
    }
    Ratio::new(overlap, total)
}

/// 최근접 순위 백분위수: 정렬한 값의 `ceil(p/100 × n)` 번째. 보간하지 않으므로 늘 실제로 잰 값이다.
pub fn percentile(values: &[u64], p: u8) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let rank = (usize::from(p) * sorted.len()).div_ceil(100).max(1);
    Some(sorted[rank.min(sorted.len()) - 1])
}
