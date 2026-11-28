//! 발화별 결과를 모아 지표 표를 만든다.

use std::collections::BTreeMap;
use std::ops::Add;

use serde::Serialize;

use crate::manifest::{Mic, MicFilter};
use crate::metrics::{CharErrors, Ratio, WordErrors, percentile};
use crate::score::{ItemKey, ItemResult};

/// `summary.md` 의 「최종 CER이 높은 발화」 개수.
pub const WORST_ITEMS: usize = 10;

/// 잰 값의 합과 잰 발화 수. 발화 수가 0이면 재지 않은 것이다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Measured<T> {
    #[serde(flatten)]
    pub value: T,
    pub items: usize,
}

impl<T: Add<Output = T> + Copy + Default + Denominator> Measured<T> {
    /// 분모가 0인 값(용어가 없는 발화의 용어 정확도 등)은 잰 것이 아니라 발화 수에 넣지 않는다. 합에는 더해도 같다.
    fn add(&mut self, value: Option<T>) {
        if let Some(value) = value.filter(|v| v.denominator() > 0) {
            self.value = self.value + value;
            self.items += 1;
        }
    }
}

/// 비율의 분모. [`Measured::add`] 가 「재지 않음」을 가른다.
pub trait Denominator {
    fn denominator(&self) -> usize;
}

impl Denominator for Ratio {
    fn denominator(&self) -> usize {
        self.total
    }
}

impl Denominator for CharErrors {
    fn denominator(&self) -> usize {
        self.reference_len
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct StageMeasured {
    pub stt: Measured<Ratio>,
    pub replaced: Measured<Ratio>,
    #[serde(rename = "final")]
    pub final_text: Measured<Ratio>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Latency {
    pub p50: u64,
    pub p90: u64,
    pub items: usize,
}

impl Latency {
    fn of(values: &[u64]) -> Option<Self> {
        percentile(values, 50)
            .zip(percentile(values, 90))
            .map(|(p50, p90)| Self {
                p50,
                p90,
                items: values.len(),
            })
    }
}

/// 이 실행에서 해당하는 지표(D-76 「평가」). 해당 없는 지표는 0 이나 100% 가 아니라 「해당 없음」으로 낸다 — 재지
/// 않은 것(「-」, 잰 발화 0개)과도 가른다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Applicable {
    /// 말투 등급 유지율·말투 짝 없는 결과 문장·종결 어미 유지율. 팩의 `text.formality` 가 `none` 이면 거짓.
    pub tone: bool,
    /// 과잉 복원율. 매니페스트(고른 split)에 `keep_korean` 이 있는 발화가 없으면 거짓.
    pub over_restoration: bool,
    /// 단어 오류율(WER). 띄어 쓰는 언어의 팩(붙는 꼴 방식 `none`)일 때만 참.
    pub word_errors: bool,
}

/// 1단계(한국어) 그대로: 말투·과잉 복원율을 내고 WER 은 내지 않는다.
impl Default for Applicable {
    fn default() -> Self {
        Self {
            tone: true,
            over_restoration: true,
            word_errors: false,
        }
    }
}

/// 발화 묶음 하나(전체 또는 범주 하나)의 지표.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Aggregate {
    pub items: usize,
    pub applicable: Applicable,
    pub stt_cer: Measured<CharErrors>,
    pub final_cer: Measured<CharErrors>,
    /// 단어 오류율(WER). 기록 지표다.
    pub stt_wer: Measured<WordErrors>,
    pub final_wer: Measured<WordErrors>,
    pub term_accuracy: StageMeasured,
    pub over_restoration: Measured<Ratio>,
    pub tone_retention: Measured<Ratio>,
    /// 말투 등급 유지율에서 짝 없이 입력의 대표 등급과 비교한 결과 문장 / 채점한 결과 문장.
    pub tone_unpaired: Measured<Ratio>,
    pub ending_retention: Measured<Ratio>,
    /// 폴백으로 처리된 발화 / 폴백 여부를 아는 발화.
    pub fallback: Measured<Ratio>,
    /// 꼬리 지연을 잰 모든 발화(폴백 포함). 기록용이다.
    pub tail_latency_ms: Option<Latency>,
    /// 정상 경로의 꼬리 지연: 폴백 없이 처리된 발화(LLM 첫 제공자가 처리했거나, 건너뛰었거나, LLM 단계가
    /// 없음)만. 성공 기준(p90 2초 이하)은 이 값에 건다 — 폴백 발화는 `budget_ms` 만 보장하고 폴백 비율을
    /// 따로 잰다(providers.md 「체인과 폴백」).
    pub tail_latency_normal_ms: Option<Latency>,
    /// LLM 체인에 걸린 시간(체인을 부른 발화만).
    pub llm_ms: Option<Latency>,
    /// 출력 검사에 걸린 응답이 있었던 발화 / 응답이 검사까지 간 발화. 출력 검사 오탐을 사람이 셀 때의
    /// 모수다(evaluation.md 「지표」 출력 검사 오탐). 제공자가 검사 전에 낸 `invalid_output`(거절·잘림·빈 응답 등)은
    /// 응답이 검사까지 가지 않아 분자·분모 어디에도 없다 — 시도의 `detail` 로 본다.
    pub guard_flagged: Measured<Ratio>,
}

impl Aggregate {
    pub fn from_items<'a>(items: impl IntoIterator<Item = &'a ItemResult>) -> Self {
        Self::from_items_in(items, Applicable::default())
    }

    /// [`Aggregate::from_items`] 에 해당하는 지표를 준다.
    pub fn from_items_in<'a>(
        items: impl IntoIterator<Item = &'a ItemResult>,
        applicable: Applicable,
    ) -> Self {
        let mut agg = Aggregate {
            applicable,
            ..Aggregate::default()
        };
        let mut latencies = Vec::new();
        let mut normal = Vec::new();
        let mut llm_ms = Vec::new();
        for item in items {
            let m = &item.metrics;
            agg.items += 1;
            agg.stt_cer.add(m.stt_cer);
            agg.final_cer.add(m.final_cer);
            agg.stt_wer.add(m.stt_wer);
            agg.final_wer.add(m.final_wer);
            agg.term_accuracy.stt.add(m.term_accuracy.stt);
            agg.term_accuracy.replaced.add(m.term_accuracy.replaced);
            agg.term_accuracy.final_text.add(m.term_accuracy.final_text);
            agg.over_restoration.add(m.over_restoration);
            agg.tone_retention.add(m.tone_retention);
            agg.tone_unpaired.add(m.tone_unpaired);
            agg.ending_retention.add(m.ending_retention);
            agg.fallback
                .add(item.fallback.map(|f| Ratio::new(usize::from(f), 1)));
            latencies.extend(item.tail_latency_ms);
            if item.fallback != Some(true) {
                normal.extend(item.tail_latency_ms);
            }
            if let Some(llm) = item.run.as_ref().and_then(|r| r.llm.as_ref()) {
                llm_ms.extend(llm.elapsed_ms);
                agg.guard_flagged.add(
                    llm.guard_flagged()
                        .map(|flagged| Ratio::new(usize::from(flagged), 1)),
                );
            }
        }
        agg.tail_latency_ms = Latency::of(&latencies);
        agg.tail_latency_normal_ms = Latency::of(&normal);
        agg.llm_ms = Latency::of(&llm_ms);
        agg
    }

    /// 지표 표의 행. `summary.md`, 비교, CLI 출력이 같은 행 정의를 쓴다.
    pub fn rows(&self) -> Vec<MetricRow> {
        let rate = |key, label, m: Measured<Ratio>, target| MetricRow {
            key,
            label,
            value: m.value.rate(),
            unit: Unit::Rate,
            items: m.items,
            target,
            applicable: true,
        };
        let cer = |key, label, m: Measured<CharErrors>| MetricRow {
            key,
            label,
            value: m.value.rate(),
            unit: Unit::Rate,
            items: m.items,
            target: "-",
            applicable: true,
        };
        let a = self.applicable;
        let only = |applicable: bool, row: MetricRow| {
            if applicable {
                row
            } else {
                MetricRow {
                    value: None,
                    items: 0,
                    applicable: false,
                    ..row
                }
            }
        };
        let latency =
            |key, label, of: Option<Latency>, pick: fn(&Latency) -> u64, target| MetricRow {
                key,
                label,
                value: of.as_ref().map(|l| pick(l) as f64),
                unit: Unit::Millis,
                items: of.map_or(0, |l| l.items),
                target,
                applicable: true,
            };
        let t = &self.term_accuracy;
        vec![
            cer("stt_cer", "STT CER", self.stt_cer),
            cer("final_cer", "최종 CER", self.final_cer),
            only(
                a.word_errors,
                MetricRow {
                    target: "기록",
                    ..cer("stt_wer", "STT WER", self.stt_wer)
                },
            ),
            only(
                a.word_errors,
                MetricRow {
                    target: "기록",
                    ..cer("final_wer", "최종 WER", self.final_wer)
                },
            ),
            rate("term_accuracy_stt", "영어 용어 정확도 (STT)", t.stt, "-"),
            rate(
                "term_accuracy_replaced",
                "영어 용어 정확도 (치환 후)",
                t.replaced,
                "-",
            ),
            rate(
                "term_accuracy_final",
                "영어 용어 정확도 (최종)",
                t.final_text,
                "95% 이상",
            ),
            only(
                a.over_restoration,
                rate(
                    "over_restoration",
                    "과잉 복원율",
                    self.over_restoration,
                    "0%",
                ),
            ),
            only(
                a.tone,
                rate(
                    "tone_retention",
                    "말투 등급 유지율",
                    self.tone_retention,
                    "98% 이상",
                ),
            ),
            only(
                a.tone,
                rate(
                    "tone_unpaired",
                    "말투 짝 없는 결과 문장",
                    self.tone_unpaired,
                    "기록",
                ),
            ),
            only(
                a.tone,
                rate(
                    "ending_retention",
                    "종결 어미 유지율",
                    self.ending_retention,
                    "기록",
                ),
            ),
            rate("fallback_rate", "폴백 비율", self.fallback, "기록"),
            rate(
                "guard_flagged",
                "출력 검사에 걸린 발화",
                self.guard_flagged,
                "기록",
            ),
            latency(
                "tail_latency_p50",
                "꼬리 지연 p50 (정상 경로)",
                self.tail_latency_normal_ms,
                |l| l.p50,
                "-",
            ),
            latency(
                "tail_latency_p90",
                "꼬리 지연 p90 (정상 경로)",
                self.tail_latency_normal_ms,
                |l| l.p90,
                "2초 이하",
            ),
            latency(
                "tail_latency_all_p50",
                "꼬리 지연 p50 (폴백 포함)",
                self.tail_latency_ms,
                |l| l.p50,
                "기록",
            ),
            latency(
                "tail_latency_all_p90",
                "꼬리 지연 p90 (폴백 포함)",
                self.tail_latency_ms,
                |l| l.p90,
                "기록",
            ),
            latency("llm_ms_p50", "LLM 지연 p50", self.llm_ms, |l| l.p50, "-"),
            latency("llm_ms_p90", "LLM 지연 p90", self.llm_ms, |l| l.p90, "-"),
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    /// 0~1 비율.
    Rate,
    /// 밀리초.
    Millis,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MetricRow {
    pub key: &'static str,
    pub label: &'static str,
    pub value: Option<f64>,
    pub unit: Unit,
    pub items: usize,
    pub target: &'static str,
    /// 거짓이면 이 실행에 해당 없는 지표다(값은 `None`, 발화 수 0).
    pub applicable: bool,
}

/// 해당 없는 지표의 값 칸.
pub const NOT_APPLICABLE: &str = "해당 없음";

impl MetricRow {
    pub fn format_value(&self) -> String {
        if !self.applicable {
            return NOT_APPLICABLE.to_owned();
        }
        format_value(self.value, self.unit)
    }
}

pub(crate) fn format_value(value: Option<f64>, unit: Unit) -> String {
    match (value, unit) {
        (None, _) => "-".to_owned(),
        (Some(v), Unit::Rate) => format!("{:.1}%", v * 100.0),
        (Some(v), Unit::Millis) => format!("{v:.0} ms"),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WorstItem {
    pub id: String,
    pub mic: Mic,
    pub category: String,
    pub final_cer: f64,
}

/// 실행 하나의 요약.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Summary {
    pub metrics: Aggregate,
    pub by_category: BTreeMap<String, Aggregate>,
    /// 최종 CER 이 높은 순, 최대 [`WORST_ITEMS`] 개.
    pub worst_final_cer: Vec<WorstItem>,
    /// 답변·요약 실패인지 사람이 확인할 후보.
    pub review_candidates: Vec<ItemKey>,
}

impl Summary {
    pub fn from_items(items: &[ItemResult]) -> Self {
        Self::from_items_in(items, Applicable::default())
    }

    /// [`Summary::from_items`] 에 해당하는 지표를 준다(범주별 표에도 같게 건다).
    pub fn from_items_in(items: &[ItemResult], applicable: Applicable) -> Self {
        let mut grouped: BTreeMap<&str, Vec<&ItemResult>> = BTreeMap::new();
        for item in items {
            grouped.entry(&item.category).or_default().push(item);
        }
        let by_category = grouped
            .into_iter()
            .map(|(category, items)| {
                (
                    category.to_owned(),
                    Aggregate::from_items_in(items, applicable),
                )
            })
            .collect();

        let mut worst: Vec<WorstItem> = items
            .iter()
            .filter_map(|item| {
                let rate = item.metrics.final_cer?.rate()?;
                Some(WorstItem {
                    id: item.id.clone(),
                    mic: item.mic,
                    category: item.category.clone(),
                    final_cer: rate,
                })
            })
            .collect();
        worst.sort_by(|a, b| {
            b.final_cer
                .total_cmp(&a.final_cer)
                .then_with(|| a.id.cmp(&b.id))
                .then_with(|| a.mic.cmp(&b.mic))
        });
        worst.truncate(WORST_ITEMS);

        Summary {
            metrics: Aggregate::from_items_in(items, applicable),
            by_category,
            worst_final_cer: worst,
            review_candidates: items
                .iter()
                .filter(|item| item.metrics.review_candidate)
                .map(ItemResult::key)
                .collect(),
        }
    }
}

/// 마이크별 요약. 목표는 기준 마이크(builtin) 결과로 판단하고 USB 는 같은 지표를 참고로 따로 낸다
/// (evaluation.md 「마이크 비교」). 두 마이크를 한 표로 합치면 목표와 나란히 놓인 값이 기준 마이크
/// 값이 아니게 된다.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunSummary {
    /// 고른 마이크마다 하나. 출력이 없는 마이크도 빈 요약으로 둔다.
    pub mics: BTreeMap<Mic, Summary>,
}

impl RunSummary {
    pub fn from_items(items: &[ItemResult], mics: MicFilter) -> Self {
        Self::from_items_in(items, mics, Applicable::default())
    }

    /// [`RunSummary::from_items`] 에 해당하는 지표([`crate::Scoring::applicable`])를 준다.
    pub fn from_items_in(items: &[ItemResult], mics: MicFilter, applicable: Applicable) -> Self {
        let mics = [Mic::Builtin, Mic::Usb]
            .into_iter()
            .filter(|&m| mics.includes(m))
            .map(|m| {
                let of_mic: Vec<ItemResult> =
                    items.iter().filter(|i| i.mic == m).cloned().collect();
                (m, Summary::from_items_in(&of_mic, applicable))
            })
            .collect();
        Self { mics }
    }

    /// 채점한 발화 수(마이크 합).
    pub fn items(&self) -> usize {
        self.mics.values().map(|s| s.metrics.items).sum()
    }
}

/// 마이크가 판단 기준인지(목표를 적용하는지).
pub(crate) fn mic_role(mic: Mic) -> &'static str {
    match mic {
        Mic::Builtin => "기준",
        Mic::Usb => "참고",
    }
}
