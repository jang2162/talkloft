//! 내용 필드를 `Debug`에서 가리는 도우미. 표기는 core의 `Sensitive<String>`과 같은
//! `<redacted len=N>`이다(docs/guides/design/logging.md 「내용 보호 타입」).
//!
//! 이 크레이트는 core 아래에 있어 `Sensitive`를 쓸 수 없다. 그래서 프롬프트 내용(지시문,
//! 공통 지침, 스타일 규칙, 예시 문장)과 창 제목 정규식을 담는 타입은 `Debug`를 손으로 쓰고
//! 그 필드를 이것으로 감싼다. 소비자가 설정을 통째로 `?config_set`로 찍어도 내용은 나가지 않는다.

use std::fmt;

/// `<redacted len=N>`. N은 글자 수다.
pub(crate) struct Redacted<'a>(pub &'a str);

impl fmt::Debug for Redacted<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<redacted len={}>", self.0.chars().count())
    }
}

pub(crate) struct RedactedOption<'a>(pub Option<&'a str>);

impl fmt::Debug for RedactedOption<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(text) => f.debug_tuple("Some").field(&Redacted(text)).finish(),
            None => f.write_str("None"),
        }
    }
}

pub(crate) struct RedactedList<'a>(pub &'a [String]);

impl fmt::Debug for RedactedList<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|text| Redacted(text)))
            .finish()
    }
}
