//! 사전 치환 (config.md 「dictionary.yaml」). STT 원문에 적용한다.

use regex::Regex;
use talkloft_config::Dictionary;
use talkloft_config::packs::SuffixMethod;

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
    /// 한국어 조사 방식(`ko_particles`)으로 [`Replacer::with_suffixes`] 한다.
    pub fn new(dictionary: &Dictionary) -> Self {
        Self::with_suffixes(dictionary, SuffixMethod::KoParticles)
    }

    /// 언어 팩이 고른 붙는 꼴 방식(`text.suffixes`, D-76)으로 컴파일한다. `none` 이면 규칙의 `particles` 를 보지 않고
    /// 뒤가 늘 단어 경계여야 한다. 정규식 컴파일에 실패한 규칙과 빈 `match` 는 건너뛰고 경고한다(config 검증도 같은
    /// 경고를 낸다).
    /// 그 발화의 받아쓰기 언어(D-76)로 만든다: 합친 사전(사용자 + 팩)과 주 언어 팩의 붙는 꼴 방식.
    pub fn for_language(language: &talkloft_config::ResolvedLanguage) -> Self {
        Self::with_suffixes(&language.dictionary, language.layer.suffixes)
    }

    pub fn with_suffixes(dictionary: &Dictionary, suffixes: SuffixMethod) -> Self {
        let ko_particles = suffixes == SuffixMethod::KoParticles;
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
                    particles: ko_particles && r.particles,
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

/// 앞은 단어 경계, 뒤는 단어 경계 또는(`particles` 면) 조사·복수 접미사 `들`·`하다` 활용형으로 된 나머지와 단어 경계.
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

/// 복수 접미사 `들`(결정 11). 조사와 같이 이어 붙인다("노드들을").
const PLURAL_SUFFIX: &[&str] = &["들"];

/// `하다` 활용형의 어간(결정 11). 어간 뒤에는 `VERB_ENDINGS` 의 꼴만 온다. 어간을 조사 목록과 따로 두는 것은
/// 어간 뒤에 조사(「인」 등)가 오지 않게 하려는 것이다 — 조사를 열면 「할인」이 활용형으로 읽힌다. 그 대가로
/// 「활용형 + 조사」 연결은 받지 않고, 활용형 뒤에 흔히 오는 꼴(「라」「잖아」「대로」)만 어미 목록에 따로 둔다.
/// 「했」「한」처럼 한 글자 어간도 여기 둔다. 뒤를 열어 두면 아무 음절이나 붙는다. 그래서 「였」을 뒤 어미까지
/// 꼴째로 둔 것과 같은 원칙으로, 뒤는 닫힌 목록으로 제한한다.
const VERB_STEMS: &[&str] = &["하", "해", "했", "할", "한", "합", "하시", "하셨"];

/// 어간 「해」 뒤에 오는 보조 용언(주다·보다·놓다·두다·버리다·드리다)의 어간 꼴. 뒤는 `VERB_ENDINGS` 를 쓴다.
/// 보조 용언 음절을 어미 목록에 넣지 않는 것은 그러면 모든 어간·어미 뒤에 붙어(「하줘」「했보」) 아무 데서나
/// 맞기 때문이다. 보조 용언은 「-아/어」 연결 뒤에만 오므로 어간 「해」 뒤로 자리를 묶는다.
const AUXILIARY_STEMS: &[&str] = &[
    "주", "줘", "줬", "줄", "준", "줍", "보", "봐", "봤", "볼", "본", "봅", "놓", "놔", "놨", "두",
    "둬", "뒀", "둘", "둔", "버리", "버려", "버렸", "버릴", "버린", "드리", "드려", "드렸", "드릴",
    "드린", "드립",
];

/// 어간 뒤에 오는 어미 꼴(결정 11). 세 개까지 이어 붙인다("했지만" = 지 + 만). 목록에 없는 꼴은 다른
/// 낱말로 본다 — 「할인」「하늘」「해변」「해시」가 여기서 막힌다. 「인」은 조사 목록에만 있어서 어간 뒤에는
/// 오지 않는다. 「나」는 어간 「하」 뒤에서만 막는다(`is_verb_form`). 「했나」는 살린다.
const VERB_ENDINGS: &[&str] = &[
    "는데",
    "는",
    "은",
    "을",
    "게",
    "기",
    "기를",
    "기로",
    "기가",
    "기에",
    "려고",
    "려면",
    "던",
    "자마자",
    "지",
    "만",
    "면",
    "으면",
    "니",
    "으니",
    "며",
    "고",
    "도",
    "다",
    "다가",
    "다고",
    "데",
    "시다",
    "시고",
    "까",
    "래",
    "나",
    "냐",
    "네",
    "대",
    "죠",
    "야",
    "야지",
    "야겠다",
    "겠",
    "었",
    "았",
    "어",
    "어요",
    "습니다",
    "습니까",
    "니다",
    "세요",
    "서",
    "요",
    "자",
    "라",
    "잖아",
    "대로",
    "거",
    "예요",
];

fn is_particles(tail: &str) -> bool {
    fn go(rest: &str, depth: usize) -> bool {
        if rest.is_empty() {
            return true;
        }
        depth < 3
            && PARTICLES
                .iter()
                .chain(PLURAL_SUFFIX)
                .any(|p| rest.strip_prefix(p).is_some_and(|r| go(r, depth + 1)))
    }
    go(tail, 0) || is_verb_form(tail)
}

/// 어간 + 어미 꼴인지 본다. 어간은 `VERB_STEMS` 중 하나이고, 뒤는 `VERB_ENDINGS` 를 세 개까지 이어 붙인 꼴이다.
/// 어간이 「해」면 그 사이에 보조 용언 어간(`AUXILIARY_STEMS`) 하나가 올 수 있다.
fn is_verb_form(tail: &str) -> bool {
    fn ending(rest: &str, depth: usize) -> bool {
        if rest.is_empty() {
            return true;
        }
        depth < 3
            && VERB_ENDINGS
                .iter()
                .any(|e| rest.strip_prefix(e).is_some_and(|r| ending(r, depth + 1)))
    }
    VERB_STEMS.iter().any(|stem| {
        tail.strip_prefix(stem).is_some_and(|rest| {
            // 「하」 단독은 활용형이 아니다. 「하」 뒤의 「나」는 「하나」 같은 낱말이므로 어미로 보지 않는다.
            let bare_ha = *stem == "하";
            if bare_ha && (rest.is_empty() || rest.starts_with('나')) {
                return false;
            }
            ending(rest, 0)
                || (*stem == "해"
                    && AUXILIARY_STEMS
                        .iter()
                        .any(|aux| rest.strip_prefix(aux).is_some_and(|r| ending(r, 0))))
        })
    })
}

#[cfg(test)]
mod tests;

/// 팩의 `tests.replacements` 한 줄이 기대와 다르게 나온 것(`talkloft packs test`, D-76 「기여 검증」).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackTestFailure {
    /// `tests.replacements` 안의 자리(0부터).
    pub index: usize,
    pub got: String,
}

/// 팩의 치환 시험을 LLM 없이 돌린다: 시험마다 고른 혼용 칸으로 언어 층을 만들고, 그 팩 사전(사용자 사전 없음)과 팩의 붙는
/// 꼴 방식으로 치환한다. 시험의 `mixed` 는 로더가 팩에 있는지 봤다.
pub fn run_pack_tests(pack: &talkloft_config::packs::LanguagePack) -> Vec<PackTestFailure> {
    pack.tests
        .replacements
        .iter()
        .enumerate()
        .filter_map(|(index, case)| {
            let got = match pack.layer(&case.mixed) {
                Ok(layer) => Replacer::with_suffixes(&layer.dictionary, layer.suffixes)
                    .apply(&Sensitive::from(case.input.as_str()))
                    .text
                    .expose()
                    .clone(),
                Err(error) => format!("<{error}>"),
            };
            (got != case.expect).then_some(PackTestFailure { index, got })
        })
        .collect()
}
