//! 선택 텍스트의 정책 (selection-context.md, D-20). OS 를 모른다 — 읽기는 platform, 흐름은 데스크톱 앱이 한다.
//!
//! 맥락 방식(이 크레이트의 정리 프롬프트 `<SELECTED_TEXT>`)과 명령 방식이 함께 쓰는 부품이다: 제외 앱 판정
//! ([`excluded`]), 길이 제한([`SelectionContext::new`]·[`exceeds`]), STT 용어 뽑기([`context_terms`]), 기록 열
//! ([`SelectionContext::record`]). 선택 텍스트는 [`Sensitive`] 로만 다루고 로그에 남기지 않는다(규칙 3).

use std::collections::HashSet;

use sha2::{Digest, Sha256};
use talkloft_config::{AppSet, Platform};
use talkloft_store::SelectionSource;

use crate::sensitive::Sensitive;

/// 맥락 방식에서 가운데를 줄였을 때 그 자리에 넣는 표시. [`truncate_middle`] 의 길이에 들어간다.
pub const TRUNCATION_MARK: &str = "\n…\n";

/// STT 용어 목록 앞에 더하는 선택 텍스트 용어의 최대 개수. 용어 목록은 제공자가 길이 때문에 앞의 일부만 싣기도
/// 하므로(D-55) 사전 용어를 밀어내지 않게 줄인다.
pub const MAX_CONTEXT_TERMS: usize = 20;

/// 선택 텍스트를 읽지 않을 앱인지(「선택 텍스트 읽기」의 제외 앱). 전역 목록(`context.exclude_apps`)과 프로필 목록을
/// 함께 본다. 앱을 모르면(`None`) 제외하지 않는다 — 비밀번호 칸·Secure Input 검사는 따로 한다.
///
/// macOS 는 번들 ID 를 그대로, Windows 는 실행 파일 이름을 대소문자 없이 비교한다(Windows 파일 이름은 대소문자를
/// 가리지 않는다). Android 의 제외 목록(`context.exclude_apps.android_package`)은 D-75 작업 B 가 더한다 — 그 전에는
/// 데스크톱 목록을 Android 패키지 이름에 맞추지 않으므로 제외하지 않는다.
pub fn excluded(
    app_id: Option<&str>,
    platform: Platform,
    global: &AppSet,
    profile: &AppSet,
) -> bool {
    let Some(app) = app_id.map(str::trim).filter(|a| !a.is_empty()) else {
        return false;
    };
    [global, profile].iter().any(|set| match platform {
        Platform::MacOs => set.macos_bundle.iter().any(|b| b.trim() == app),
        Platform::Windows => set
            .windows_exe
            .iter()
            .any(|e| e.trim().eq_ignore_ascii_case(app)),
        Platform::Android => false,
    })
}

/// `max_chars` 를 넘는가(명령 방식은 넘으면 시작하지 않는다). 글자 수는 `chars()` 로 센다.
pub fn exceeds(text: &str, max_chars: usize) -> bool {
    text.chars().count() > max_chars
}

/// 앞뒤를 남기고 가운데를 [`TRUNCATION_MARK`] 로 줄인다(맥락 방식). 결과는 표시를 넣어 `max_chars` 글자 이하다.
/// 줄였으면 `true`. 남길 자리가 표시보다 작으면 앞에서 `max_chars` 글자만 남긴다.
pub fn truncate_middle(text: &str, max_chars: usize) -> (String, bool) {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return (text.to_owned(), false);
    }
    let mark = TRUNCATION_MARK.chars().count();
    if max_chars <= mark {
        return (chars[..max_chars].iter().collect(), true);
    }
    let keep = max_chars - mark;
    let head = keep.div_ceil(2);
    let tail = keep - head;
    let mut out: String = chars[..head].iter().collect();
    out.push_str(TRUNCATION_MARK);
    out.extend(&chars[chars.len() - tail..]);
    (out, true)
}

/// 선택 뒤에 붙일 결과 앞에 공백 하나를 넣을지(D-62). 선택이 공백·줄바꿈이 아닌 글자로 끝나고 결과가 공백 없이
/// 시작하면 넣는다 — 「설명합니다.」 뒤에 「이 문장을」이 붙어 「설명합니다.이 문장을」이 되지 않게. 빈 결과는 넣지 않는다.
/// 선택을 접어 그 뒤에 붙일 때만 쓴다(platform `PasteOptions::space_before`).
pub fn space_after_selection(selected: &str, text: &str) -> bool {
    selected.chars().last().is_some_and(|c| !c.is_whitespace())
        && text.chars().next().is_some_and(|c| !c.is_whitespace())
}

/// 이번 발화에 쓸 선택 텍스트. 내용은 [`Sensitive`] 라 `Debug` 에 나가지 않는다.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectionContext {
    /// 맥락으로 쓰는 텍스트(길이 제한을 넘었으면 가운데를 줄인 것).
    pub text: Sensitive<String>,
    pub source: SelectionSource,
    /// 선택이 있던 요소가 편집 가능했는가. 판단할 수 없으면(복사 키로 읽음, 접근성 정보 없음) `None`.
    pub editable: Option<bool>,
    /// 읽은 원래 글자 수.
    pub read_chars: usize,
    /// 가운데를 줄였다.
    pub truncated: bool,
}

impl SelectionContext {
    /// 읽은 텍스트로 맥락을 만든다. 공백뿐이면 선택이 없는 것이라 `None`. `max_chars` 를 넘으면 가운데를 줄인다.
    /// 복사 키로 읽었으면 편집 가능 여부는 늘 「판단할 수 없음」이다(「맥락 방식의 입력 위치」).
    pub fn new(
        text: &str,
        source: SelectionSource,
        editable: Option<bool>,
        max_chars: usize,
    ) -> Option<Self> {
        if text.trim().is_empty() {
            return None;
        }
        let (kept, truncated) = truncate_middle(text, max_chars);
        Some(Self {
            text: Sensitive::new(kept),
            source,
            editable: match source {
                SelectionSource::CopyFallback => None,
                SelectionSource::Accessibility => editable,
            },
            read_chars: text.chars().count(),
            truncated,
        })
    }

    /// 맥락으로 쓰는 글자 수(알약의 「선택 텍스트 N자 포함」).
    pub fn chars(&self) -> usize {
        self.text.char_len()
    }

    /// 기록 열(storage.md `selected_text`·`_len`·`_hash`·`selection_source`·`selection_editable`). 길이·해시는 맥락으로
    /// 쓴 텍스트의 것이다(다시 돌리기가 같은 조건을 재현한다). `store_context` 가 꺼져 있으면 본문은 남기지 않는다.
    pub fn record(&self, store_context: bool) -> SelectionRecord {
        SelectionRecord {
            text: store_context.then(|| self.text.clone()),
            len: i64::try_from(self.chars()).unwrap_or(i64::MAX),
            hash: text_hash(self.text.expose()),
            source: self.source,
            editable: self.editable,
        }
    }
}

/// `utterance` 의 선택 텍스트 열. 본문은 `history.store_context` 가 켜져 있을 때만 있다.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectionRecord {
    pub text: Option<Sensitive<String>>,
    pub len: i64,
    pub hash: String,
    pub source: SelectionSource,
    pub editable: Option<bool>,
}

/// `sha256:<16진수>`. 본문을 남기지 않을 때도 같은 선택인지 가릴 수 있게 한다.
pub fn text_hash(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("sha256:{hex}")
}

/// 이번 발화의 STT 용어 목록 앞에 더할 용어(「맥락 방식」 STT 단계): 선택 텍스트의 영어 단어와 고유명사.
///
/// 라틴 문자로 시작하는 낱말(영숫자와 `.`·`_`·`+`·`#`·`-`, 끝의 `.`·`-` 는 뗀다)을 2자 이상만, 흔한 영어 기능어를
/// 빼고, 대소문자 없이 겹치는 것은 처음 것만 처음 나온 순서로 [`MAX_CONTEXT_TERMS`] 개까지. 한글 고유명사는
/// 형태소 분석 없이 가를 수 없어 뽑지 않는다(라틴 문자로 쓴 이름·제품명은 들어간다).
pub fn context_terms(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut terms = Vec::new();
    let mut current = String::new();
    let mut flush = |word: &mut String, terms: &mut Vec<String>| {
        let trimmed = word.trim_end_matches(['.', '-']);
        if trimmed.chars().count() >= 2
            && !STOPWORDS.contains(&trimmed.to_ascii_lowercase().as_str())
            && seen.insert(trimmed.to_ascii_lowercase())
            && terms.len() < MAX_CONTEXT_TERMS
        {
            terms.push(trimmed.to_owned());
        }
        word.clear();
    };
    for c in text.chars() {
        let starts = c.is_ascii_alphabetic();
        let continues = c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '#' | '-');
        if current.is_empty() {
            if starts {
                current.push(c);
            }
        } else if continues {
            current.push(c);
        } else {
            flush(&mut current, &mut terms);
        }
    }
    if !current.is_empty() {
        flush(&mut current, &mut terms);
    }
    terms
}

/// STT 용어로 쓸 가치가 없는 흔한 영어 낱말.
const STOPWORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "but", "by", "can", "do", "for", "from", "has",
    "have", "he", "i", "if", "in", "is", "it", "its", "me", "my", "no", "not", "of", "ok", "on",
    "or", "so", "that", "the", "this", "to", "was", "we", "were", "will", "with", "you", "your",
];

#[cfg(test)]
mod tests;
