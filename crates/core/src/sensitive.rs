//! 내용 보호 타입 (logging.md 「구현 규칙」, D-24).

use std::fmt;

use talkloft_store::SensitiveText;

/// 받아쓴 텍스트·선택 텍스트·프롬프트·LLM 응답.
///
/// `Debug`·`Display` 는 `<redacted len=N>`(N 은 글자 수)만 낸다. store 의 [`SensitiveText`] 와
/// 같은 약속이라 두 타입을 오가도 로그 모양이 같다. 내용을 꺼내는 메서드는 [`Sensitive::expose`]
/// 하나뿐이고 저장소 쓰기·제공자 호출·내용 디버그 모드만 부른다. `into_inner` 류를 더하지 않는다 —
/// 꺼낸 `String` 은 다시 보호되지 않는다.
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct Sensitive<T>(T);

impl<T> Sensitive<T> {
    pub fn new(value: T) -> Self {
        Self(value)
    }

    pub fn expose(&self) -> &T {
        &self.0
    }
}

impl Sensitive<String> {
    /// 글자 수. 로그에 남겨도 되는 수치다.
    pub fn char_len(&self) -> usize {
        self.0.chars().count()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<String> for Sensitive<String> {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for Sensitive<String> {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl fmt::Debug for Sensitive<String> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<redacted len={}>", self.char_len())
    }
}

impl fmt::Display for Sensitive<String> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

/// 사용자 스타일 규칙처럼 문장 여러 개. 개수만 낸다.
impl fmt::Debug for Sensitive<Vec<String>> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<redacted items={}>", self.0.len())
    }
}

// store 의 `SensitiveText` 와의 변환은 이 두 impl 에서만 한다. 다른 곳에서 `expose()` 로 꺼내
// `SensitiveText::new` 에 넣으면 보호가 끊기는 자리가 여럿으로 늘어난다.
impl From<Sensitive<String>> for SensitiveText {
    fn from(value: Sensitive<String>) -> Self {
        SensitiveText::new(value.0)
    }
}

impl From<SensitiveText> for Sensitive<String> {
    fn from(value: SensitiveText) -> Self {
        Self(value.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CANARY: &str = "카나리아-7f3e 받아쓰기 내용";

    #[test]
    fn debug_and_display_hide_content() {
        let s = Sensitive::from(CANARY);
        let debug = format!("{s:?}");
        let display = format!("{s}");
        let nested = format!("{:?}", Some(vec![s.clone()]));
        for out in [&debug, &display, &nested] {
            assert!(!out.contains("카나리아"), "leaked: {out}");
            assert!(!out.contains("7f3e"), "leaked: {out}");
        }
        assert_eq!(debug, format!("<redacted len={}>", CANARY.chars().count()));
        assert_eq!(display, debug);
    }

    #[test]
    fn len_counts_chars_like_store() {
        let s = Sensitive::from("한글abc");
        let store: SensitiveText = s.clone().into();
        assert_eq!(format!("{s:?}"), "<redacted len=5>");
        assert_eq!(format!("{store:?}"), format!("{s:?}"));
        let back: Sensitive<String> = store.into();
        assert_eq!(back.expose(), "한글abc");
    }
}
