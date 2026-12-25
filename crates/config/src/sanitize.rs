//! 진단 정보에 넣을 설정 사본(설정 DB를 내보낸 YAML)에서 평문 키를 걷는다. 데스크톱 진단 zip(runtime)과 Android 진단
//! 정보(ffi `diagnostics_settings`)가 같은 함수를 쓴다(logging.md 「남기지 않는 것」: API 키, 키가 들어간 URL 쿼리). 키 이름
//! 규칙은 평문 키 거부와 같은 `de::is_secret_name` 하나다.
//!
//! 두 단계다. 하나라도 어긋나면 파일을 통째로 빼므로 실패해도 닫힌다.
//!
//! 1. 줄 단위 가림([`mask_plaintext_secrets`]): 줄 번호·주석 밖 모양을 그대로 둔다. 진단에서 설정 검증 오류가
//!    가리키는 줄을 그대로 찾을 수 있어야 하기 때문이다.
//! 2. 원문을 YAML 트리로 읽어(별칭은 풀린다) 평문 비밀 값을 모으고, 그 값이 1의 결과에 하나라도 남으면 뺀다.
//!    YAML 로 읽히지 않는 파일도 확인할 수 없으므로 뺀다.
//!
//! config 크레이트의 타입 파서로 읽어 키 자리를 참조로 다시 쓰는 길은 고르지 않았다. 가려야 하는 파일이 바로
//! 검증에 실패하는(평문 키를 거부당한) 파일이라 타입 파서는 값을 돌려주지 않고, 다시 직렬화하면 주석·모르는
//! 키·줄 번호가 사라져 진단 정보로서의 쓸모를 잃는다.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use crate::de::is_secret_name;
use crate::secret::SecretRef;
use regex::{Captures, Regex};
use yaml_rust2::{Yaml, YamlLoader};

const REDACTED: &str = "<redacted>";

/// 이보다 짧은 평문 값은 2단계 대조에서 키로 보지 않는다. 한두 글자 값을 대조하면 파일 어디에나 있어 멀쩡한
/// 파일을 통째로 빼게 된다. 1단계 가림은 길이와 관계없이 한다.
const MIN_SECRET_CHARS: usize = 6;

/// 진단 zip 에 넣을 설정 사본.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigCopy {
    /// 평문 키를 가린 사본.
    Masked(String),
    /// 넣지 않는다. 이유는 사용자에게 보여 줄 문구다(값은 싣지 않는다).
    Withheld(&'static str),
}

pub fn sanitize_config(text: &str) -> ConfigCopy {
    let docs = match YamlLoader::load_from_str(text) {
        Ok(docs) => docs,
        Err(_) => {
            return ConfigCopy::Withheld("YAML로 읽을 수 없어 평문 키가 없는지 확인할 수 없습니다");
        }
    };
    let mut secrets = BTreeSet::new();
    for doc in &docs {
        collect_secrets(doc, false, &mut secrets);
    }
    let masked = mask_plaintext_secrets(text);
    if secrets
        .iter()
        .filter(|s| s.chars().count() >= MIN_SECRET_CHARS)
        // 앞 단계(`export(redact: true)`)가 이미 가린 자리(`?<redacted>`, `api_key: <redacted>`)는 비밀이 아니다 — 세면 가린
        // 파일을 「가리지 못했다」로 통째로 뺀다.
        .filter(|s| s.as_str() != REDACTED)
        .any(|s| masked.contains(s.as_str()))
    {
        return ConfigCopy::Withheld("평문 키를 가리지 못했습니다");
    }
    ConfigCopy::Masked(masked)
}

/// 트리에서 평문 비밀 값: API 키 자리 키 아래의 참조가 아닌 스칼라 전부, 그리고 URL 의 쿼리.
fn collect_secrets(node: &Yaml, under_secret: bool, out: &mut BTreeSet<String>) {
    match node {
        Yaml::Hash(map) => {
            for (key, value) in map {
                let secret = under_secret || key.as_str().is_some_and(is_secret_name);
                collect_secrets(value, secret, out);
            }
        }
        Yaml::Array(items) => {
            for item in items {
                collect_secrets(item, under_secret, out);
            }
        }
        Yaml::String(s) => {
            if under_secret && SecretRef::parse(s).is_err() {
                out.insert(s.clone());
            }
            for caps in URL_QUERY.captures_iter(s) {
                out.insert(caps[2].to_owned());
            }
        }
        Yaml::Real(s) if under_secret => {
            out.insert(s.clone());
        }
        Yaml::Integer(n) if under_secret => {
            out.insert(n.to_string());
        }
        _ => {}
    }
}

/// `<스킴>://<주소>?<쿼리>`. 쿼리(2번 묶음)를 가린다.
static URL_QUERY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"([A-Za-z][A-Za-z0-9+.-]*://[^\s?#"'<>]*)\?([^\s#"',}\]]+)"#).unwrap()
});

/// 흐름 표기(`{kind: openai, api_key: sk-…}`) 안의 `키: 값`.
static FLOW_PAIR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"([{,]\s*)(["']?)([A-Za-z0-9_-]+)(["']?)(\s*:\s*)("[^"]*"|'[^']*'|[^,}\]]*)"#)
        .unwrap()
});

/// 블록 표기의 맨 앞 `키:`(목록 항목 `- 키:` 포함)와 그 뒤.
static BLOCK_PAIR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^(\s*(?:-\s+)?)(["']?)([A-Za-z0-9_-]+)(["']?)\s*:(?:\s+(.*))?$"#).unwrap()
});

/// 값 앞의 앵커 `&이름`.
static ANCHOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^&([^\s,\]}]+)\s*(.*)$").unwrap());

/// API 키 자리 키 뒤의 별칭 `*이름`. 그 앵커가 붙은 값도 가린다.
static SECRET_ALIAS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(["']?)([A-Za-z0-9_-]+)(["']?)\s*:\s*\*([^\s,\]}]+)"#).unwrap());

/// API 키 자리로 보이는 키의 평문 값, 그 값에 붙은 앵커의 원래 값, URL 쿼리, 주석을 가린다. 줄 수는 그대로다.
pub fn mask_plaintext_secrets(yaml: &str) -> String {
    let secret_anchors: BTreeSet<String> = yaml
        .lines()
        .flat_map(|line| SECRET_ALIAS.captures_iter(line))
        .filter(|c| is_secret_name(&c[2]))
        .map(|c| c[4].to_owned())
        .collect();

    let mut out = String::with_capacity(yaml.len());
    // 앞 줄의 값이 이어지는 줄(블록 스칼라 내용, 여러 줄 스칼라)을 다루는 중이면 (그 키의 들여쓰기, 가리는가).
    let mut continuation: Option<(usize, bool)> = None;
    for line in yaml.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let newline = &line[body.len()..];
        let indent = body.len() - body.trim_start().len();

        if let Some((key_indent, redact)) = continuation
            && (body.trim().is_empty() || indent > key_indent)
        {
            if redact && !body.trim().is_empty() {
                out.push_str(&body[..indent]);
                out.push_str(REDACTED);
            } else if redact {
                out.push_str(body);
            } else {
                // 가리지 않는 블록 스칼라 내용. `#` 도 내용이라 주석으로 걷지 않는다.
                out.push_str(&URL_QUERY.replace_all(body, mask_query));
            }
            out.push_str(newline);
            continue;
        }

        let code = strip_comment(body);
        let (masked, next) = mask_line(code, indent, &secret_anchors);
        continuation = next;
        out.push_str(&masked);
        out.push_str(newline);
    }
    out
}

fn mask_query(caps: &Captures<'_>) -> String {
    format!("{}?{REDACTED}", &caps[1])
}

/// 주석을 뗀 한 줄을 가린다. 다음 줄들이 이 줄 값의 이어짐이면 그 처리 방법도 돌려준다.
fn mask_line(
    code: &str,
    indent: usize,
    anchors: &BTreeSet<String>,
) -> (String, Option<(usize, bool)>) {
    let mut continuation = None;
    let mut line = code.to_owned();
    if let Some(caps) = BLOCK_PAIR.captures(code) {
        let key = &caps[3];
        let value = caps.get(5).map_or("", |m| m.as_str().trim());
        let (anchor, rest) = match ANCHOR.captures(value) {
            Some(a) => (
                Some(a.get(1).unwrap().as_str()),
                a.get(2).unwrap().as_str().trim(),
            ),
            None => (None, value),
        };
        let secret = is_secret_name(key) || anchor.is_some_and(|a| anchors.contains(a));
        let block_scalar = rest.starts_with('|') || rest.starts_with('>');
        if secret && !is_safe_value(rest) {
            let head = &code[..caps.get(4).unwrap().end()];
            line = match anchor {
                Some(a) => format!("{head}: &{a} {REDACTED}"),
                None => format!("{head}: {REDACTED}"),
            };
            // 값이 이 줄에서 끝나지 않을 수 있다(블록 스칼라, 여러 줄 스칼라). 더 들여 쓴 다음 줄은 모두 이어짐이다.
            continuation = Some((indent, true));
        } else if block_scalar {
            continuation = Some((indent, false));
        }
    }
    if line.contains('{') {
        line = FLOW_PAIR
            .replace_all(&line, |c: &Captures<'_>| {
                if is_secret_name(&c[3]) && !is_safe_value(c[6].trim()) {
                    format!("{}{}{}{}{}{REDACTED}", &c[1], &c[2], &c[3], &c[4], &c[5])
                } else {
                    c[0].to_owned()
                }
            })
            .into_owned();
    }
    (
        URL_QUERY.replace_all(&line, mask_query).into_owned(),
        continuation,
    )
}

/// 따옴표 밖의 `#`(줄 맨 앞이거나 앞이 공백) 뒤를 뗀다. 주석에 옛 키를 적어 두는 일이 있어 주석은 넣지 않는다.
fn strip_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut prev_space = true;
    for (i, c) in line.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '#' && prev_space => return line[..i].trim_end(),
            None => {}
        }
        prev_space = c.is_whitespace();
    }
    line
}

/// 참조·빈 값·`null` 은 가리지 않는다. 블록 스칼라 표시(`|`, `>`)와 별칭은 평문으로 본다.
fn is_safe_value(value: &str) -> bool {
    if value.is_empty() || matches!(value, "null" | "~" | "Null" | "NULL") {
        return true;
    }
    let unquoted = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
        .unwrap_or(value);
    SecretRef::parse(unquoted).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 리뷰가 든 여섯 형태와 그 밖의 흔한 꼴. 값마다 고유 표식을 붙여, 어느 것이 샜는지 바로 보이게 한다.
    const FORMS: &str = "\
version: 1
llm:
  providers:
    flow: {kind: openai, api_key: sk-flow-k1a1, model: gpt}
    url:
      base_url: https://api.example.com/v1?key=sk-url-k2b2&x=1
    anchor_src: &k sk-anchor-k3c3
    aliased:
      api_key: *k
    dq:
      api_key: \"sk-dq-k4d4
        continued-k4d4\"
    plain:
      api_key: sk-plain-k5e5
        continued-k5e5
    commented:
      api_key: keychain:x # sk-comment-k6f6
    block:
      secret: |
        sk-block-k7g7
      model: gpt
    list:
      - password: sk-list-k8h8
    ok:
      api_key: keychain:openai
      api_key2: \"env:OPENAI_KEY\"
      none: null
# 옛 키 sk-old-k9i9
hotkeys:
  record:
    keys: cmd+shift+space # 주석
";

    const MARKS: [&str; 9] = [
        "k1a1", "k2b2", "k3c3", "k4d4", "k5e5", "k6f6", "k7g7", "k8h8", "k9i9",
    ];

    #[test]
    fn masks_every_known_form_and_keeps_lines() {
        let masked = mask_plaintext_secrets(FORMS);
        for mark in MARKS {
            assert!(!masked.contains(mark), "{mark} 이 남았다:\n{masked}");
        }
        for kept in [
            "flow: {kind: openai, api_key: <redacted>, model: gpt}",
            "base_url: https://api.example.com/v1?<redacted>",
            "anchor_src: &k <redacted>",
            // 별칭 이름은 비밀이 아니지만, 값 자리에 참조가 아닌 것이 오면 가린다.
            "aliased:\n      api_key: <redacted>",
            "api_key: keychain:x\n",
            "api_key: keychain:openai",
            "api_key2: \"env:OPENAI_KEY\"",
            "none: null",
            "keys: cmd+shift+space\n",
            "      model: gpt",
            "      - password: <redacted>",
        ] {
            assert!(masked.contains(kept), "{kept:?} 가 없다:\n{masked}");
        }
        assert_eq!(masked.lines().count(), FORMS.lines().count());
    }

    #[test]
    fn sanitized_copy_contains_no_canary_and_still_parses() {
        let ConfigCopy::Masked(masked) = sanitize_config(FORMS) else {
            panic!("가릴 수 있는 파일인데 뺐다");
        };
        for mark in MARKS {
            assert!(!masked.contains(mark), "{mark}:\n{masked}");
        }
        assert!(YamlLoader::load_from_str(&masked).is_ok(), "{masked}");
    }

    /// 설정 DB 를 `export(redact: true)` 로 내보낸 글이 다시 들어와도(데스크톱·Android 진단의 순서) 가림 표시를 비밀로 세지 않는다.
    #[test]
    fn an_already_redacted_copy_is_kept() {
        let text = "stt:\n  providers:\n    home:\n      base_url: https://stt.example.com/v1?<redacted>\n      api_key: <redacted>\n";
        assert_eq!(sanitize_config(text), ConfigCopy::Masked(text.to_owned()));
    }

    #[test]
    fn withholds_files_it_cannot_verify() {
        // 1단계가 모르는 꼴(값이 다음 줄에서 시작하는 앵커)은 2단계 대조가 잡아 통째로 뺀다.
        let sneaky = "x: &k\n  sk-sneaky-zz99\napi_key: *k\n";
        assert_eq!(
            sanitize_config(sneaky),
            ConfigCopy::Withheld("평문 키를 가리지 못했습니다")
        );
        // YAML 이 아니면 확인할 수 없다.
        let broken = "api_key: [sk-broken-zz88\n  : :\n";
        assert!(matches!(sanitize_config(broken), ConfigCopy::Withheld(_)));
    }

    #[test]
    fn leaves_files_without_secrets_unchanged_except_comments() {
        let text = "version: 1\nhotkeys:\n  record:\n    keys: cmd+shift+space\nprompt: |\n  # 제목은 내용이다\n  본문\n";
        assert_eq!(sanitize_config(text), ConfigCopy::Masked(text.to_owned()));
        assert_eq!(
            sanitize_config("a: 1 # note\n"),
            ConfigCopy::Masked("a: 1\n".to_owned())
        );
    }
}
