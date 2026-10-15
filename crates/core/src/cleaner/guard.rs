//! 출력 검사 (cleanup-prompt.md 「출력 검사」, D-12).
//!
//! 정리할 수 있는 것(사고 블록·남은 태그·감싼 따옴표·코드 펜스·라벨)은 지우고, 답변·요약·잘림으로 보이면
//! 실패로 본다. 보고서([`GuardReport`])에는 수치와 항목 이름만 들어간다 — 로그·`guard_json` 에 내용이
//! 나가지 않게 한다(규칙 3).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::prompt::BaseStyle;
use crate::sensitive::Sensitive;

/// 길이 비율 허용 범위(양 끝 포함).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RatioRange {
    pub min: f64,
    pub max: f64,
}

/// 출력 검사 기준. 기본값은 cleanup-prompt.md 의 초기값이고, 평가 세트의 오탐률·누락률로 조정한다
/// (D-12 「평가로 조정할 것」). 기준을 바꿀 수는 있어도 검사를 끌 수는 없다(규칙 9).
#[derive(Clone, Debug, PartialEq)]
pub struct GuardSettings {
    pub minimal: RatioRange,
    pub casual: RatioRange,
    pub polished: RatioRange,
    /// 입력 용어 중 출력에서 사라진 비율이 이 값을 **넘으면** 실패다. cleanup-prompt.md 는 「넘으면」,
    /// D-12 는 「이상」이라 적었다 — 설계 문서(원본)를 따른다.
    pub max_term_loss: f64,
    /// 이 글자 수 이상인 영어 단어만 용어로 센다.
    pub min_term_chars: usize,
}

impl Default for GuardSettings {
    fn default() -> Self {
        Self {
            minimal: RatioRange { min: 0.5, max: 1.3 },
            casual: RatioRange { min: 0.4, max: 1.4 },
            polished: RatioRange { min: 0.4, max: 1.8 },
            max_term_loss: 0.3,
            min_term_chars: 2,
        }
    }
}

impl GuardSettings {
    pub fn range(&self, style: BaseStyle) -> RatioRange {
        match style {
            BaseStyle::Minimal => self.minimal,
            BaseStyle::Casual => self.casual,
            BaseStyle::Polished => self.polished,
        }
    }
}

/// 처음 걸린 검사 항목.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuardFailure {
    /// 정리하고 나니 아무것도 없다.
    Empty,
    /// 길이 비율이 범위 밖이다. 위로 넘으면 답변을 덧붙였을, 아래로 넘으면 요약했을 가능성이 높다.
    LengthRatio,
    /// 입력의 영어 용어·사전 용어를 너무 많이 잃었다.
    TermLoss,
}

impl GuardFailure {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::LengthRatio => "length_ratio",
            Self::TermLoss => "term_loss",
        }
    }
}

/// 정리 단계에서 지운 것의 개수.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removed {
    pub think_blocks: u32,
    pub transcript_tags: u32,
    pub code_fences: u32,
    pub quotes: u32,
    pub labels: u32,
}

/// 검사 항목별 값과 결과. `guard_json` 의 한 칸이다.
///
/// eval 의 `items.jsonl` 이 이 모양으로 저장했다가 다시 읽는다(`compare`·`score`). 칸을 더할 때는 옛 결과가
/// 읽히도록 `#[serde(default)]` 를 붙인다.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GuardReport {
    pub passed: bool,
    pub failure: Option<GuardFailure>,
    pub removed: Removed,
    /// 공백을 뺀 글자 수.
    pub input_chars: usize,
    pub output_chars: usize,
    /// 출력 ÷ 입력. 출력이 비었으면 `None`.
    pub length_ratio: Option<f64>,
    pub length_range: RatioRange,
    pub terms_total: usize,
    pub terms_missing: usize,
    /// 잃은 용어 비율. 용어가 없으면 `None`.
    pub term_loss: Option<f64>,
    pub max_term_loss: f64,
}

/// 검사 결과와, 통과했을 때 입력할 정리된 텍스트.
#[derive(Clone, Debug)]
pub struct Checked {
    pub text: Sensitive<String>,
    pub report: GuardReport,
}

impl Checked {
    /// 체인 시도 기록·로그에 남기는 실패 설명. 항목 이름과 수치만 담는다.
    pub fn detail(&self) -> String {
        let r = &self.report;
        match r.failure {
            None => "output check passed".to_owned(),
            Some(GuardFailure::Empty) => "output check: empty".to_owned(),
            Some(GuardFailure::LengthRatio) => format!(
                "output check: length_ratio {:.2} outside {:.2}..{:.2}",
                r.length_ratio.unwrap_or(0.0),
                r.length_range.min,
                r.length_range.max
            ),
            Some(GuardFailure::TermLoss) => format!(
                "output check: term_loss {}/{} over {:.2}",
                r.terms_missing, r.terms_total, r.max_term_loss
            ),
        }
    }
}

pub(crate) fn check(
    input: &str,
    output: &str,
    style: BaseStyle,
    vocabulary: &[String],
    settings: &GuardSettings,
) -> Checked {
    let mut removed = Removed::default();
    let cleaned = clean(input, output, &mut removed);

    let input_chars = count_non_space(input);
    let output_chars = count_non_space(&cleaned);
    let range = settings.range(style);
    let length_ratio =
        (output_chars > 0 && input_chars > 0).then(|| output_chars as f64 / input_chars as f64);

    let terms = terms(input, vocabulary, settings.min_term_chars);
    let lowered = cleaned.to_lowercase();
    let terms_missing = terms
        .iter()
        .filter(|t| !lowered.contains(t.as_str()))
        .count();
    let term_loss = (!terms.is_empty()).then(|| terms_missing as f64 / terms.len() as f64);

    let failure = if output_chars == 0 {
        Some(GuardFailure::Empty)
    } else if length_ratio.is_some_and(|r| r < range.min || r > range.max) {
        Some(GuardFailure::LengthRatio)
    } else if term_loss.is_some_and(|l| l > settings.max_term_loss) {
        Some(GuardFailure::TermLoss)
    } else {
        None
    };

    Checked {
        text: Sensitive::new(cleaned),
        report: GuardReport {
            passed: failure.is_none(),
            failure,
            removed,
            input_chars,
            output_chars,
            length_ratio: length_ratio.map(round4),
            length_range: range,
            terms_total: terms.len(),
            terms_missing,
            term_loss: term_loss.map(round4),
            max_term_loss: settings.max_term_loss,
        },
    }
}

// --- 정리 ---

static THINK_BLOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<(think|thinking|reasoning)>.*?</(think|thinking|reasoning)>")
        .expect("valid regex")
});
/// 닫는 태그만 있다: 여는 태그 없이 사고를 내보내는 모델(Qwen3 일부 설정 등). 앞부분이 전부 사고다.
static THINK_HEAD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)^.*?</(think|thinking|reasoning)>").expect("valid regex"));
/// 여는 태그만 있다: 사고 중에 잘린 응답. 뒷부분이 전부 사고다.
static THINK_TAIL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<(think|thinking|reasoning)>.*$").expect("valid regex"));
static TRANSCRIPT_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)</?transcript>").expect("valid regex"));
static CODE_FENCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)^```[A-Za-z0-9_-]*[ \t]*\n(.*?)\n?```$").expect("valid regex")
});
/// 앞에 붙는 라벨. 콜론(반각·전각) 뒤 공백·줄바꿈까지 지운다.
static LABEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(정리된 텍스트|정리된 문장|정리 결과|결과|출력|cleaned text|cleaned transcript|cleaned|corrected text|output|result|transcript)\s*[:：]\s*",
    )
    .expect("valid regex")
});

const QUOTE_PAIRS: &[(char, char)] = &[
    ('"', '"'),
    ('\'', '\''),
    ('“', '”'),
    ('‘', '’'),
    ('「', '」'),
    ('『', '』'),
    ('`', '`'),
];

fn clean(input: &str, output: &str, removed: &mut Removed) -> String {
    let mut s = output.to_owned();

    let blocks = THINK_BLOCK.find_iter(&s).count();
    if blocks > 0 {
        s = THINK_BLOCK.replace_all(&s, "").into_owned();
    }
    let mut think = blocks;
    if THINK_HEAD.is_match(&s) {
        s = THINK_HEAD.replace(&s, "").into_owned();
        think += 1;
    }
    if THINK_TAIL.is_match(&s) {
        s = THINK_TAIL.replace(&s, "").into_owned();
        think += 1;
    }
    removed.think_blocks = u32::try_from(think).unwrap_or(u32::MAX);

    let tags = TRANSCRIPT_TAG.find_iter(&s).count();
    if tags > 0 {
        s = TRANSCRIPT_TAG.replace_all(&s, "").into_owned();
        removed.transcript_tags = u32::try_from(tags).unwrap_or(u32::MAX);
    }

    // 라벨·펜스·따옴표는 겹쳐 나올 수 있어(`Output: "…"`) 더 지울 것이 없을 때까지 되풀이한다.
    let input_label = LABEL
        .find(input.trim_start())
        .map(|m| m.as_str().trim().to_lowercase());
    let mut s = s.trim().to_owned();
    loop {
        let before = s.len();
        if let Some(m) = LABEL.find(&s) {
            // 입력도 같은 라벨로 시작하면 말한 내용이다(「결과: 테스트 세 개 실패」).
            let same = input_label.as_deref() == Some(m.as_str().trim().to_lowercase().as_str());
            if !same {
                s = s[m.end()..].trim().to_owned();
                removed.labels += 1;
            }
        }
        if let Some(c) = CODE_FENCE.captures(&s) {
            s = c[1].trim().to_owned();
            removed.code_fences += 1;
        }
        if let Some(inner) = unwrap_quotes(&s) {
            s = inner.trim().to_owned();
            removed.quotes += 1;
        }
        if s.len() == before {
            return s;
        }
    }
}

/// 전체를 감싼 따옴표 한 쌍을 벗긴다. 안에 같은 닫는 따옴표가 있으면(`"A"랑 "B"`) 감싼 것이 아니다.
fn unwrap_quotes(s: &str) -> Option<&str> {
    let first = s.chars().next()?;
    let &(_, close) = QUOTE_PAIRS.iter().find(|(open, _)| *open == first)?;
    let rest = &s[first.len_utf8()..];
    let inner = rest.strip_suffix(close)?;
    (!inner.contains(close)).then_some(inner)
}

fn count_non_space(s: &str) -> usize {
    s.chars().filter(|c| !c.is_whitespace()).count()
}

static ENGLISH_WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9]+").expect("valid regex"));

/// 입력의 영어 단어(글자 하나 이상 든 ASCII 영숫자 연속, `min_chars` 이상)와 입력에 나온 사전 용어.
/// 소문자로 맞춰 겹치는 것을 한 번만 센다 — 대소문자만 고친 것은 잃은 것이 아니다.
fn terms(input: &str, vocabulary: &[String], min_chars: usize) -> BTreeSet<String> {
    let lowered = input.to_lowercase();
    let mut out: BTreeSet<String> = ENGLISH_WORD
        .find_iter(&lowered)
        .map(|m| m.as_str())
        .filter(|w| w.len() >= min_chars && w.chars().any(|c| c.is_ascii_alphabetic()))
        .map(str::to_owned)
        .collect();
    for term in vocabulary {
        let term = term.trim().to_lowercase();
        if !term.is_empty() && lowered.contains(&term) {
            out.insert(term);
        }
    }
    out
}

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}
