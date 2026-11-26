//! 클라우드 STT 의 용어 힌트 목록 자르기(D-73 「용어 싣기」).
//!
//! 두 회사 모두 용어가 목록 칸이고 `prompt` 같은 앞 문장 자리가 없다. 요청의 용어(빈 것 제외, 우선순위 순)를 앞에서부터
//! 싣고, 처음으로 한도를 넘는 용어에서 멈춘다 — 가운데 것을 건너뛰지 않는다(`vocabulary_sent` 가 「앞에서부터 몇 개」라서).

/// 용어 목록의 한도. `None` 은 그 한도가 없다는 뜻이다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TermLimits {
    /// 실을 수 있는 용어 수.
    pub max_terms: usize,
    /// 실은 용어의 글자 수 합(`chars`, 구분자 없음).
    pub max_total_chars: Option<usize>,
    /// 용어 하나의 글자 수.
    pub max_term_chars: Option<usize>,
    /// 용어 하나의 낱말 수(공백으로 나눈 수).
    pub max_term_words: Option<usize>,
}

/// Deepgram `keyterm`: 50개·합 400자(D-73 판단값. 문서 한도 100개·500토큰보다 낮게 둔다 — 토크나이저를 모른다).
pub const DEEPGRAM_TERMS: TermLimits = TermLimits {
    max_terms: 50,
    max_total_chars: Some(400),
    max_term_chars: None,
    max_term_words: None,
};

/// ElevenLabs `keyterms`: 200개, 하나에 50자·5낱말(D-73 판단값. 문서 한도는 1,000개, 하나에 50자·5낱말).
pub const ELEVENLABS_TERMS: TermLimits = TermLimits {
    max_terms: 200,
    max_total_chars: None,
    max_term_chars: Some(50),
    max_term_words: Some(5),
};

/// 실을 용어와 실은 수.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keyterms {
    /// 실을 용어(앞뒤 공백을 지움, 빈 용어 제외, 순서 그대로).
    pub terms: Vec<String>,
    /// 요청의 용어 목록 중 앞에서부터 실은 칸 수(빈 용어 칸 포함). 다 실었으면 `None`(D-55 `Prompt` 와 같은 뜻).
    pub vocabulary_sent: Option<usize>,
}

/// `vocabulary` 를 `limits` 로 앞에서부터 자른다.
pub fn take_keyterms(vocabulary: &[String], limits: &TermLimits) -> Keyterms {
    let mut terms = Vec::new();
    let mut total = 0;
    let mut vocabulary_sent = None;
    for (i, term) in vocabulary.iter().enumerate() {
        let term = term.trim();
        if term.is_empty() {
            continue;
        }
        let chars = term.chars().count();
        let over = terms.len() == limits.max_terms
            || limits.max_term_chars.is_some_and(|max| chars > max)
            || limits
                .max_term_words
                .is_some_and(|max| term.split_whitespace().count() > max)
            || limits
                .max_total_chars
                .is_some_and(|max| total + chars > max);
        if over {
            vocabulary_sent = Some(i);
            break;
        }
        total += chars;
        terms.push(term.to_owned());
    }
    Keyterms {
        terms,
        vocabulary_sent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(terms: &[&str]) -> Vec<String> {
        terms.iter().map(|t| (*t).to_owned()).collect()
    }

    #[test]
    fn empty_terms_are_skipped_but_counted_as_slots() {
        let taken = take_keyterms(&list(&[" React ", "", "  ", "Tauri"]), &DEEPGRAM_TERMS);
        assert_eq!(taken.terms, list(&["React", "Tauri"]));
        assert_eq!(taken.vocabulary_sent, None);
        assert_eq!(take_keyterms(&[], &DEEPGRAM_TERMS).vocabulary_sent, None);
    }

    #[test]
    fn deepgram_stops_at_50_terms_or_400_chars() {
        let many: Vec<String> = (0..60).map(|i| format!("t{i}")).collect();
        let taken = take_keyterms(&many, &DEEPGRAM_TERMS);
        assert_eq!(taken.terms.len(), 50);
        assert_eq!(taken.vocabulary_sent, Some(50));
        // 정확히 50개면 다 실은 것이다(뒤의 빈 칸은 세지 않는다).
        let mut exact: Vec<String> = (0..50).map(|i| format!("t{i}")).collect();
        exact.push(String::new());
        assert_eq!(take_keyterms(&exact, &DEEPGRAM_TERMS).vocabulary_sent, None);

        // 글자 수 합: 100자 넷 = 400 은 들어가고 다음 한 글자 용어에서 멈춘다. 뒤의 것으로 건너뛰지 않는다.
        let long = list(&[
            &"a".repeat(100),
            &"b".repeat(100),
            &"가".repeat(100),
            &"d".repeat(100),
            "e",
            "f",
        ]);
        let taken = take_keyterms(&long, &DEEPGRAM_TERMS);
        assert_eq!(taken.terms.len(), 4);
        assert_eq!(taken.vocabulary_sent, Some(4));
        let skip = list(&["a", &"b".repeat(400), "c"]);
        assert_eq!(take_keyterms(&skip, &DEEPGRAM_TERMS).terms, list(&["a"]));
    }

    #[test]
    fn elevenlabs_stops_at_a_term_over_50_chars_or_5_words_or_after_200() {
        let words = list(&[
            "React",
            "one two three four five",
            "one two three four five six",
            "x",
        ]);
        let taken = take_keyterms(&words, &ELEVENLABS_TERMS);
        assert_eq!(taken.terms, list(&["React", "one two three four five"]));
        assert_eq!(taken.vocabulary_sent, Some(2));

        let chars = list(&[&"가".repeat(50), &"나".repeat(51), "x"]);
        let taken = take_keyterms(&chars, &ELEVENLABS_TERMS);
        assert_eq!(taken.terms.len(), 1);
        assert_eq!(taken.vocabulary_sent, Some(1));

        let many: Vec<String> = (0..250).map(|i| format!("t{i}")).collect();
        let taken = take_keyterms(&many, &ELEVENLABS_TERMS);
        assert_eq!(taken.terms.len(), 200);
        assert_eq!(taken.vocabulary_sent, Some(200));
        // 합 한도는 없다: 50자 200개(1만 자)도 다 싣는다.
        let wide: Vec<String> = (0..200).map(|_| "a".repeat(50)).collect();
        assert_eq!(
            take_keyterms(&wide, &ELEVENLABS_TERMS).vocabulary_sent,
            None
        );
    }
}
