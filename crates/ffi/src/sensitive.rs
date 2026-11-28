//! FFI 너머의 내용(D-72 「`Sensitive<String>` 을 FFI 너머로 지킨다」).
//!
//! UniFFI 레코드는 Kotlin `data class` 가 되고 그 `toString()` 은 모든 필드를 찍는다. 그래서 받아쓴 글·선택 텍스트·
//! 사람이 고친 글은 레코드의 `String` 필드가 아니라 이 객체로 건넌다. Kotlin 에서는 핸들이라 `toString()` 이 내용을
//! 찍지 않고, 꺼내는 길은 [`SensitiveText::expose`] 하나다.

use std::fmt;
use std::sync::Arc;

use talkloft_core::Sensitive;

/// 내용 하나. Kotlin 은 입력하는 자리(`commitText`)와 화면에 보이는 자리에서만 `expose()` 를 부른다. 로그에는
/// `charLen()` 만 남긴다.
#[derive(uniffi::Object)]
pub struct SensitiveText(Sensitive<String>);

#[uniffi::export]
impl SensitiveText {
    /// Kotlin 이 내용을 Rust 로 넘길 때(선택 텍스트 맥락, 사람이 고친 글, 읽은 QR 글자) 감싼다.
    #[uniffi::constructor]
    pub fn new(value: String) -> Arc<Self> {
        Arc::new(Self(Sensitive::new(value)))
    }

    /// 내용 그대로. 로그·예외 메시지·분석 이벤트에 넣지 않는다.
    pub fn expose(&self) -> String {
        self.0.expose().clone()
    }

    /// 글자 수(유니코드 스칼라 값 수). 로그에 남겨도 되는 수치다.
    pub fn char_len(&self) -> u32 {
        u32::try_from(self.0.char_len()).unwrap_or(u32::MAX)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl SensitiveText {
    /// Rust 쪽에서 내보낼 내용을 감싼다.
    pub fn wrap(value: Sensitive<String>) -> Arc<Self> {
        Arc::new(Self(value))
    }

    /// Rust 안에서 판정에만 빌려 쓴다(복사하지 않는다).
    pub(crate) fn expose_ref(&self) -> &str {
        self.0.expose()
    }

    /// 받은 내용을 core 의 `Sensitive` 로 옮긴다.
    pub fn to_sensitive(&self) -> Sensitive<String> {
        Sensitive::new(self.0.expose().clone())
    }
}

impl fmt::Debug for SensitiveText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}
