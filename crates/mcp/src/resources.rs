//! 리소스(playground.md 「MCP 서버」): 지금 프롬프트와 트레이스. 도구 호출 없이 에이전트 문맥에 붙인다.
//!
//! 프로필 ID 에는 글자 제한이 없어 「앱이 고르는 프로필」을 특수 ID 로 둘 수 없다. 그래서 세그먼트가 없는
//! `talkloft://prompt/effective` 가 인자 없는 `prompt show` 이고, 프로필은 퍼센트 인코딩한 세그먼트로 준다.

use serde_json::{Value, json};

const PROMPT: &str = "talkloft://prompt/effective";
const TRACE: &str = "talkloft://trace/";

#[derive(Debug, PartialEq, Eq)]
pub enum Resource {
    /// `None` 은 맞는 앱이 없을 때 앱이 쓰는 프로필.
    Prompt(Option<String>),
    Trace(String),
}

impl Resource {
    /// 로그용 종류(ID 는 남기지 않아도 된다 — 종류만).
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Prompt(_) => "prompt",
            Self::Trace(_) => "trace",
        }
    }
}

pub fn parse(uri: &str) -> Option<Resource> {
    if uri == PROMPT {
        return Some(Resource::Prompt(None));
    }
    if let Some(profile) = uri.strip_prefix(PROMPT).and_then(|r| r.strip_prefix('/')) {
        let profile = percent_decode(profile)?;
        return (!profile.is_empty()).then_some(Resource::Prompt(Some(profile)));
    }
    let id = percent_decode(uri.strip_prefix(TRACE)?)?;
    (!id.is_empty() && !id.contains('/')).then_some(Resource::Trace(id))
}

/// `resources/list`: 고정 리소스. 트레이스 목록은 받아쓴 것의 목록이라 싣지 않는다(템플릿으로 연다).
pub fn list() -> Value {
    json!([{
        "uri": PROMPT,
        "name": "effective-prompt",
        "title": "지금 정리 프롬프트",
        "description": "맞는 앱이 없을 때 앱이 쓰는 프로필의 정리 프롬프트와 층(get_prompt layers: true 와 같다)",
        "mimeType": "application/json",
    }])
}

/// `resources/templates/list`.
pub fn templates() -> Value {
    json!([
        {
            "uriTemplate": "talkloft://prompt/effective/{profile}",
            "name": "effective-prompt-for-profile",
            "title": "프로필의 정리 프롬프트",
            "description": "그 프로필의 정리 프롬프트와 층(get_prompt profile, layers: true 와 같다). 프로필 ID 는 퍼센트 인코딩한다",
            "mimeType": "application/json",
        },
        {
            "uriTemplate": "talkloft://trace/{id}",
            "name": "trace",
            "title": "트레이스",
            "description": "발화 하나의 단계별 상세(get_trace 와 같다)",
            "mimeType": "application/json",
        },
    ])
}

fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = text.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_parse_with_percent_encoding() {
        assert_eq!(parse(PROMPT), Some(Resource::Prompt(None)));
        assert_eq!(
            parse("talkloft://prompt/effective/messenger"),
            Some(Resource::Prompt(Some("messenger".to_owned())))
        );
        assert_eq!(
            parse("talkloft://prompt/effective/%EB%A9%94%EC%8B%A0%EC%A0%80%20a"),
            Some(Resource::Prompt(Some("메신저 a".to_owned())))
        );
        assert_eq!(
            parse("talkloft://trace/01JAAAAAAAAAAAAAAAAAAAAAAA"),
            Some(Resource::Trace("01JAAAAAAAAAAAAAAAAAAAAAAA".to_owned()))
        );
        assert_eq!(parse("talkloft://prompt/effective/"), None);
        assert_eq!(parse("talkloft://trace/"), None);
        assert_eq!(parse("talkloft://trace/%zz"), None);
        assert_eq!(parse("talkloft://other"), None);
        assert_eq!(parse("talkloft://prompt/effectiveX"), None);
    }
}
