//! 두 실행 비교 (`talkloft eval compare <run-a> <run-b>`): 지표 차이와 결과가 바뀐 발화.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::Serialize;
use talkloft_core::Sensitive;

use crate::manifest::{Mic, Split};
use crate::outputs::StageTexts;
use crate::report::{MIXED_SPLITS_WARNING, key_list};
use crate::score::{ItemKey, ItemResult};

use crate::summary::{Aggregate, Applicable, Unit, format_value, mic_role};

#[derive(Debug, Clone, Serialize)]
pub struct Comparison {
    /// 마이크별 지표 차이. 두 실행 어느 쪽에든 발화가 있는 마이크만.
    pub metrics: BTreeMap<Mic, Vec<MetricDelta>>,
    /// 어느 단계든 텍스트가 달라진 발화.
    pub changed: Vec<ChangedItem>,
    pub only_in_a: Vec<ItemKey>,
    pub only_in_b: Vec<ItemKey>,
    /// 지표 차이를 그대로 읽으면 안 되는 까닭(발화 집합이 다름, dev·holdout 섞임). 표 위에 보인다.
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MetricDelta {
    pub key: &'static str,
    pub label: &'static str,
    pub unit: Unit,
    pub a: Option<f64>,
    pub b: Option<f64>,
    /// `b - a`.
    pub delta: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChangedItem {
    #[serde(flatten)]
    pub key: ItemKey,
    /// 텍스트가 달라진 단계(`stt`, `replaced`, `final`).
    pub stages: Vec<&'static str>,
    pub final_cer_a: Option<f64>,
    pub final_cer_b: Option<f64>,
    pub a: StageTexts,
    pub b: StageTexts,
}

/// 지표는 각 실행의 `items.jsonl` 전체로 마이크마다 다시 계산한다(`RunSummary` 와 같은 이유로 마이크를
/// 섞지 않는다). 발화 짝은 (ID, 마이크)로 맞춘다.
pub fn compare(a: &[ItemResult], b: &[ItemResult]) -> Comparison {
    let mut metrics = BTreeMap::new();
    for mic in [Mic::Builtin, Mic::Usb] {
        let of_mic = |items: &[ItemResult]| -> Vec<ItemResult> {
            items.iter().filter(|i| i.mic == mic).cloned().collect()
        };
        let (items_a, items_b) = (of_mic(a), of_mic(b));
        if items_a.is_empty() && items_b.is_empty() {
            continue;
        }
        // `items.jsonl` 에는 실행의 지표 범위가 없다. WER 은 잰 발화가 있으면 낸다(영어 팩 실행끼리의 비교).
        let applicable = |items: &[ItemResult]| Applicable {
            word_errors: items
                .iter()
                .any(|i| i.metrics.stt_wer.is_some() || i.metrics.final_wer.is_some()),
            ..Applicable::default()
        };
        let rows_a = Aggregate::from_items_in(&items_a, applicable(&items_a)).rows();
        let rows_b = Aggregate::from_items_in(&items_b, applicable(&items_b)).rows();
        let deltas = rows_a
            .into_iter()
            .zip(rows_b)
            .map(|(ra, rb)| MetricDelta {
                key: ra.key,
                label: ra.label,
                unit: ra.unit,
                a: ra.value,
                b: rb.value,
                delta: ra.value.zip(rb.value).map(|(x, y)| y - x),
            })
            .collect();
        metrics.insert(mic, deltas);
    }

    let index = |items: &[ItemResult]| -> BTreeMap<ItemKey, ItemResult> {
        items.iter().map(|i| (i.key(), i.clone())).collect()
    };
    let map_a = index(a);
    let mut map_b = index(b);
    let mut changed = Vec::new();
    let mut only_in_a = Vec::new();
    for (key, item_a) in map_a {
        let Some(item_b) = map_b.remove(&key) else {
            only_in_a.push(key);
            continue;
        };
        let stages: Vec<&'static str> = [
            ("stt", &item_a.texts.stt, &item_b.texts.stt),
            ("replaced", &item_a.texts.replaced, &item_b.texts.replaced),
            ("final", &item_a.texts.final_text, &item_b.texts.final_text),
        ]
        .into_iter()
        .filter(|(_, x, y)| x != y)
        .map(|(name, _, _)| name)
        .collect();
        if !stages.is_empty() {
            changed.push(ChangedItem {
                key,
                stages,
                final_cer_a: item_a.metrics.final_cer.and_then(|e| e.rate()),
                final_cer_b: item_b.metrics.final_cer.and_then(|e| e.rate()),
                a: item_a.texts,
                b: item_b.texts,
            });
        }
    }
    let only_in_b: Vec<ItemKey> = map_b.into_keys().collect();
    let mut warnings = Vec::new();
    if !only_in_a.is_empty() || !only_in_b.is_empty() {
        warnings.push(format!(
            "두 실행의 발화 집합이 다릅니다(A에만 {}개, B에만 {}개). 지표에는 한쪽에만 있는 발화도 들어 있어 차이가 같은 발화끼리의 비교가 아닙니다",
            only_in_a.len(),
            only_in_b.len()
        ));
    }
    for (name, items) in [("A", a), ("B", b)] {
        let has = |split| items.iter().any(|i| i.split == split);
        if has(Split::Dev) && has(Split::Holdout) {
            warnings.push(format!("{name}: {MIXED_SPLITS_WARNING}"));
        }
    }
    Comparison {
        metrics,
        changed,
        only_in_a,
        only_in_b,
        warnings,
    }
}

impl Comparison {
    /// 사람이 읽는 비교표. 바뀐 발화는 단계별 텍스트를 나란히 싣는다 — 사용자가 직접 연 결과를
    /// 표준 출력으로 보여 주는 것이라 로그 규칙(D-24)의 대상이 아니다.
    pub fn render(&self) -> String {
        let mut out = String::new();
        for warning in &self.warnings {
            let _ = writeln!(out, "> 경고: {warning}");
        }
        if !self.warnings.is_empty() {
            out.push('\n');
        }
        for (&mic, deltas) in &self.metrics {
            let _ = writeln!(
                out,
                "## 지표 — {mic} ({})\n\n| 지표 | A | B | 차이 |\n| --- | --- | --- | --- |",
                mic_role(mic)
            );
            for m in deltas {
                let _ = writeln!(
                    out,
                    "| {} | {} | {} | {} |",
                    m.label,
                    format_value(m.a, m.unit),
                    format_value(m.b, m.unit),
                    format_delta(m.delta, m.unit)
                );
            }
            out.push('\n');
        }

        let _ = writeln!(out, "## 결과가 바뀐 발화 ({})", self.changed.len());
        for c in &self.changed {
            let _ = writeln!(
                out,
                "\n### {} — 최종 CER {} → {}\n\n| 단계 | A | B |\n| --- | --- | --- |",
                c.key,
                format_value(c.final_cer_a, Unit::Rate),
                format_value(c.final_cer_b, Unit::Rate)
            );
            for &stage in &c.stages {
                let (x, y) = match stage {
                    "stt" => (&c.a.stt, &c.b.stt),
                    "replaced" => (&c.a.replaced, &c.b.replaced),
                    _ => (&c.a.final_text, &c.b.final_text),
                };
                let _ = writeln!(out, "| {stage} | {} | {} |", cell(x), cell(y));
            }
        }

        let _ = writeln!(out, "\n## A에만 있는 발화\n\n{}", key_list(&self.only_in_a));
        let _ = writeln!(out, "\n## B에만 있는 발화\n\n{}", key_list(&self.only_in_b));
        out
    }
}

fn format_delta(delta: Option<f64>, unit: Unit) -> String {
    match (delta, unit) {
        (None, _) => "-".to_owned(),
        (Some(d), Unit::Rate) => format!("{:+.1}%p", d * 100.0),
        (Some(d), Unit::Millis) => format!("{d:+.0} ms"),
    }
}

/// 표 칸 하나. `|` 와 줄바꿈이 표를 깨지 않게 바꾼다.
fn cell(text: &Option<Sensitive<String>>) -> String {
    match text {
        None => "(없음)".to_owned(),
        Some(t) => t.expose().replace('|', "\\|").replace(['\r', '\n'], " "),
    }
}
