//! YAML을 읽어 `serde_json::Value`와 키 경로별 위치 표로 바꾼다.

use std::collections::HashMap;

use serde_json::{Map, Value};
use yaml_rust2::Yaml;
use yaml_rust2::parser::{Event, MarkedEventReceiver, Parser};
use yaml_rust2::scanner::{Marker, TScalarStyle};

use crate::diagnostic::{KeyPath, Location};

/// 읽은 YAML 문서 하나.
#[derive(Debug, Clone)]
pub(crate) struct Document {
    pub value: Value,
    pub spans: SpanIndex,
}

/// 키 경로 → 위치. 값의 위치와 키 이름의 위치를 따로 둔다.
#[derive(Debug, Clone, Default)]
pub(crate) struct SpanIndex {
    values: HashMap<KeyPath, Location>,
    keys: HashMap<KeyPath, Location>,
}

impl SpanIndex {
    /// 그 경로 값의 위치. 없으면(기본값으로 채운 키 등) 가장 가까운 조상의 위치.
    pub fn value(&self, path: &KeyPath) -> Option<Location> {
        let mut current = Some(path.clone());
        while let Some(path) = current {
            if let Some(location) = self.values.get(&path) {
                return Some(*location);
            }
            current = path.parent();
        }
        None
    }

    /// 그 경로 키 이름의 위치. 키가 아니면 값의 위치.
    pub fn key(&self, path: &KeyPath) -> Option<Location> {
        self.keys.get(path).copied().or_else(|| self.value(path))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct YamlError {
    pub location: Option<Location>,
    pub path: KeyPath,
    pub message: String,
}

/// 설정 몫이 아닌 YAML(플레이그라운드 변형 파일 등)을 값 트리로 읽는다. 오류는 파일·위치가 붙은 진단 하나다.
/// 몫 파일처럼 `version` 을 보거나 타입으로 읽지 않는다 — 그것은 부르는 쪽이 한다.
pub fn parse_value(file: &std::path::Path, text: &str) -> Result<Value, crate::Diagnostic> {
    parse(text)
        .map(|document| document.value)
        .map_err(|error| crate::Diagnostic {
            severity: crate::Severity::Error,
            file: file.to_path_buf(),
            location: error.location,
            path: error.path,
            message: error.message,
        })
}

/// 별칭을 펼친 뒤의 노드 수 상한. 별칭을 겹겹이 걸어 크기를 지수로 불리는 파일을 막는다.
const MAX_NODES: usize = 100_000;

pub(crate) fn parse(text: &str) -> Result<Document, YamlError> {
    let mut builder = Builder::default();
    let mut parser = Parser::new_from_str(text);
    if let Err(error) = parser.load(&mut builder, false) {
        // 빌더가 먼저 멈췄으면 그 오류가 원인이다.
        return Err(builder.error.unwrap_or_else(|| YamlError {
            location: Some(location(error.marker())),
            path: KeyPath::root(),
            message: format!("YAML 문법 오류: {}", error.info()),
        }));
    }
    if let Some(error) = builder.error {
        return Err(error);
    }
    Ok(Document {
        value: builder.root.unwrap_or(Value::Null),
        spans: builder.spans,
    })
}

fn location(marker: &Marker) -> Location {
    // yaml-rust2 0.13의 `col()`은 문서 주석과 달리 0부터 센다. 줄은 1부터다.
    // `records_value_and_key_locations_by_path` 시험이 이 보정을 확인한다.
    Location {
        line: marker.line(),
        column: marker.col() + 1,
    }
}

enum Frame {
    Seq {
        path: KeyPath,
        anchor: usize,
        items: Vec<Value>,
    },
    Map {
        path: KeyPath,
        anchor: usize,
        entries: Map<String, Value>,
        pending_key: Option<String>,
    },
}

#[derive(Default)]
struct Builder {
    stack: Vec<Frame>,
    root: Option<Value>,
    spans: SpanIndex,
    anchors: HashMap<usize, (Value, usize)>,
    nodes: usize,
    error: Option<YamlError>,
}

impl Builder {
    fn fail(&mut self, mark: Marker, path: KeyPath, message: impl Into<String>) {
        if self.error.is_none() {
            self.error = Some(YamlError {
                location: Some(location(&mark)),
                path,
                message: message.into(),
            });
        }
    }

    /// 다음 값이 들어갈 경로. 맵에서 키를 기다리는 중이면 `None`.
    fn next_value_path(&self) -> Option<KeyPath> {
        match self.stack.last() {
            None => Some(KeyPath::root()),
            Some(Frame::Seq { path, items, .. }) => Some(path.index(items.len())),
            Some(Frame::Map {
                path, pending_key, ..
            }) => pending_key.as_ref().map(|key| path.key(key.clone())),
        }
    }

    fn count(&mut self, nodes: usize, mark: Marker) -> bool {
        self.nodes = self.nodes.saturating_add(nodes);
        if self.nodes > MAX_NODES {
            self.fail(
                mark,
                KeyPath::root(),
                format!("별칭을 펼친 노드가 {MAX_NODES}개를 넘는다"),
            );
            return false;
        }
        true
    }

    fn push_value(&mut self, value: Value, anchor: usize, size: usize) {
        if anchor != 0 {
            self.anchors.insert(anchor, (value.clone(), size));
        }
        match self.stack.last_mut() {
            None => self.root = Some(value),
            Some(Frame::Seq { items, .. }) => items.push(value),
            Some(Frame::Map {
                entries,
                pending_key,
                ..
            }) => {
                if let Some(key) = pending_key.take() {
                    entries.insert(key, value);
                }
            }
        }
    }

    /// 맵이 키를 기다리는 중이면 스칼라를 키로 받는다. 키로 받았으면 `true`.
    fn take_key(&mut self, scalar: &str, style: TScalarStyle, mark: Marker) -> bool {
        let Some(Frame::Map {
            path,
            entries,
            pending_key,
            ..
        }) = self.stack.last_mut()
        else {
            return false;
        };
        if pending_key.is_some() {
            return false;
        }
        let key = match resolve_scalar(scalar, style) {
            Value::String(key) => key,
            Value::Null => String::new(),
            other => other.to_string(),
        };
        let key_path = path.key(key.clone());
        if entries.contains_key(&key) {
            self.fail(mark, key_path, "같은 키가 두 번 나온다");
            return true;
        }
        let key_location = location(&mark);
        // 블록 맵의 시작 표시는 첫 키가 아니라 그 뒤 `:` 자리에 찍힌다. 사람이 보는 맵의
        // 시작은 첫 키이므로 앞당긴다.
        if entries.is_empty()
            && let Some(map_location) = self.spans.values.get_mut(path)
            && (key_location.line, key_location.column) < (map_location.line, map_location.column)
        {
            *map_location = key_location;
        }
        self.spans.keys.insert(key_path, key_location);
        *pending_key = Some(key);
        true
    }

    fn reject_collection_key(&mut self, mark: Marker) -> bool {
        if let Some(Frame::Map {
            path,
            pending_key: None,
            ..
        }) = self.stack.last()
        {
            let path = path.clone();
            self.fail(mark, path, "키는 문자열이어야 한다");
            return true;
        }
        false
    }
}

impl MarkedEventReceiver for Builder {
    fn on_event(&mut self, event: Event, mark: Marker) {
        if self.error.is_some() {
            return;
        }
        match event {
            Event::Scalar(text, style, anchor, tag) => {
                if self.take_key(&text, style, mark) {
                    return;
                }
                let Some(path) = self.next_value_path() else {
                    return;
                };
                if !self.count(1, mark) {
                    return;
                }
                let value = match tag {
                    Some(tag) if tag.suffix == "str" => Value::String(text),
                    _ => resolve_scalar(&text, style),
                };
                self.spans.values.insert(path, location(&mark));
                self.push_value(value, anchor, 1);
            }
            Event::SequenceStart(anchor, _) | Event::MappingStart(anchor, _) => {
                if self.reject_collection_key(mark) {
                    return;
                }
                let Some(path) = self.next_value_path() else {
                    return;
                };
                if !self.count(1, mark) {
                    return;
                }
                self.spans.values.insert(path.clone(), location(&mark));
                let frame = if matches!(event, Event::SequenceStart(..)) {
                    Frame::Seq {
                        path,
                        anchor,
                        items: Vec::new(),
                    }
                } else {
                    Frame::Map {
                        path,
                        anchor,
                        entries: Map::new(),
                        pending_key: None,
                    }
                };
                self.stack.push(frame);
            }
            Event::SequenceEnd | Event::MappingEnd => {
                let Some(frame) = self.stack.pop() else {
                    return;
                };
                let (value, anchor) = match frame {
                    Frame::Seq { items, anchor, .. } => (Value::Array(items), anchor),
                    Frame::Map {
                        entries, anchor, ..
                    } => (Value::Object(entries), anchor),
                };
                let size = node_count(&value);
                self.push_value(value, anchor, size);
            }
            Event::Alias(id) => {
                if self.reject_collection_key(mark) {
                    return;
                }
                let Some(path) = self.next_value_path() else {
                    return;
                };
                let Some((value, size)) = self.anchors.get(&id).cloned() else {
                    self.fail(mark, path, "정의되지 않은 별칭이다");
                    return;
                };
                if !self.count(size, mark) {
                    return;
                }
                self.spans.values.insert(path, location(&mark));
                self.push_value(value, 0, size);
            }
            Event::Nothing
            | Event::StreamStart
            | Event::StreamEnd
            | Event::DocumentStart
            | Event::DocumentEnd => {}
        }
    }
}

fn node_count(value: &Value) -> usize {
    match value {
        Value::Array(items) => 1 + items.iter().map(node_count).sum::<usize>(),
        Value::Object(entries) => 1 + entries.values().map(node_count).sum::<usize>(),
        _ => 1,
    }
}

/// YAML 1.2 core 스키마로 스칼라 타입을 정한다. 따옴표나 블록 스칼라는 늘 문자열이다.
fn resolve_scalar(text: &str, style: TScalarStyle) -> Value {
    if style != TScalarStyle::Plain {
        return Value::String(text.to_owned());
    }
    match text {
        "Null" | "NULL" => return Value::Null,
        _ => {}
    }
    match Yaml::from_str(text) {
        Yaml::Null => Value::Null,
        Yaml::Boolean(b) => Value::Bool(b),
        Yaml::Integer(i) => Value::from(i),
        Yaml::Real(real) => real
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map_or_else(|| Value::String(text.to_owned()), Value::Number),
        _ => Value::String(text.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn loc(line: usize, column: usize) -> Option<Location> {
        Some(Location { line, column })
    }

    #[test]
    fn resolves_plain_scalars_like_yaml_1_2_core() {
        let doc = parse(
            "a: 1\nb: 0.5\nc: true\nd: null\ne: ~\nf: \"1\"\ng: right_option\nh:\ni: '#7c5cff'\n",
        )
        .unwrap();
        assert_eq!(
            doc.value,
            json!({"a": 1, "b": 0.5, "c": true, "d": null, "e": null, "f": "1",
                   "g": "right_option", "h": null, "i": "#7c5cff"})
        );
    }

    #[test]
    fn records_value_and_key_locations_by_path() {
        let text = "version: 1\nprofiles:\n  - id: a\n  - id: b\n    match:\n      app: [x, y]\n";
        let doc = parse(text).unwrap();
        let path = KeyPath::parse("profiles[1].match.app");
        assert_eq!(doc.spans.key(&path), loc(6, 7));
        assert_eq!(doc.spans.value(&path), loc(6, 12));
        assert_eq!(doc.spans.value(&path.index(1)), loc(6, 16));
        assert_eq!(doc.spans.value(&KeyPath::parse("profiles[1]")), loc(4, 5));
    }

    #[test]
    fn missing_paths_fall_back_to_nearest_ancestor() {
        let doc = parse("stt:\n  default: local\n").unwrap();
        assert_eq!(
            doc.spans.value(&KeyPath::parse("stt.providers.local")),
            doc.spans.value(&KeyPath::parse("stt"))
        );
    }

    #[test]
    fn duplicate_keys_are_errors_with_location() {
        let error = parse("a: 1\nb:\n  c: 1\n  c: 2\n").unwrap_err();
        assert_eq!(error.path, KeyPath::parse("b.c"));
        assert_eq!(error.location, loc(4, 3));
    }

    #[test]
    fn syntax_errors_carry_location() {
        let error = parse("a: [1, 2\nb: 3\n").unwrap_err();
        assert!(error.location.is_some());
    }

    #[test]
    fn aliases_expand_to_anchored_value() {
        let doc = parse("x: &k {keys: f1}\ny: *k\n").unwrap();
        assert_eq!(doc.value["y"], json!({"keys": "f1"}));
    }

    #[test]
    fn alias_expansion_is_bounded() {
        let mut text = String::from("a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n");
        for i in 1..12 {
            let prev = i - 1;
            text.push_str(&format!(
                "a{i}: &a{i} [*a{prev}, *a{prev}, *a{prev}, *a{prev}, *a{prev}, *a{prev}, *a{prev}, *a{prev}, *a{prev}, *a{prev}]\n"
            ));
        }
        assert!(parse(&text).is_err());
    }

    #[test]
    fn empty_document_is_null() {
        assert_eq!(parse("# only a comment\n").unwrap().value, Value::Null);
    }

    #[test]
    fn non_scalar_keys_are_rejected() {
        assert!(parse("? [a, b]\n: 1\n").is_err());
    }
}
