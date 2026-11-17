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

/// 출력 검사 기준. 기본값은 평가 세트의 오탐률로 정한 값이다(cleanup-prompt.md 「기준값」, D-45).
/// 기준을 바꿀 수는 있어도 검사를 끌 수는 없다(규칙 9).
#[derive(Clone, Debug, PartialEq)]
pub struct GuardSettings {
    pub minimal: RatioRange,
    pub casual: RatioRange,
    pub polished: RatioRange,
    /// 입력에 나온 사전 용어 중 출력에서 사라진 비율이 이 값을 **넘으면** 실패다. cleanup-prompt.md 는
    /// 「넘으면」, D-12 는 「이상」이라 적었다 — 설계 문서(원본)를 따른다.
    pub max_term_loss: f64,
}

impl Default for GuardSettings {
    fn default() -> Self {
        Self {
            minimal: RatioRange { min: 0.5, max: 2.0 },
            casual: RatioRange { min: 0.4, max: 2.0 },
            polished: RatioRange { min: 0.4, max: 2.0 },
            max_term_loss: 0.3,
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
    /// 입력에 나온 사전 용어를 너무 많이 잃었다.
    TermLoss,
    /// 결과에 선택 텍스트의 긴 구절([`COPIED_PHRASE_CHARS`]자 이상)이 그대로 있고 받아쓴 입력에는 없다(D-20).
    CopiedSelection,
    /// 명령 방식(D-20): 결과가 다시 쓴 글 대신 설명문(「다음은 수정된 텍스트입니다:」)으로 시작한다.
    Explanation,
}

/// 베낀 구절로 보는 길이(selection-context.md 「맥락 방식」: 20자 이상). 공백 묶음은 한 칸으로 센다.
pub const COPIED_PHRASE_CHARS: usize = 20;

impl GuardFailure {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::LengthRatio => "length_ratio",
            Self::TermLoss => "term_loss",
            Self::CopiedSelection => "copied_selection",
            Self::Explanation => "explanation",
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
    /// 길이 비율의 허용 범위. 명령 방식은 길이 비율을 보지 않아 `None` 이고 싣지 않는다(정리 방식은 늘 있어 옛 모양 그대로다).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_range: Option<RatioRange>,
    pub terms_total: usize,
    pub terms_missing: usize,
    /// 잃은 용어 비율. 용어가 없으면 `None`.
    pub term_loss: Option<f64>,
    pub max_term_loss: f64,
    /// 맥락 방식에서 결과가 선택 텍스트에서 그대로 가져온(입력에는 없는) 가장 긴 구절의 글자 수. 맥락이 없거나
    /// [`COPIED_PHRASE_CHARS`] 보다 짧으면 `None`. `None` 이면 싣지 않는다 — 맥락 없는 응답의 `guard_json`·평가의
    /// `items.jsonl` 이 이 칸을 더하기 전과 같은 모양으로 남는다(옛 결과를 그대로 다시 읽는 시험).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copied_chars: Option<usize>,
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
            Some(GuardFailure::LengthRatio) => {
                let range = r.length_range.unwrap_or(RatioRange { min: 0.0, max: 0.0 });
                format!(
                    "output check: length_ratio {:.2} outside {:.2}..{:.2}",
                    r.length_ratio.unwrap_or(0.0),
                    range.min,
                    range.max
                )
            }
            Some(GuardFailure::TermLoss) => format!(
                "output check: term_loss {}/{} over {:.2}",
                r.terms_missing, r.terms_total, r.max_term_loss
            ),
            Some(GuardFailure::CopiedSelection) => format!(
                "output check: copied_selection {} chars",
                r.copied_chars.unwrap_or(0)
            ),
            Some(GuardFailure::Explanation) => "output check: explanation".to_owned(),
        }
    }
}

pub(crate) fn check(
    input: &str,
    output: &str,
    style: BaseStyle,
    vocabulary: &[String],
    selected_text: Option<&str>,
    settings: &GuardSettings,
) -> Checked {
    let mut removed = Removed::default();
    let cleaned = clean(input, output, &mut removed);

    let input_chars = count_non_space(input);
    let output_chars = count_non_space(&cleaned);
    let range = settings.range(style);
    let length_ratio =
        (output_chars > 0 && input_chars > 0).then(|| output_chars as f64 / input_chars as f64);

    let terms = terms(input, vocabulary);
    let lowered = cleaned.to_lowercase();
    let terms_missing = terms
        .iter()
        .filter(|t| !lowered.contains(t.as_str()))
        .count();
    let term_loss = (!terms.is_empty()).then(|| terms_missing as f64 / terms.len() as f64);
    let copied_chars = selected_text.and_then(|selected| copied_phrase(input, &cleaned, selected));

    let failure = if output_chars == 0 {
        Some(GuardFailure::Empty)
    } else if length_ratio.is_some_and(|r| r < range.min || r > range.max) {
        Some(GuardFailure::LengthRatio)
    } else if term_loss.is_some_and(|l| l > settings.max_term_loss) {
        Some(GuardFailure::TermLoss)
    } else if copied_chars.is_some() {
        Some(GuardFailure::CopiedSelection)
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
            length_range: Some(range),
            terms_total: terms.len(),
            terms_missing,
            term_loss: term_loss.map(round4),
            max_term_loss: settings.max_term_loss,
            copied_chars,
        },
    }
}

/// 명령 방식(selection-context.md 「명령 방식」)의 출력 검사. 정리 단계는 정리 방식과 같고, 빈 결과와 설명문만 거른다 —
/// 길이는 지시에 따라 크게 바뀔 수 있어 비율을 보지 않고, 사전 용어·베낀 구절도 보지 않는다. `selected` 는 다시 쓸
/// 선택 텍스트다: 라벨을 지울지(선택 텍스트도 그 라벨로 시작하면 지우지 않는다)와 설명문 판정(선택 텍스트 첫 줄도 그
/// 꼴이면 거르지 않는다)에 쓴다. `input_chars` 는 선택 텍스트의 글자 수, `length_ratio` 는 참고로만 남긴다.
pub(crate) fn check_command(output: &str, selected: &str, settings: &GuardSettings) -> Checked {
    let mut removed = Removed::default();
    let cleaned = clean(selected, output, &mut removed);
    let input_chars = count_non_space(selected);
    let output_chars = count_non_space(&cleaned);
    let length_ratio =
        (output_chars > 0 && input_chars > 0).then(|| output_chars as f64 / input_chars as f64);
    let failure = if output_chars == 0 {
        Some(GuardFailure::Empty)
    } else if starts_with_explanation(&cleaned) && !starts_with_explanation(selected) {
        Some(GuardFailure::Explanation)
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
            length_range: None,
            terms_total: 0,
            terms_missing: 0,
            term_loss: None,
            max_term_loss: settings.max_term_loss,
            copied_chars: None,
        },
    }
}

/// 한국어 설명문 첫 줄: 「(다음은·아래는) … 수정된·바꾼·번역한 … 텍스트·문장·글 … 입니다(:)」 꼴. 끝이 「입니다」류이거나
/// 콜론이어야 한다 — 「회의록 정리 결과」 같은 제목 한 줄은 다시 쓴 글일 수 있다.
static EXPLANATION_KO: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:(?:다음은|아래는|여기)\s*)?.{0,30}?(?:수정|고친|고쳐|다시\s*쓴|다시\s*작성|바꾼|바꿔|번역|정리|변경|개선|다듬|요청하신)\S*\s*(?:텍스트|문장|글|내용|버전|결과|문단)(?:(?:입니다|이에요|예요)\s*[.:：!]?|\s*[:：])$",
    )
    .expect("valid regex")
});
/// 영어 설명문 첫 줄: 「(Sure!) Here is the rewritten text:」 꼴.
static EXPLANATION_EN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:(?:sure|certainly|of course|okay|ok|absolutely)[!,.]?\s*)?(?:here(?:'s|’s| is| are)|below is)\b.{0,60}?\b(?:rewritten|revised|edited|translated|updated|corrected|polished|improved|version|text)\b[^\n]{0,40}[:.!]?$",
    )
    .expect("valid regex")
});

/// 첫 줄(앞 빈 줄은 건너뛴다)이 설명문인가.
fn starts_with_explanation(text: &str) -> bool {
    let Some(first) = text.lines().map(str::trim).find(|l| !l.is_empty()) else {
        return false;
    };
    EXPLANATION_KO.is_match(first) || EXPLANATION_EN.is_match(first)
}

/// 결과에서 선택 텍스트에 그대로 있고 입력에는 없는 구절 중 가장 긴 것의 글자 수. [`COPIED_PHRASE_CHARS`] 보다
/// 짧으면 `None`. 공백 묶음은 한 칸으로 맞춰 비교한다(LLM 이 줄바꿈·띄어쓰기만 바꿔도 같은 구절이다).
///
/// 결과의 [`COPIED_PHRASE_CHARS`] 글자 창마다 선택 텍스트에 있고 입력에 없는지 보고, 그런 창이 이어진 길이를 잰다.
fn copied_phrase(input: &str, output: &str, selected: &str) -> Option<usize> {
    let n = COPIED_PHRASE_CHARS;
    let output: Vec<char> = squash_spaces(output).chars().collect();
    if output.len() < n {
        return None;
    }
    let windows = |text: &str| -> std::collections::HashSet<String> {
        let chars: Vec<char> = squash_spaces(text).chars().collect();
        chars.windows(n).map(|w| w.iter().collect()).collect()
    };
    let in_selection = windows(selected);
    if in_selection.is_empty() {
        return None;
    }
    let in_input = windows(input);
    let mut longest = 0;
    let mut run_start: Option<usize> = None;
    for (i, w) in output.windows(n).enumerate() {
        let window: String = w.iter().collect();
        if in_selection.contains(&window) && !in_input.contains(&window) {
            let start = *run_start.get_or_insert(i);
            longest = longest.max(i - start + n);
        } else {
            run_start = None;
        }
    }
    (longest >= n).then_some(longest)
}

fn squash_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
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

/// 입력에 나온 사전 용어. 소문자로 맞춰 겹치는 것을 한 번만 센다 — 대소문자만 고친 것은 잃은 것이 아니다.
///
/// 입력의 영어 단어는 세지 않는다(D-45). 이 앱의 입력에서 사전 밖 영어는 대개 STT 가 깨뜨린 것이고, 그것을
/// 바로잡는 것이 정리의 일이라 사라져도 잃은 것이 아니다.
fn terms(input: &str, vocabulary: &[String]) -> BTreeSet<String> {
    let lowered = input.to_lowercase();
    vocabulary
        .iter()
        .map(|term| term.trim().to_lowercase())
        .filter(|term| !term.is_empty() && lowered.contains(term.as_str()))
        .collect()
}

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}
