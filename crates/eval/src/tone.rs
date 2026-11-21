//! 말투 등급 분류기를 받는 자리 (playground.md 「말투 변화 감지」, D-17).
//!
//! 분류 규칙은 core(`talkloft_core::tone`)가 갖고 eval 은 분류기를 만들지 않는다 — 평가와 앱의 말투
//! 변화 표시가 같은 규칙을 써야 평가 결과가 앱 동작을 대변한다(D-14 「근거」). 이 trait 은 채점을
//! 분류기 없이(또는 가짜 분류기로) 돌릴 수 있게 하는 자리다.

use talkloft_core::tone;
pub use talkloft_core::tone::{SentenceTone, ToneComparison, ToneLevel};
use unicode_normalization::UnicodeNormalization;

/// 두 텍스트를 문장으로 나누고 문장마다 말투 등급·종결 어미를 매겨 비교한다.
///
/// 문장은 core [`tone::split_sentences`] 와 같은 순서·개수로 나눠야 한다. 말투 등급 유지율의 짝
/// ([`pair_sentences`])이 그 문장 번호를 쓴다.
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

/// 결과 문장 하나가 짝지을 입력 문장으로 인정받는 최소 몫: 결과 문장의 내용 글자 중 입력과 겹친
/// 글자가 이 비율(1/3) 이상이어야 한다. LLM 이 STT 오류를 고쳐 글자가 많이 바뀐 문장도 짝을 찾고,
/// 입력에 없던 새 문장이 흔한 음절 몇 개(「다」 등)로 짝을 얻지 않게 하는 값이다.
const MIN_SHARED_NUM: usize = 1;
const MIN_SHARED_DEN: usize = 3;

/// 결과 문장마다 짝지을 입력 문장 번호(evaluation.md 「지표」 말투 등급 유지율).
///
/// 두 텍스트를 core [`tone::split_sentences`] 로 나눈 뒤 [`align_sentences`] 로 짝짓는다.
pub fn pair_sentences(input: &str, output: &str) -> Vec<Option<usize>> {
    align_sentences(
        &tone::split_sentences(input),
        &tone::split_sentences(output),
    )
}

/// 결과 문장마다, 그 내용이 끝나는 입력 문장의 번호. 짝이 없으면 `None`.
///
/// 문장 경계를 버린 내용 글자(문자·숫자, NFC, 소문자)를 양쪽에서 최장 공통 부분열로 맞춘 뒤, 결과
/// 문장의 마지막 겹친 글자가 든 입력 문장과 짝짓는다. LLM 이 STT 조각을 합치면 결과 문장의 끝은 마지막
/// 조각의 끝과 맞고(종결 어미가 거기 있다), 한 문장을 나누면 나뉜 문장들이 모두 그 입력 문장과 짝이
/// 된다. 겹친 글자가 결과 문장 내용의 [`MIN_SHARED_NUM`]/[`MIN_SHARED_DEN`] 에 못 미치면 입력에 없던 새
/// 문장으로 보고 짝짓지 않는다. 결과 문장과 짝이 되지 못한 입력 문장(빠진 말, 합쳐진 앞 조각)은 세지
/// 않는다.
pub fn align_sentences(input: &[&str], output: &[&str]) -> Vec<Option<usize>> {
    let (a, a_owner) = content_chars(input);
    let (b, b_owner) = content_chars(output);
    let (n, m) = (a.len(), b.len());
    let width = m + 1;
    // lcs[i * width + j] = a[i..] 와 b[j..] 의 최장 공통 부분열 길이.
    let mut lcs = vec![0u32; (n + 1) * width];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i * width + j] = if a[i] == b[j] {
                lcs[(i + 1) * width + j + 1] + 1
            } else {
                lcs[(i + 1) * width + j].max(lcs[i * width + j + 1])
            };
        }
    }

    let mut shared = vec![0usize; output.len()];
    let mut last = vec![None; output.len()];
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            shared[b_owner[j]] += 1;
            last[b_owner[j]] = Some(a_owner[i]);
            i += 1;
            j += 1;
        } else if lcs[(i + 1) * width + j] >= lcs[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }

    let mut total = vec![0usize; output.len()];
    for &owner in &b_owner {
        total[owner] += 1;
    }
    (0..output.len())
        .map(|k| {
            let enough = shared[k] * MIN_SHARED_DEN >= total[k] * MIN_SHARED_NUM;
            last[k].filter(|_| shared[k] > 0 && enough)
        })
        .collect()
}

/// 문장들의 내용 글자와 각 글자가 든 문장 번호.
fn content_chars(sentences: &[&str]) -> (Vec<char>, Vec<usize>) {
    let mut chars = Vec::new();
    let mut owners = Vec::new();
    for (index, sentence) in sentences.iter().enumerate() {
        for c in sentence
            .nfc()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
        {
            chars.push(c);
            owners.push(index);
        }
    }
    (chars, owners)
}
