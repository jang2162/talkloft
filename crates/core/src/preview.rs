//! 미리보기 패널의 조각(floating-ui.md 「입력 방식」·「미리보기 패널」·「기록과 학습」, D-19·D-51).
//!
//! 정리된 텍스트를 문장 단위 조각으로 나누고, 조각마다 LLM 입력(사전 치환 후 텍스트)의 해당 부분을 「원문」으로 맞춰
//! 둔다. LLM 이 크게 바꾼 조각에는 표시를 붙인다. 패널에서 한 조작(고치기, 원문으로, 지우기, 전체 편집)은
//! [`PreviewDraft`] 가 쥐고, 입력할 텍스트와 수정 로그(`correction.edit_ops_json`)를 낸다.
//!
//! 조각 텍스트는 받아쓴 내용이라 [`Sensitive`] 로 다룬다(규칙 3). 조작 기록에는 조각 번호와 조작 종류만 남긴다.

use serde_json::json;
use talkloft_config::profiles::OutputMode as ProfileOutputMode;
use talkloft_store::OutputMode;

use crate::chain::{AttemptOutcome, FallbackReason, LlmOutput};
use crate::sensitive::Sensitive;
use crate::tone::{self, ToneLevel};
use crate::trace::Trace;

// 다시 정리·다시 말하기(D-61)가 발화 트레이스 밖에서 한 번 정리한다. 받아쓰기와 같은 길이다.
pub use crate::trace::{CleanedInput, clean_when_ready};

/// 이번 발화를 미리보기로 보낼지(floating-ui.md 「입력 방식」). `this_time` 은 녹음 중 `Tab`(이번 발화만 미리보기)이다.
///
/// `preview_on_change` 는 LLM 이 말투 등급을 바꿨거나(트레이스 `tone_shift` 가 있음) 정리가 폴백했을 때만 미리보기다.
/// 폴백은 체인이 `raw` 로 끝났거나 앞 칸이 실패·출력 검사에 걸려 뒤 칸이 받은 경우다. 체인이 비어 `raw` 로 끝난 것
/// (`fallback_no_provider`)은 LLM 을 쓰지 않는 설정이라 폴백으로 보지 않는다.
pub fn output_mode(mode: ProfileOutputMode, this_time: bool, trace: &Trace) -> OutputMode {
    let preview = this_time
        || match mode {
            ProfileOutputMode::Auto => false,
            ProfileOutputMode::Preview => true,
            ProfileOutputMode::PreviewOnChange => tone_changed(trace) || fell_back(trace),
        };
    if preview {
        OutputMode::Preview
    } else {
        OutputMode::Auto
    }
}

fn tone_changed(trace: &Trace) -> bool {
    trace.tone.as_ref().is_some_and(|t| t.shift.is_some())
}

fn fell_back(trace: &Trace) -> bool {
    let Some(llm) = &trace.llm else {
        return false;
    };
    let raw = matches!(
        &llm.output,
        LlmOutput::Raw { reason, .. } if *reason != FallbackReason::NoProviders
    );
    raw || llm
        .attempts
        .iter()
        .any(|a| matches!(a.outcome, AttemptOutcome::Failed(_)))
}

/// 조각이 크게 바뀌었다는 표시. 내용은 없다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SegmentMarks {
    /// 말투 등급이 바뀌었다(원문과 조각 모두 판단할 수 있을 때만).
    pub tone: bool,
    /// 종결 어미가 바뀌었다.
    pub ending: bool,
    /// 단어 차이가 크다([`WORD_CHANGE_RATIO`]).
    pub words: bool,
}

impl SegmentMarks {
    pub fn any(&self) -> bool {
        self.tone || self.ending || self.words
    }
}

/// 원문과 조각의 단어가 이 비율 이상 다르면 「단어 차이가 큰 조각」이다. 설계에 수치가 없어 정했다(판단 기록
/// 2026-11-02-preview-a). 단어가 하나뿐인 조각은 단어 하나만 바뀌어도 걸리므로 두 단어 이상일 때만 본다.
pub const WORD_CHANGE_RATIO: f64 = 0.5;

/// 정리된 텍스트의 문장 조각 하나.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    /// 조각 텍스트(앞뒤 공백 없음).
    pub text: Sensitive<String>,
    /// 이 조각에 맞춘 LLM 입력 부분. LLM 이 새로 쓴 조각이면 빌 수 있다.
    pub original: Sensitive<String>,
    pub marks: SegmentMarks,
    /// 다음 조각과의 사이(공백·줄바꿈). 마지막 조각은 빈 문자열.
    separator: String,
}

/// 정리된 텍스트(`output`)를 문장 조각으로 나누고 조각마다 LLM 입력(`input`)의 해당 부분을 맞춘다. 조각을 고치지 않고
/// 이으면 `output` 의 앞뒤 공백을 걷은 것과 같고, 모든 조각의 원문을 이으면 `input` 전체가 된다(공백 차이 밖).
///
/// 경계는 말투 분류와 같은 문장 끝(`tone::split_sentences`)이다. 문장부호뿐인 조각은 앞 조각에 붙인다.
pub fn segments(output: &str, input: &str) -> Vec<Segment> {
    let spans = sentence_spans(output);
    let starts: Vec<usize> = spans.iter().map(|(start, _)| *start).collect();
    let bounds = align_bounds(output, input, &starts);
    spans
        .iter()
        .enumerate()
        .map(|(i, &(start, end))| {
            let text = &output[start..end];
            let separator = spans
                .get(i + 1)
                .map(|&(next, _)| output[end..next].to_owned())
                .unwrap_or_default();
            let original = input[bounds[i]..bounds[i + 1]].trim();
            Segment {
                text: Sensitive::new(text.to_owned()),
                original: Sensitive::new(original.to_owned()),
                marks: marks(original, text),
                separator,
            }
        })
        .collect()
}

/// 앞뒤 공백을 걷은 문장 조각의 바이트 범위. 공백뿐인 조각은 버리고, 글자·숫자가 없는 조각은 앞 조각에 붙인다.
fn sentence_spans(text: &str) -> Vec<(usize, usize)> {
    let mut ends = tone::sentence_cuts(text);
    ends.push(text.len());
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut start = 0;
    for end in ends {
        let piece = &text[start..end];
        let lead = piece.len() - piece.trim_start().len();
        let trimmed = piece.trim();
        if !trimmed.is_empty() {
            let (s, e) = (start + lead, start + lead + trimmed.len());
            match spans.last_mut() {
                Some(last) if !trimmed.chars().any(char::is_alphanumeric) => last.1 = e,
                _ => spans.push((s, e)),
            }
        }
        start = end;
    }
    spans
}

/// 조각 수 + 1 개의 `input` 바이트 경계. 첫 값은 0, 끝 값은 `input.len()` 이고 줄지 않는다.
fn align_bounds(output: &str, input: &str, starts: &[usize]) -> Vec<usize> {
    let mut bounds = vec![0; starts.len() + 1];
    if let Some(last) = bounds.last_mut() {
        *last = input.len();
    }
    if starts.len() <= 1 {
        return bounds;
    }
    let out_chars = content_chars(output);
    let in_chars = content_chars(input);
    let pairs = if out_chars.len().saturating_mul(in_chars.len()) <= ALIGN_LIMIT {
        lcs_pairs(&out_chars, &in_chars)
    } else {
        Vec::new()
    };
    for (k, &start) in starts.iter().enumerate().skip(1) {
        let bound = if pairs.is_empty() {
            proportional(input, start, output.len())
        } else {
            // 이 조각 앞의 마지막 맞은 글자와 이 조각의 첫 맞은 글자 사이에서 끊는다.
            let before = pairs.iter().rev().find(|(o, _)| *o < start).map(|p| p.1);
            let after = pairs.iter().find(|(o, _)| *o >= start).map(|p| p.1);
            gap_bound(input, before, after)
        };
        bounds[k] = bound.clamp(bounds[k - 1], input.len());
    }
    bounds
}

/// 이보다 큰 글자 표(출력 × 입력 글자 수)는 정렬하지 않고 길이 비율로 나눈다. 수 분짜리 발화에서도 메모리를 몇 MB
/// 안으로 둔다.
const ALIGN_LIMIT: usize = 4_000_000;

/// 맞춰 볼 글자(글자·숫자, 소문자로)와 그 바이트 위치.
fn content_chars(text: &str) -> Vec<(usize, char)> {
    text.char_indices()
        .filter(|(_, c)| c.is_alphanumeric())
        .map(|(i, c)| (i, c.to_lowercase().next().unwrap_or(c)))
        .collect()
}

/// 최장 공통 부분열로 맞춘 (출력 바이트, 입력 바이트) 쌍. 출력 순서.
fn lcs_pairs(a: &[(usize, char)], b: &[(usize, char)]) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    // table[i][j] = a[i..] 와 b[j..] 의 공통 부분열 길이.
    let width = m + 1;
    let mut table = vec![0u32; (n + 1) * width];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i * width + j] = if a[i].1 == b[j].1 {
                table[(i + 1) * width + j + 1] + 1
            } else {
                table[(i + 1) * width + j].max(table[i * width + j + 1])
            };
        }
    }
    let mut pairs = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i].1 == b[j].1 {
            pairs.push((a[i].0, b[j].0));
            i += 1;
            j += 1;
        } else if table[(i + 1) * width + j] >= table[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pairs
}

/// 맞은 두 글자 사이(`before` 바로 뒤 ~ `after`)의 끊을 자리. 사이에 문장 끝이 있으면 거기, 없으면 `before` 가 든
/// 어절의 끝(다음 공백)에서 끊는다 — LLM 이 지운 군말("음")은 뒤 조각의 원문으로 간다.
fn gap_bound(input: &str, before: Option<usize>, after: Option<usize>) -> usize {
    let after = after.unwrap_or(input.len());
    let Some(before) = before else {
        return 0;
    };
    let from = before + input[before..].chars().next().map_or(0, char::len_utf8);
    if from >= after {
        return after;
    }
    if let Some(cut) = tone::sentence_cuts(input)
        .into_iter()
        .find(|&cut| cut >= from && cut <= after)
    {
        return cut;
    }
    input[from..after]
        .find(char::is_whitespace)
        .map_or(after, |i| from + i)
}

/// 정렬하지 않을 때: 출력에서의 비율로 입력 위치를 정하고 다음 공백까지 민다.
fn proportional(input: &str, start: usize, output_len: usize) -> usize {
    if output_len == 0 {
        return 0;
    }
    let mut at = ((start as f64 / output_len as f64) * input.len() as f64) as usize;
    at = at.min(input.len());
    while !input.is_char_boundary(at) {
        at += 1;
    }
    input[at..]
        .find(char::is_whitespace)
        .map_or(input.len(), |i| at + i)
}

fn marks(original: &str, text: &str) -> SegmentMarks {
    let compared = tone::compare(original, text);
    let tone = compared
        .shift
        .is_some_and(|s| s.from != ToneLevel::Unknown && s.to != ToneLevel::Unknown);
    SegmentMarks {
        tone,
        ending: compared.ending_changes > 0,
        words: words_changed(original, text),
    }
}

fn words_changed(original: &str, text: &str) -> bool {
    let words = |s: &str| -> Vec<String> {
        s.split_whitespace()
            .map(|w| {
                w.trim_matches(|c: char| !c.is_alphanumeric())
                    .to_lowercase()
            })
            .filter(|w| !w.is_empty())
            .collect()
    };
    let (a, b) = (words(original), words(text));
    let longest = a.len().max(b.len());
    if longest < 2 {
        return a.is_empty() != b.is_empty();
    }
    let mut rest = a;
    let matched = b
        .iter()
        .filter(|w| match rest.iter().position(|r| r == *w) {
            Some(i) => {
                rest.swap_remove(i);
                true
            }
            None => false,
        })
        .count();
    1.0 - matched as f64 / longest as f64 >= WORD_CHANGE_RATIO
}

/// 조각에 한 조작(`correction.edit_ops_json`, storage.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditOp {
    /// 직접 고쳤다.
    Edit,
    /// 원문(LLM 입력)으로 되돌렸다.
    Revert,
    /// 지웠다.
    Delete,
    /// 다시 말한 것으로 바꿨다(D-61).
    Respeak,
}

impl EditOp {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Edit => "edit",
            Self::Revert => "revert",
            Self::Delete => "delete",
            Self::Respeak => "respeak",
        }
    }
}

/// 패널에 보일 조각 하나의 지금 상태.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SegmentView {
    pub text: Sensitive<String>,
    pub original: Sensitive<String>,
    pub marks: SegmentMarks,
    /// 처음 텍스트와 달라졌으면 마지막 조작. 지운 조각은 [`EditOp::Delete`].
    pub op: Option<EditOp>,
}

/// 미리보기에서 고치는 중인 결과.
#[derive(Clone, Debug)]
pub struct PreviewDraft {
    initial: Vec<Segment>,
    current: Vec<Current>,
    /// 전체 편집(`⌘E`)으로 고친 텍스트. 있으면 조각 대신 이것이 결과다.
    whole: Option<Sensitive<String>>,
    input: Sensitive<String>,
}

#[derive(Clone, Debug)]
struct Current {
    text: Sensitive<String>,
    op: Option<EditOp>,
}

impl PreviewDraft {
    /// `output` 은 패널에 띄울 정리 결과, `input` 은 LLM 입력(사전 치환 후 텍스트)이다.
    pub fn new(output: &str, input: &str) -> Self {
        let initial = segments(output, input);
        let current = initial
            .iter()
            .map(|s| Current {
                text: s.text.clone(),
                op: None,
            })
            .collect();
        Self {
            initial,
            current,
            whole: None,
            input: Sensitive::new(input.to_owned()),
        }
    }

    /// 지금 조각들. 전체 편집 뒤에는 조각 하나(고친 전체, 원문은 LLM 입력 전체)다.
    pub fn segments(&self) -> Vec<SegmentView> {
        if let Some(whole) = &self.whole {
            return vec![SegmentView {
                text: whole.clone(),
                original: self.input.clone(),
                marks: SegmentMarks::default(),
                op: (whole.expose() != self.initial_text().expose()).then_some(EditOp::Edit),
            }];
        }
        self.initial
            .iter()
            .zip(&self.current)
            .map(|(s, c)| SegmentView {
                text: c.text.clone(),
                original: s.original.clone(),
                marks: s.marks,
                op: c.op,
            })
            .collect()
    }

    /// 조각 `index` 를 `text` 로 고친다. 비우면 지운 것이다. 조각이 없으면 `false`.
    pub fn edit(&mut self, index: usize, text: &str) -> bool {
        let text = text.trim();
        if self.whole.is_some() {
            if index != 0 {
                return false;
            }
            self.whole = Some(Sensitive::new(text.to_owned()));
            return true;
        }
        if text.is_empty() {
            return self.delete(index);
        }
        self.set(index, text, EditOp::Edit)
    }

    /// 조각 `index` 를 원문(LLM 입력의 해당 부분)으로 되돌린다. 지운 조각도 되살린다.
    pub fn revert(&mut self, index: usize) -> bool {
        if self.whole.is_some() {
            if index != 0 {
                return false;
            }
            self.whole = Some(self.input.clone());
            return true;
        }
        let Some(original) = self.initial.get(index).map(|s| s.original.expose().clone()) else {
            return false;
        };
        if original.is_empty() {
            return self.delete(index);
        }
        self.set(index, &original, EditOp::Revert)
    }

    /// 조각 `index` 를 다시 말한 결과 `text` 로 바꾼다(D-61). 전체 편집 뒤면 그 전체를 바꾼다. 비었으면 바꾸지 않는다
    /// (받아쓴 것이 없으면 조각은 그대로). 원문(`R` 의 대상)은 처음 LLM 입력의 그 부분 그대로다. 조각이 없거나
    /// 비었으면 `false`.
    pub fn respeak(&mut self, index: usize, text: &str) -> bool {
        let text = text.trim();
        if text.is_empty() {
            return false;
        }
        if self.whole.is_some() {
            if index != 0 {
                return false;
            }
            self.whole = Some(Sensitive::new(text.to_owned()));
            return true;
        }
        self.set(index, text, EditOp::Respeak)
    }

    /// LLM 입력(사전 치환 후 텍스트). 다시 정리의 입력이다.
    pub fn input(&self) -> &Sensitive<String> {
        &self.input
    }

    pub fn delete(&mut self, index: usize) -> bool {
        if self.whole.is_some() {
            if index != 0 {
                return false;
            }
            self.whole = Some(Sensitive::default());
            return true;
        }
        let Some(current) = self.current.get_mut(index) else {
            return false;
        };
        current.text = Sensitive::default();
        current.op = Some(EditOp::Delete);
        true
    }

    /// 전체 편집을 했다.
    pub fn is_whole(&self) -> bool {
        self.whole.is_some()
    }

    /// 전체 편집. 이 뒤로는 조각 대신 고친 전체 하나를 다룬다.
    pub fn edit_all(&mut self, text: &str) {
        self.whole = Some(Sensitive::new(text.trim().to_owned()));
    }

    fn set(&mut self, index: usize, text: &str, op: EditOp) -> bool {
        let Some((initial, current)) = self.initial.get(index).zip(self.current.get_mut(index))
        else {
            return false;
        };
        current.op = (text != initial.text.expose().as_str()).then_some(op);
        current.text = Sensitive::new(text.to_owned());
        true
    }

    /// 입력할 텍스트. 남은 조각을 원래 사이 공백으로 잇는다.
    pub fn text(&self) -> Sensitive<String> {
        if let Some(whole) = &self.whole {
            return whole.clone();
        }
        join(
            self.current.iter().map(|c| c.text.expose().as_str()),
            &self.initial,
        )
    }

    /// 처음 띄운 결과(조각을 고치지 않고 이은 것).
    pub fn initial_text(&self) -> Sensitive<String> {
        join(
            self.initial.iter().map(|s| s.text.expose().as_str()),
            &self.initial,
        )
    }

    /// 바꾼 조각 수(`utterance.preview_edit_count`). 전체 편집으로 결과가 달라졌으면 처음 조각 수 모두다.
    pub fn edit_count(&self) -> u32 {
        let count = if self.whole.is_some() {
            if self.changed() {
                self.initial.len()
            } else {
                0
            }
        } else {
            self.current.iter().filter(|c| c.op.is_some()).count()
        };
        u32::try_from(count).unwrap_or(u32::MAX)
    }

    /// 결과가 처음 띄운 것과 다르다.
    pub fn changed(&self) -> bool {
        self.text().expose() != self.initial_text().expose()
    }

    /// `correction.edit_ops_json`: 조각마다 마지막 조작 `[{segment, op}]`. 전체 편집이면 `[{op: "edit_all"}]`. 내용은 없다.
    pub fn ops_json(&self) -> String {
        let ops: Vec<serde_json::Value> = if self.whole.is_some() {
            vec![json!({ "op": "edit_all", "segments": self.initial.len() })]
        } else {
            self.current
                .iter()
                .enumerate()
                .filter_map(|(i, c)| c.op.map(|op| json!({ "segment": i, "op": op.as_str() })))
                .collect()
        };
        serde_json::Value::Array(ops).to_string()
    }
}

/// 조각을 처음 사이 공백으로 잇는다. 빈 조각(지운 것)은 사이 공백째 뺀다.
fn join<'a>(texts: impl Iterator<Item = &'a str>, initial: &[Segment]) -> Sensitive<String> {
    let mut out = String::new();
    let mut pending = "";
    for (text, segment) in texts.zip(initial) {
        if text.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push_str(if pending.is_empty() { " " } else { pending });
        }
        out.push_str(text);
        pending = &segment.separator;
    }
    Sensitive::new(out)
}

#[cfg(test)]
mod tests;
