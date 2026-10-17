//! 내용 필드를 `Debug`에서 가리는 도우미. 표기는 core의 `Sensitive<String>`과 같은
//! `<redacted len=N>`이다(docs/guides/design/logging.md 「내용 보호 타입」).
//!
//! 이 크레이트는 core 아래에 있어 `Sensitive`를 쓸 수 없다. 그래서 프롬프트 내용(지시문,
//! 공통 지침, 스타일 규칙, 예시 문장)과 창 제목 정규식을 담는 타입은 `Debug`를 손으로 쓰고
//! 그 필드를 이것으로 감싼다. 소비자가 설정을 통째로 `?config_set`로 찍어도 내용은 나가지 않는다.
//! 손으로 쓴 `Debug`는 `..` 없이 `let Self { a, b } = self;`로 필드를 모두 풀어 쓴다 — 필드가 늘면 컴파일러가
//! 그 자리를 알려, 새 내용 필드가 가리지 않은 채 `Debug`에 빠지거나 실리는 것을 막는다.
//!
//! 경로 규칙: 사용자 이름이 들 수 있는 파일 경로(`model_path`, 가져오기에서 고른 파일, 홈 폴더)는 로그(`Debug`)와
//! 진단 정보(설정 사본)에 싣지 않는다. 사용자 앞에 바로 보이는 오류 위치(`Diagnostic::file`, CLI 표준 오류, 화면)에는
//! 싣는다 — 어느 파일이 문제인지 알아야 고칠 수 있다. `system.txt` 의 같은 규칙은 logging.md 「충돌 기록과 진단 정보
//! 내보내기」에 있다.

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

/// 문자열 속 URL(`scheme://…`)마다 userinfo(`user:pass@`)와 쿼리(`?…`, 뒤의 `#…`까지)를 `<redacted>`로 가린다.
/// URL은 공백이나 따옴표에서 끝난다고 본다. 가리는 범위는 새는 쪽보다 넓게 잡는다: 쿼리 앞의 마지막 `@`까지를
/// 모두 userinfo로 본다 — 비밀번호에 `/`를 이스케이프하지 않고 쓴 URL도 가리려는 것이고, 경로에 `@`가 있으면
/// 호스트까지 가려진다. 규칙은 talkloft CLI의 평가 스냅숏(`apps/cli/src/eval/pipeline.rs` `redact_url_secrets`)과 같다.
pub(crate) fn mask_url_secrets(text: &str) -> String {
    const REDACTED: &str = "<redacted>";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (head, tail) = rest.split_at(at + 3);
        out.push_str(head);
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\''))
            .unwrap_or(tail.len());
        let (url, after) = tail.split_at(end);
        let (before_query, query) = url.split_at(url.find('?').unwrap_or(url.len()));
        match before_query.rfind('@') {
            Some(i) => {
                out.push_str(REDACTED);
                out.push_str(&before_query[i..]);
            }
            None => out.push_str(before_query),
        }
        if !query.is_empty() {
            out.push('?');
            out.push_str(REDACTED);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// 값 트리(설정 DB의 몫 본문)의 `Debug`. 맵 키·구조와 숫자·불리언·`null`은 보이고 문자열은 모두
/// `<redacted len=N>`이다. 본문에는 지시문·창 제목 정규식·프롬프트가 어느 자리에든 올 수 있어 자리로 고르지 않는다.
pub(crate) struct RedactedValue<'a>(pub &'a serde_json::Value);

impl fmt::Debug for RedactedValue<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use serde_json::Value;
        match self.0 {
            Value::Object(map) => RedactedMap(map).fmt(f),
            Value::Array(items) => f
                .debug_list()
                .entries(items.iter().map(RedactedValue))
                .finish(),
            Value::String(text) => Redacted(text).fmt(f),
            other => write!(f, "{other}"),
        }
    }
}

pub(crate) struct RedactedMap<'a>(pub &'a serde_json::Map<String, serde_json::Value>);

impl fmt::Debug for RedactedMap<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map()
            .entries(
                self.0
                    .iter()
                    .map(|(key, value)| (key, RedactedValue(value))),
            )
            .finish()
    }
}
