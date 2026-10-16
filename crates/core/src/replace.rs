//! 사전 치환 (config.md 「dictionary.yaml」). STT 원문에 적용한다.

use regex::Regex;
use talkloft_config::Dictionary;

use crate::sensitive::Sensitive;

/// `dictionary.yaml` 의 `replacements` 를 컴파일한 것. 설정을 다시 읽을 때 새로 만든다.
#[derive(Clone, Debug, Default)]
pub struct Replacer {
    rules: Vec<Rule>,
    skipped: Vec<usize>,
}

#[derive(Clone, Debug)]
struct Rule {
    /// 설정의 `match` 문자열(자연 키). 트레이스에 그대로 남긴다.
    key: String,
    to: String,
    particles: bool,
    matcher: Matcher,
}

#[derive(Clone, Debug)]
enum Matcher {
    Literal(String),
    Regex(Regex),
}

/// 치환 결과.
#[derive(Clone, Debug)]
pub struct Replaced {
    pub text: Sensitive<String>,
    /// 적용된 규칙. 입력 텍스트 안의 위치 순이다.
    pub hits: Vec<DictionaryHit>,
}

/// 적용된 규칙 하나 (`dictionary_hits_json`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DictionaryHit {
    /// 규칙의 `match`.
    pub rule: String,
    pub to: String,
    /// 입력 텍스트에서 바뀐 범위. 글자(char) 단위, 끝은 포함하지 않는다. 뒤에 살린 조사는 범위 밖이다.
    pub start: usize,
    pub end: usize,
    /// 실제로 바뀐 원문. 정규식 규칙이면 `rule` 과 다르다.
    pub matched: Sensitive<String>,
}

impl Replacer {
    /// 정규식 컴파일에 실패한 규칙과 빈 `match` 는 건너뛰고 경고한다(config 검증도 같은 경고를 낸다).
    pub fn new(dictionary: &Dictionary) -> Self {
        let mut rules = Vec::with_capacity(dictionary.replacements.len());
        let mut skipped = Vec::new();
        for (index, r) in dictionary.replacements.iter().enumerate() {
            let matcher = if r.pattern.is_empty() {
                None
            } else if r.regex {
                Regex::new(&r.pattern).ok().map(Matcher::Regex)
            } else {
                Some(Matcher::Literal(r.pattern.clone()))
            };
            match matcher {
                Some(matcher) => rules.push(Rule {
                    key: r.pattern.clone(),
                    to: r.to.clone(),
                    particles: r.particles,
                    matcher,
                }),
                None => {
                    // 규칙 내용 대신 위치만 남긴다. 사람이 고칠 곳은 키 경로로 충분하다.
                    tracing::warn!(rule = index, "dictionary replacement skipped");
                    skipped.push(index);
                }
            }
        }
        // 긴 `match` 부터 자리를 잡는다. 정규식은 패턴 문자열 길이로 잰다. 같으면 파일 순서.
        rules.sort_by_key(|r| std::cmp::Reverse(r.key.chars().count()));
        Self { rules, skipped }
    }

    /// 건너뛴 규칙의 `replacements` 안 번호.
    pub fn skipped(&self) -> &[usize] {
        &self.skipped
    }

    /// 한 번에 치환한다. 긴 규칙이 먼저 자리를 잡고, 이미 잡힌 자리와 겹치는 짧은 규칙은 버린다.
    /// 규칙을 차례로 덮어 적용하지 않는 것은 앞 규칙의 결과(`to`)를 뒤 규칙이 다시 바꾸지 않게 하려는 것이다.
    pub fn apply(&self, input: &Sensitive<String>) -> Replaced {
        let text = input.expose().as_str();
        // (시작 바이트, 끝 바이트, 규칙 번호)
        let mut taken: Vec<(usize, usize, usize)> = Vec::new();
        for (i, rule) in self.rules.iter().enumerate() {
            let candidates: Vec<(usize, usize)> = match &rule.matcher {
                Matcher::Literal(p) => text
                    .match_indices(p.as_str())
                    .map(|(s, m)| (s, s + m.len()))
                    .collect(),
                Matcher::Regex(re) => re.find_iter(text).map(|m| (m.start(), m.end())).collect(),
            };
            for (start, end) in candidates {
                if start == end || !fits_boundaries(text, start, end, rule.particles) {
                    continue;
                }
                if taken.iter().any(|&(s, e, _)| start < e && s < end) {
                    continue;
                }
                taken.push((start, end, i));
            }
        }
        taken.sort_unstable_by_key(|&(start, ..)| start);

        let mut out = String::with_capacity(text.len());
        let mut hits = Vec::with_capacity(taken.len());
        let mut cursor = 0;
        for (start, end, i) in taken {
            let rule = &self.rules[i];
            out.push_str(&text[cursor..start]);
            out.push_str(&rule.to);
            let char_start = text[..start].chars().count();
            hits.push(DictionaryHit {
                rule: rule.key.clone(),
                to: rule.to.clone(),
                start: char_start,
                end: char_start + text[start..end].chars().count(),
                matched: Sensitive::from(&text[start..end]),
            });
            cursor = end;
        }
        out.push_str(&text[cursor..]);
        Replaced {
            text: Sensitive::new(out),
            hits,
        }
    }
}

/// 앞은 단어 경계, 뒤는 단어 경계 또는(`particles` 면) 조사만으로 된 나머지와 단어 경계.
fn fits_boundaries(text: &str, start: usize, end: usize, particles: bool) -> bool {
    if text[..start].chars().next_back().is_some_and(is_word_char) {
        return false;
    }
    let rest = &text[end..];
    let word_len = rest.find(|c: char| !is_word_char(c)).unwrap_or(rest.len());
    let tail = &rest[..word_len];
    tail.is_empty() || (particles && is_particles(tail))
}

/// 한글 음절·로마자·숫자는 단어 글자다. 공백과 문장부호가 경계가 된다.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// 용어 뒤에 붙는 조사와 서술격 조사 활용형. 이것들을 최대 세 개까지 이어 붙인 꼴만 조사로 본다
/// ("에서는", "까지도"). 목록에 없는 것이 붙으면 다른 단어로 보고 치환하지 않는다 — 놓치는 쪽이
/// "리액트네이티브" 같은 합성어를 잘못 바꾸는 쪽보다 덜 해롭다. 과거형 「였」·「이었」은 뒤 어미까지
/// 꼴째로 둔다(「였」만 두면 뒤에 아무 음절이나 붙어도 조사로 읽힌다).
const PARTICLES: &[&str] = &[
    "였습니다",
    "입니다",
    "이에요",
    "예요",
    "이야",
    "이고",
    "이며",
    "이면",
    "이라",
    "이란",
    "인데",
    "이다",
    "이라고",
    "이라는",
    "라고",
    "라는",
    "에서",
    "에게",
    "께서",
    "한테",
    "까지",
    "부터",
    "보다",
    "처럼",
    "만큼",
    "마저",
    "조차",
    "하고",
    "으로",
    "로서",
    "로써",
    "으로서",
    "으로써",
    "에선",
    "에는",
    "이나",
    "이랑",
    "이든",
    "은",
    "는",
    "이",
    "가",
    "을",
    "를",
    "의",
    "에",
    "께",
    "로",
    "와",
    "과",
    "랑",
    "도",
    "만",
    "나",
    "야",
    "요",
    "고",
    "며",
    "면",
    "라",
    "란",
    "인",
    "든",
    "엔",
    "다",
    "한테서",
    "에게서",
    "마다",
    "밖에",
    "대로",
    "같이",
    "뿐",
    "씩",
    "쯤",
    "이죠",
    "죠",
    "이지",
    "지",
    "이잖아",
    "잖아",
    "였어요",
    "였는데",
    "였던",
    "였어",
    "였다",
    "였고",
    "였지",
    "였죠",
    "이었습니다",
    "이었어요",
    "이었는데",
    "이었던",
    "이었어",
    "이었다",
    "이었고",
    "이었지",
    "이었죠",
];

/// 복수 접미사 `들`과 `하다` 활용형(결정 11). 조사와 같이 최대 세 개까지 이어 붙인 꼴만 본다.
/// 접두 일치(「하」로 시작하면 모두)로 잡지 않고 목록으로 둔다. 접두 일치는 「하나」「하늘」「하우스」를
/// 용어 뒤에서 잡는다. 「하」 한 글자는 목록에 넣지 않는다. 「하나」가 「하」+「나」로 읽히기 때문이다.
/// 「할인」「할아버지」처럼 짧은 활용형과 조사가 우연히 맞는 꼴은 목록으로 막지 못한다. 평가 세트로 본다.
const PLURAL_AND_VERB_FORMS: &[&str] = &[
    "들",
    "하다",
    "해",
    "해요",
    "해서",
    "해도",
    "해야",
    "했",
    "했어",
    "했어요",
    "했다",
    "했고",
    "했지",
    "했던",
    "했습니다",
    "하는",
    "하는데",
    "하면",
    "하니",
    "하지",
    "하며",
    "하자",
    "할",
    "할게",
    "한",
    "한다",
    "합니다",
    "하세요",
];

fn is_particles(tail: &str) -> bool {
    fn go(rest: &str, depth: usize) -> bool {
        if rest.is_empty() {
            return true;
        }
        depth < 3
            && PARTICLES
                .iter()
                .chain(PLURAL_AND_VERB_FORMS)
                .any(|p| rest.strip_prefix(p).is_some_and(|r| go(r, depth + 1)))
    }
    go(tail, 0)
}

#[cfg(test)]
mod tests;
