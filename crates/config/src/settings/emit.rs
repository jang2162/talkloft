//! 값 트리를 블록 형식 YAML로 쓴다. 키 순서는 스키마 순서이고, 기본값을 주석 줄로 끼워 쓸 수 있다.
//!
//! 쓴 것은 이 크레이트의 YAML 읽기(`yaml::parse`)로 다시 읽어 같은 값이 되어야 한다(내보내기 왕복). 그래서 문자열은
//! 그 읽기로 다시 읽어 보아 같을 때만 따옴표 없이 쓰고, 아니면 JSON 문자열(YAML 큰따옴표 문법의 부분집합)로 쓴다.

use std::collections::HashMap;
use std::fmt::Write as _;

use serde::Serialize;
use serde_json::{Map, Value};
use yaml_rust2::{Yaml, YamlLoader};

use crate::yaml;

/// 스키마 순서. 구조체 필드는 선언 순서이고, 맵 키(제공자 ID 등)는 `*` 자리 하나로 본다.
#[derive(Debug, Default)]
pub(crate) struct Order {
    keys: Vec<String>,
    children: HashMap<String, Order>,
    /// 목록 값이면 그 항목의 순서.
    item: Option<Box<Order>>,
}

impl Order {
    /// 표본 값의 직렬화 순서를 읽는다. `serde_json::Value`의 맵은 키를 정렬하므로 값으로 바꾸지 않고, 직렬화한
    /// JSON 글을 순서를 지키는 YAML 읽기로 읽는다. 표본의 맵 칸에는 키가 `*`인 항목 하나를 넣는다.
    pub fn of<T: Serialize>(sample: &T) -> Self {
        let json = serde_json::to_string(sample).expect("표본은 JSON 으로 바뀐다");
        let docs = YamlLoader::load_from_str(&json).expect("JSON 은 YAML 로 읽힌다");
        Self::from_yaml(&docs[0])
    }

    fn from_yaml(node: &Yaml) -> Self {
        match node {
            Yaml::Hash(map) => {
                let mut order = Self::default();
                for (key, value) in map {
                    let Some(key) = key.as_str() else { continue };
                    order.keys.push(key.to_owned());
                    if matches!(value, Yaml::Hash(_) | Yaml::Array(_)) {
                        order
                            .children
                            .insert(key.to_owned(), Self::from_yaml(value));
                    }
                }
                order
            }
            Yaml::Array(items) => Self {
                item: items.first().map(|first| Box::new(Self::from_yaml(first))),
                ..Self::default()
            },
            _ => Self::default(),
        }
    }

    fn child(&self, key: &str) -> Option<&Self> {
        self.children.get(key).or_else(|| self.children.get("*"))
    }

    /// 아는 키를 스키마 순서로 먼저, 모르는 키(맵 키)를 저장 순서로 뒤에.
    fn sort<'a>(&self, mut keys: Vec<&'a String>) -> Vec<&'a String> {
        keys.sort_by_key(|key| {
            self.keys
                .iter()
                .position(|known| known == *key)
                .unwrap_or(usize::MAX)
        });
        keys
    }
}

/// 맵이 되는 값 하나를 블록 YAML 로 쓴다. 키 순서는 직렬화 순서다(맵 키는 저장 순서). 프롬프트 팩
/// (`talkloft prompt export`, playground.md 「프롬프트 구조: 사용자별 층」)이 쓴다. 이 크레이트의 YAML 읽기로 다시
/// 읽으면 같은 값이다.
pub fn to_yaml<T: Serialize>(value: &T) -> String {
    let order = Order::of(value);
    let Value::Object(object) = serde_json::to_value(value).expect("값은 JSON 으로 바뀐다")
    else {
        panic!("to_yaml 은 맵이 되는 값만 받는다");
    };
    let mut out = String::new();
    map(&mut out, &object, Some(&order), None, 0);
    out
}

/// 맵 하나를 `indent` 칸 들여 쓴다. `defaults`의 키 중 `map`에 없는 것은 주석 줄(`# key: value  # 기본값`)로 쓴다.
pub(crate) fn map(
    out: &mut String,
    map: &Map<String, Value>,
    order: Option<&Order>,
    defaults: Option<&Map<String, Value>>,
    indent: usize,
) {
    let mut keys: Vec<&String> = map.keys().collect();
    if let Some(defaults) = defaults {
        keys.extend(defaults.keys().filter(|key| !map.contains_key(*key)));
    }
    let keys = match order {
        Some(order) => order.sort(keys),
        None => keys,
    };
    for key in keys {
        let child = order.and_then(|order| order.child(key));
        let default = defaults.and_then(|defaults| defaults.get(key));
        match map.get(key) {
            Some(value) => {
                let child_defaults = match (value, default) {
                    (Value::Object(stored), Some(Value::Object(default))) if !stored.is_empty() => {
                        Some(default)
                    }
                    _ => None,
                };
                entry(out, key, value, child, child_defaults, indent);
            }
            None => {
                let default = default.expect("map 에 없는 키는 defaults 에서 왔다");
                let mut text = String::new();
                entry(&mut text, key, default, child, None, 0);
                let pad = " ".repeat(indent);
                for (i, line) in text.lines().enumerate() {
                    if i == 0 {
                        let _ = writeln!(out, "{pad}# {line}  # 기본값");
                    } else {
                        let _ = writeln!(out, "{pad}# {line}");
                    }
                }
            }
        }
    }
}

fn entry(
    out: &mut String,
    key: &str,
    value: &Value,
    order: Option<&Order>,
    defaults: Option<&Map<String, Value>>,
    indent: usize,
) {
    let pad = " ".repeat(indent);
    let key = key_text(key);
    match value {
        Value::Object(children) if !children.is_empty() => {
            let _ = writeln!(out, "{pad}{key}:");
            map(out, children, order, defaults, indent + 2);
        }
        Value::Array(list) if !list.is_empty() => {
            let _ = writeln!(out, "{pad}{key}:");
            items(
                out,
                list,
                order.and_then(|order| order.item.as_deref()),
                indent + 2,
            );
        }
        _ => {
            let (first, rest) = scalar(value, indent + 2);
            let _ = writeln!(out, "{pad}{key}: {first}");
            out.push_str(&rest);
        }
    }
}

fn items(out: &mut String, list: &[Value], order: Option<&Order>, indent: usize) {
    let pad = " ".repeat(indent);
    for item in list {
        match item {
            Value::Object(children) if !children.is_empty() => {
                // 맵 항목은 첫 키를 `- ` 줄에 붙인다. 들여 쓴 글을 만들고 첫 줄의 들여쓰기를 `- `로 바꾼다.
                let mut text = String::new();
                map(&mut text, children, order, None, indent + 2);
                let _ = write!(out, "{pad}- ");
                out.push_str(&text[indent + 2..]);
            }
            Value::Array(inner) if !inner.is_empty() => {
                let _ = writeln!(out, "{pad}-");
                items(
                    out,
                    inner,
                    order.and_then(|order| order.item.as_deref()),
                    indent + 2,
                );
            }
            _ => {
                let (first, rest) = scalar(item, indent + 2);
                let _ = writeln!(out, "{pad}- {first}");
                out.push_str(&rest);
            }
        }
    }
}

/// 스칼라(와 빈 맵·목록) 한 칸. 여러 줄 문자열은 첫 줄 표시(`|` 등)와 이어지는 줄들을 돌려준다.
fn scalar(value: &Value, indent: usize) -> (String, String) {
    match value {
        Value::Null => ("null".into(), String::new()),
        Value::Bool(b) => (b.to_string(), String::new()),
        Value::Number(n) => (n.to_string(), String::new()),
        Value::Object(_) => ("{}".into(), String::new()),
        Value::Array(_) => ("[]".into(), String::new()),
        Value::String(s) if s.contains('\n') => match literal(s, indent) {
            Some(block) => block,
            None => (quoted(s), String::new()),
        },
        Value::String(s) if is_plain(s) => (s.clone(), String::new()),
        Value::String(s) => (quoted(s), String::new()),
    }
}

fn quoted(s: &str) -> String {
    serde_json::to_string(s).expect("문자열은 JSON 으로 바뀐다")
}

/// 따옴표 없이 써도 같은 문자열로 다시 읽히는가. 값 자리와 목록 항목 자리 둘 다 본다.
fn is_plain(s: &str) -> bool {
    if s.is_empty() || s.trim() != s || s.contains(['\t', '\r']) {
        return false;
    }
    let expected = Value::String(s.to_owned());
    let as_value = yaml::parse(&format!("k: {s}\n")).ok().map(|d| d.value);
    let as_item = yaml::parse(&format!("- {s}\n")).ok().map(|d| d.value);
    as_value.and_then(|v| v.get("k").cloned()) == Some(expected.clone())
        && as_item.and_then(|v| v.get(0).cloned()) == Some(expected)
}

fn key_text(key: &str) -> String {
    let plain = !key.is_empty()
        && key.trim() == key
        && !key.contains(['\t', '\r', '\n'])
        && yaml::parse(&format!("{key}: x\n"))
            .ok()
            .and_then(|d| {
                d.value
                    .as_object()
                    .map(|m| m.contains_key(key) && m.len() == 1)
            })
            .unwrap_or(false);
    if plain { key.to_owned() } else { quoted(key) }
}

/// 여러 줄 문자열을 리터럴 블록(`|`)으로 쓴다. 다시 읽어 같을 때만 쓰고, 아니면 `None`(따옴표로 쓴다).
fn literal(s: &str, indent: usize) -> Option<(String, String)> {
    if s.contains('\r')
        || s.chars().any(|c| c.is_control() && c != '\n' && c != '\t')
        || s.trim().is_empty()
    {
        return None;
    }
    let chomp = if !s.ends_with('\n') {
        "-"
    } else if s.ends_with("\n\n") {
        "+"
    } else {
        ""
    };
    let body = s.strip_suffix('\n').unwrap_or(s);
    let pad = " ".repeat(indent);
    let mut rest = String::new();
    for line in body.split('\n') {
        if line.is_empty() {
            rest.push('\n');
        } else {
            let _ = writeln!(rest, "{pad}{line}");
        }
    }
    let header = format!("|{chomp}");
    // 들여쓰기 2칸 맵 안에 넣고 뒤에 형제 키를 하나 두어 다시 읽어 본다. 내용 줄의 들여쓰기는 상대적이라 깊이와
    // 상관없이 같고, 끝의 빈 줄은 뒤에 무엇이 오느냐에 따라 달리 읽힐 수 있어 형제 키를 둔다.
    let probe_pad = " ".repeat(2);
    let mut probe = format!("k: {header}\n");
    for line in body.split('\n') {
        if line.is_empty() {
            probe.push('\n');
        } else {
            let _ = writeln!(probe, "{probe_pad}{line}");
        }
    }
    probe.push_str("z: 1\n");
    let back = yaml::parse(&probe).ok()?.value;
    (back.get("k") == Some(&Value::String(s.to_owned()))).then_some((header, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(value: Value) {
        let Value::Object(map_value) = &value else {
            panic!()
        };
        let mut out = String::new();
        map(&mut out, map_value, None, None, 0);
        let back = yaml::parse(&out).unwrap().value;
        assert_eq!(back, value, "\n{out}");
    }

    #[test]
    fn strings_that_would_change_meaning_are_quoted() {
        for s in [
            "null", "true", "1", "1.0", "~", "", " a", "a ", "a #b", "a: b", "- a", "[a]", "{a}",
            "&a", "*a", "!a", "|", ">", "'a'", "\"a\"", "%a", "@a", "`a`", "a\tb", "#a", "?", ":",
            "-", "yes", "1e3", "0x10", ".inf", "a\rb", "\u{7}",
        ] {
            round_trip(serde_json::json!({ "k": s, "list": [s] }));
        }
    }

    #[test]
    fn multi_line_strings_round_trip() {
        for s in [
            "a\nb", "a\nb\n", "a\nb\n\n", "\na", "  a\nb", "a\n  b\n", "a\n\n\nb", "a \nb",
            "a\n \nb", "\n", "\n\n", "a\r\nb",
        ] {
            round_trip(
                serde_json::json!({ "k": s, "list": [s, { "x": s }], "deep": { "deeper": s } }),
            );
        }
    }

    #[test]
    fn nested_values_round_trip() {
        round_trip(serde_json::json!({
            "a.b": { "c d": [1, 2.5, null, true, [], {}], "e": [[1, [2]], [{ "f": 1 }]] },
            "list": [{ "x": 1, "y": { "z": [1] } }, {}, []],
            "": 1,
            "한글 키": "값",
        }));
    }
}
