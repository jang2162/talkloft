//! 발화별 채점. 매니페스트의 정답과 단계별 출력을 맞대어 지표를 낸다.

use std::collections::{HashMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::EvalError;
use crate::manifest::{Manifest, ManifestItem, Mic, MicFilter, Split, SplitFilter};
use crate::metrics::{
    CharErrors, Ratio, WordErrors, char_errors, ending_retention, over_restoration, term_accuracy,
    tone_retention, word_errors,
};
use crate::outputs::{StageOutputs, StageTexts};
use crate::record::ItemRun;
use crate::summary::Applicable;
use crate::tone::{ToneClassifier, pair_sentences};

/// 최종 CER 이 이것을 넘으면 답변·요약 실패인지 사람이 확인할 후보로 올린다
/// (evaluation.md 「지표」 답변·요약 실패).
pub const REVIEW_CER_THRESHOLD: f64 = 0.3;

/// 채점 단위. 같은 발화라도 마이크마다 따로 채점한다.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ItemKey {
    pub id: String,
    pub mic: Mic,
}

impl ItemKey {
    pub fn new(id: impl Into<String>, mic: Mic) -> Self {
        Self { id: id.into(), mic }
    }
}

impl fmt::Display for ItemKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.id, self.mic)
    }
}

/// `items.jsonl` 한 줄.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemResult {
    pub id: String,
    pub mic: Mic,
    pub category: String,
    pub profile: String,
    pub split: Split,
    pub texts: StageTexts,
    pub metrics: ItemMetrics,
    #[serde(default)]
    pub fallback: Option<bool>,
    #[serde(default)]
    pub tail_latency_ms: Option<u64>,
    /// 오디오부터 돌렸을 때만 있다(조각별 시간, 제공자, 출력 검사 결과).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<ItemRun>,
}

impl ItemResult {
    pub fn key(&self) -> ItemKey {
        ItemKey::new(self.id.clone(), self.mic)
    }
}

/// 발화 하나의 지표. 필요한 정답이나 단계 출력이 없으면 `None`(재지 않음).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ItemMetrics {
    /// STT 출력 대 `verbatim`.
    pub stt_cer: Option<CharErrors>,
    /// 최종 출력 대 `expected`.
    pub final_cer: Option<CharErrors>,
    /// STT 출력 대 `verbatim` 의 단어 오류. 띄어 쓰는 언어의 팩으로 채점할 때만 잰다(D-76 「평가」). 재지 않은
    /// 실행(한국어)의 `items.jsonl` 에는 칸이 없다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stt_wer: Option<WordErrors>,
    /// 최종 출력 대 `expected` 의 단어 오류. `stt_wer` 와 같은 때만 잰다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_wer: Option<WordErrors>,
    pub term_accuracy: StageRatios,
    /// 최종 출력에서 `keep_korean` 이 영어로 바뀐 수.
    pub over_restoration: Option<Ratio>,
    /// 사전 치환 후(LLM 입력) 대 최종 출력. 말투 분류기가 없으면 `None`.
    pub tone_retention: Option<Ratio>,
    /// 말투 등급 유지율에서 짝이 없어 입력의 대표 등급과 비교한 결과 문장 / 채점한 결과 문장.
    /// 말투 분류기가 없으면 `None`.
    pub tone_unpaired: Option<Ratio>,
    /// `expected` 대 최종 출력. 말투 분류기가 없으면 `None`.
    pub ending_retention: Option<Ratio>,
    /// 최종 CER 이 [`REVIEW_CER_THRESHOLD`] 를 넘었다.
    pub review_candidate: bool,
}

/// 단계별 용어 정확도.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageRatios {
    pub stt: Option<Ratio>,
    pub replaced: Option<Ratio>,
    #[serde(rename = "final")]
    pub final_text: Option<Ratio>,
}

/// 매니페스트 발화 하나를 채점한다. `word_errors` 면 단어 오류(WER)도 잰다.
pub fn score_item(
    item: &ManifestItem,
    outputs: StageOutputs,
    classifier: Option<&dyn ToneClassifier>,
    word_errors_on: bool,
) -> ItemResult {
    let texts = outputs.texts;
    let stt = texts.stt.as_ref().map(|t| t.expose().as_str());
    let replaced = texts.replaced.as_ref().map(|t| t.expose().as_str());
    let final_text = texts.final_text.as_ref().map(|t| t.expose().as_str());
    let verbatim = item.verbatim.as_ref().map(|t| t.expose().as_str());
    let expected = item.expected.as_ref().map(|t| t.expose().as_str());

    let final_cer = expected.zip(final_text).map(|(r, h)| char_errors(r, h));
    let tone = classifier
        .zip(replaced.zip(final_text))
        .map(|(c, (i, o))| tone_retention(&c.compare(i, o), &pair_sentences(i, o)));
    let metrics = ItemMetrics {
        stt_cer: verbatim.zip(stt).map(|(r, h)| char_errors(r, h)),
        final_cer,
        stt_wer: verbatim
            .zip(stt)
            .filter(|_| word_errors_on)
            .map(|(r, h)| word_errors(r, h)),
        final_wer: expected
            .zip(final_text)
            .filter(|_| word_errors_on)
            .map(|(r, h)| word_errors(r, h)),
        term_accuracy: StageRatios {
            stt: stt.map(|t| term_accuracy(t, &item.terms)),
            replaced: replaced.map(|t| term_accuracy(t, &item.terms)),
            final_text: final_text.map(|t| term_accuracy(t, &item.terms)),
        },
        over_restoration: final_text.map(|t| over_restoration(t, &item.keep_korean)),
        tone_retention: tone.map(|(kept, _)| kept),
        tone_unpaired: tone.map(|(_, unpaired)| unpaired),
        ending_retention: classifier
            .zip(expected.zip(final_text))
            .map(|(c, (e, o))| ending_retention(&c.compare(e, o))),
        review_candidate: final_cer
            .and_then(|e| e.rate())
            .is_some_and(|rate| rate > REVIEW_CER_THRESHOLD),
    };

    ItemResult {
        id: item.id.clone(),
        mic: outputs.mic,
        category: item.category.clone(),
        profile: item.profile.clone(),
        split: item.split,
        texts,
        metrics,
        fallback: outputs.fallback,
        tail_latency_ms: outputs.tail_latency_ms,
        run: outputs.run,
    }
}

/// 채점 결과 묶음.
#[derive(Debug, Clone)]
pub struct Scoring {
    /// 매니페스트 순서, 같은 발화 안에서는 builtin → usb.
    pub items: Vec<ItemResult>,
    /// 고른 split·마이크에 녹음이 있는데 출력이 없는 것.
    pub missing: Vec<ItemKey>,
    /// 고른 split·마이크 밖이라 건너뛴 출력 줄 수.
    pub skipped: usize,
    /// 이 채점에서 해당하는 지표. 요약 표가 해당 없는 지표를 「해당 없음」으로 낸다([`RunSummary::from_items_in`]).
    ///
    /// [`RunSummary::from_items_in`]: crate::RunSummary::from_items_in
    pub applicable: Applicable,
}

/// 단계별 출력을 매니페스트와 맞대어 채점한다.
///
/// 매니페스트에 없는 발화 ID 는 오류다(오타면 그 발화가 조용히 빠진다). 같은 발화·마이크가 두 번
/// 나와도 오류다.
pub fn score_outputs(
    manifest: &Manifest,
    outputs: Vec<StageOutputs>,
    split: SplitFilter,
    mic: MicFilter,
    classifier: Option<&dyn ToneClassifier>,
) -> Result<Scoring, EvalError> {
    score_outputs_in(
        manifest,
        outputs,
        split,
        mic,
        classifier,
        Applicable::default(),
    )
}

/// [`score_outputs`] 에 지표 범위를 준다(언어 팩, D-76 「평가」). `applicable.tone` 이 거짓이면 분류기를 붙이지
/// 않고(말투 방식 `none`), `applicable.word_errors` 면 WER 을 잰다. 과잉 복원율은 고른 split 의 어느 발화에도
/// `keep_korean` 이 없으면 해당 없음이다.
pub fn score_outputs_in(
    manifest: &Manifest,
    outputs: Vec<StageOutputs>,
    split: SplitFilter,
    mic: MicFilter,
    classifier: Option<&dyn ToneClassifier>,
    applicable: Applicable,
) -> Result<Scoring, EvalError> {
    let classifier = classifier.filter(|_| applicable.tone);
    let applicable = Applicable {
        over_restoration: applicable.over_restoration
            && manifest
                .select(split)
                .any(|item| !item.keep_korean.is_empty()),
        ..applicable
    };
    let mut by_key: HashMap<ItemKey, StageOutputs> = HashMap::new();
    let mut skipped = 0;
    let mut seen = HashSet::new();
    for output in outputs {
        let key = ItemKey::new(output.id.clone(), output.mic);
        if !seen.insert(key.clone()) {
            return Err(EvalError::DuplicateOutput(key));
        }
        let item = manifest
            .get(&output.id)
            .ok_or_else(|| EvalError::UnknownItem(output.id.clone()))?;
        if split.includes(item.split) && mic.includes(output.mic) {
            by_key.insert(key, output);
        } else {
            skipped += 1;
        }
    }

    let mut items = Vec::new();
    let mut missing = Vec::new();
    for item in manifest.select(split) {
        for m in [Mic::Builtin, Mic::Usb] {
            if !mic.includes(m) {
                continue;
            }
            let key = ItemKey::new(item.id.clone(), m);
            match by_key.remove(&key) {
                Some(output) => {
                    items.push(score_item(item, output, classifier, applicable.word_errors))
                }
                // 그 마이크 녹음이 없는 발화는 출력이 없는 게 정상이다.
                None if item.audio_file(m).is_some() => missing.push(key),
                None => {}
            }
        }
    }
    Ok(Scoring {
        items,
        missing,
        skipped,
        applicable,
    })
}
