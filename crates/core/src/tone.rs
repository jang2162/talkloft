//! 말투 등급 분류와 말투 변화 감지 (playground.md 「말투 변화 감지」, D-17).
//!
//! 문장 끝의 종결 어미만 보는 규칙 기반 근사치다. 트레이스의 `tone_shift`·`ending_changes` 와
//! 평가(D-14)의 말투 등급 유지율·종결 어미 유지율이 같은 함수를 쓴다.

use std::fmt;

use crate::sensitive::Sensitive;

/// 문장 하나의 말투 등급.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ToneLevel {
    /// 합쇼체: -습니다, -습니까, -십시오.
    Hapsyo,
    /// 해요체: -요, -죠.
    Haeyo,
    /// 해체(반말): -어/-아/-지/-거든/-다 등.
    Hae,
    /// 판단 불가: 영어·숫자로 끝나거나 명사로 끝난 문장.
    Unknown,
}

impl ToneLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Hapsyo => "hapsyo",
            Self::Haeyo => "haeyo",
            Self::Hae => "hae",
            Self::Unknown => "unknown",
        }
    }
}

impl fmt::Display for ToneLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 문장 하나의 분류 결과. 문장 본문은 들고 있지 않는다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentenceTone {
    pub level: ToneLevel,
    /// 종결 어미(예: `"거든요"`). 등급이 `Unknown` 이면 `None`. 아는 어미 목록에 없으면 문장의 끝
    /// 음절 그대로라 받아쓴 내용이다 — 그래서 보호한다(규칙 3).
    pub ending: Option<Sensitive<String>>,
}

/// 문장 끝 문장부호와 줄바꿈으로 나눈 뒤 문장마다 분류한다.
pub fn analyze(text: &str) -> Vec<SentenceTone> {
    split_sentences(text)
        .into_iter()
        .map(classify_sentence)
        .collect()
}

/// `.?!…` 와 줄바꿈 뒤에서 나눈다. `.?!…` 는 뒤가 공백·끝·닫는 따옴표일 때만 끊는다(`3.5` 를 나누지 않게). 내용 글자가 없는 조각은 버린다.
pub fn split_sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    for end in sentence_cuts(text) {
        push_sentence(&mut out, &text[start..end]);
        start = end;
    }
    push_sentence(&mut out, &text[start..]);
    out
}

/// [`split_sentences`] 가 끊는 바이트 위치(조각의 끝). 미리보기 조각 나누기([`crate::preview`])가 같은 경계를 쓴다.
pub(crate) fn sentence_cuts(text: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let cut = if c == '\n' {
            Some(i + c.len_utf8())
        } else if is_terminator(c) {
            let mut end = i + c.len_utf8();
            while let Some(&(j, next)) = chars.peek() {
                if is_terminator(next) || is_closing(next) {
                    end = j + next.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            let at_boundary = text[end..].chars().next().is_none_or(char::is_whitespace);
            at_boundary.then_some(end)
        } else {
            None
        };
        if let Some(end) = cut {
            out.push(end);
        }
    }
    out
}

fn push_sentence<'a>(out: &mut Vec<&'a str>, piece: &'a str) {
    let piece = piece.trim();
    if piece.chars().any(char::is_alphanumeric) {
        out.push(piece);
    }
}

fn is_terminator(c: char) -> bool {
    matches!(c, '.' | '?' | '!' | '…' | '。')
}

fn is_closing(c: char) -> bool {
    matches!(c, '"' | '\'' | '”' | '’' | ')' | ']' | '」' | '』')
}

pub fn classify_sentence(sentence: &str) -> SentenceTone {
    let unknown = SentenceTone {
        level: ToneLevel::Unknown,
        ending: None,
    };
    let Some(word) = last_word(sentence) else {
        return unknown;
    };
    // 끝에서부터 이어진 한글 음절만 본다. 마지막 글자가 음절이 아니면(영어·숫자) 판단하지 않는다.
    let syllables: Vec<char> = {
        let mut v: Vec<char> = word
            .chars()
            .rev()
            .take_while(|&c| syllable(c).is_some())
            .collect();
        v.reverse();
        v
    };
    let Some(&last) = syllables.last() else {
        return unknown;
    };
    let level = if is_hapsyo(&syllables) {
        ToneLevel::Hapsyo
    } else if matches!(last, '요' | '죠') {
        ToneLevel::Haeyo
    } else if is_hae(last) {
        ToneLevel::Hae
    } else {
        return unknown;
    };
    SentenceTone {
        level,
        ending: Some(Sensitive::new(ending_of(&syllables, level))),
    }
}

/// 문장의 마지막 어절. 끝의 문장부호·기호와, 자모만으로 된 어절("ㅋㅋ")은 건너뛴다.
fn last_word(sentence: &str) -> Option<&str> {
    sentence.split_whitespace().rev().find_map(|w| {
        let w = w.trim_matches(|c: char| !(syllable(c).is_some() || c.is_ascii_alphanumeric()));
        let has_content = w
            .chars()
            .any(|c| syllable(c).is_some() || c.is_ascii_alphanumeric());
        has_content.then_some(w)
    })
}

/// 한글 음절이면 (중성 번호, 종성 번호).
fn syllable(c: char) -> Option<(u32, u32)> {
    let code = (c as u32).checked_sub(0xAC00)?;
    (code < 11172).then_some(((code / 28) % 21, code % 28))
}

const JONG_BIEUP: u32 = 17;

/// -ㅂ니다/-습니다, -ㅂ니까/-습니까, -ㅂ시다, -(십)시오.
fn is_hapsyo(s: &[char]) -> bool {
    let n = s.len();
    if n >= 2 && s[n - 2] == '시' && s[n - 1] == '오' {
        return true;
    }
    n >= 3
        && matches!(
            (s[n - 2], s[n - 1]),
            ('니', '다') | ('니', '까') | ('시', '다')
        )
        && syllable(s[n - 3]).is_some_and(|(_, jong)| jong == JONG_BIEUP)
}

/// 해체 끝 음절. 받침 없이 ㅓ·ㅕ·ㅐ·ㅘ·ㅝ·ㅙ 로 끝나는 축약형("해", "봐", "줘", "켜")도 해체로 본다.
/// 같은 모양의 명사("사과")도 해체로 읽히는 근사치다.
fn is_hae(last: char) -> bool {
    const FINALS: &str = "어아여지야냐니네군다자까게래대고라걸데든거나마렴랴";
    if FINALS.contains(last) {
        return true;
    }
    // 중성 번호: ㅐ 1, ㅓ 4, ㅕ 6, ㅘ 9, ㅙ 10, ㅝ 14
    syllable(last).is_some_and(|(jung, jong)| jong == 0 && matches!(jung, 1 | 4 | 6 | 9 | 10 | 14))
}

/// 종결 어미로 비교할 꼬리. 아는 어미가 있으면 그것, 없으면 해요체는 끝 두 음절, 나머지는 끝 음절.
const ENDINGS: &[&str] = &[
    "더라고요",
    "더라구요",
    "습니다",
    "습니까",
    "십시오",
    "거든요",
    "잖아요",
    "는데요",
    "더라고",
    "니다",
    "니까",
    "시다",
    "시오",
    "네요",
    "군요",
    "지요",
    "세요",
    "에요",
    "예요",
    "어요",
    "아요",
    "여요",
    "해요",
    "래요",
    "대요",
    "까요",
    "게요",
    "거든",
    "잖아",
    "더라",
    "는데",
    "은데",
    "던데",
];

fn ending_of(syllables: &[char], level: ToneLevel) -> String {
    let word: String = syllables.iter().collect();
    if let Some(known) = ENDINGS.iter().find(|e| word.ends_with(*e)) {
        return (*known).to_owned();
    }
    let take = if level == ToneLevel::Haeyo { 2 } else { 1 };
    syllables[syllables.len().saturating_sub(take)..]
        .iter()
        .collect()
}

/// 입력(LLM 입력)과 결과(최종 텍스트)의 비교.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToneComparison {
    pub input: Vec<SentenceTone>,
    pub output: Vec<SentenceTone>,
    /// 등급 분포가 다를 때만 있다. `utterance.tone_shift`.
    pub shift: Option<ToneShift>,
    /// 종결 어미가 바뀐 문장 수. `utterance.ending_changes`.
    pub ending_changes: u32,
}

/// `haeyo→hapsyo` 처럼 쓰는 등급 변화.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToneShift {
    pub from: ToneLevel,
    pub to: ToneLevel,
}

impl fmt::Display for ToneShift {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}→{}", self.from, self.to)
    }
}

impl ToneComparison {
    /// 순서대로 짝지은 문장 중 등급이 같은 수와 짝지은 수 `(같음, 짝)`. 짝은 짧은 쪽 문장 수까지다.
    pub fn level_matches(&self) -> (usize, usize) {
        let pairs = self.input.len().min(self.output.len());
        let same = self
            .input
            .iter()
            .zip(&self.output)
            .filter(|(a, b)| a.level == b.level)
            .count();
        (same, pairs)
    }
}

pub fn compare(input: &str, output: &str) -> ToneComparison {
    let input = analyze(input);
    let output = analyze(output);
    let shift = shift(&input, &output);
    let ending_changes = ending_changes(&input, &output);
    ToneComparison {
        input,
        output,
        shift,
        ending_changes,
    }
}

const KNOWN: [ToneLevel; 3] = [ToneLevel::Hapsyo, ToneLevel::Haeyo, ToneLevel::Hae];

fn counts(tones: &[SentenceTone]) -> [i64; 3] {
    KNOWN.map(|level| tones.iter().filter(|t| t.level == level).count() as i64)
}

/// 판단 가능한 문장들의 등급 비율을 비교한다. 개수가 아니라 비율인 것은 LLM 이 문장을 나누거나
/// 합쳐도(문장부호 없는 STT 원문 → 문장 둘) 말투가 그대로면 변화로 보지 않기 위해서다.
/// 비율이 다르면 가장 많이 줄어든 등급 → 가장 많이 늘어난 등급으로 적는다.
fn shift(input: &[SentenceTone], output: &[SentenceTone]) -> Option<ToneShift> {
    let (a, b) = (counts(input), counts(output));
    let (ta, tb): (i64, i64) = (a.iter().sum(), b.iter().sum());
    match (ta, tb) {
        (0, 0) => return None,
        (0, _) => {
            return Some(ToneShift {
                from: ToneLevel::Unknown,
                to: dominant(&b),
            });
        }
        (_, 0) => {
            return Some(ToneShift {
                from: dominant(&a),
                to: ToneLevel::Unknown,
            });
        }
        _ => {}
    }
    // a_i/ta 와 b_i/tb 를 정수로 비교한다.
    let delta: Vec<i64> = (0..3).map(|i| b[i] * ta - a[i] * tb).collect();
    if delta.iter().all(|&d| d == 0) {
        return None;
    }
    let from = (0..3).min_by_key(|&i| delta[i]).map(|i| KNOWN[i])?;
    let to = (0..3).max_by_key(|&i| delta[i]).map(|i| KNOWN[i])?;
    Some(ToneShift { from, to })
}

fn dominant(counts: &[i64; 3]) -> ToneLevel {
    (0..3)
        .max_by_key(|&i| (counts[i], std::cmp::Reverse(i)))
        .map_or(ToneLevel::Unknown, |i| KNOWN[i])
}

/// 양쪽 어미 묶음에서 짝이 없는 어미 수 중 작은 쪽. 문장이 나뉘거나 빠진 것만으로는 세지 않고,
/// 한 어미가 다른 어미로 바뀐 것("~거든요" → "~어요")만 센다.
fn ending_str(t: &SentenceTone) -> Option<&str> {
    t.ending.as_ref().map(|e| e.expose().as_str())
}

fn ending_changes(input: &[SentenceTone], output: &[SentenceTone]) -> u32 {
    let mut rest: Vec<&str> = input.iter().filter_map(ending_str).collect();
    let mut unmatched_out = 0u32;
    for ending in output.iter().filter_map(ending_str) {
        match rest.iter().position(|e| *e == ending) {
            Some(i) => {
                rest.swap_remove(i);
            }
            None => unmatched_out += 1,
        }
    }
    unmatched_out.min(rest.len() as u32)
}

#[cfg(test)]
mod tests;
