//! 단계별 출력 입력(JSONL). STT·LLM 을 돌리지 않고 이미 있는 단계별 텍스트를 채점할 때 쓴다.
//!
//! 한 줄 형식은 `items.jsonl` 한 줄의 부분집합이다. 그래서 이전 실행의 `items.jsonl` 을 그대로
//! 넣어 다시 채점할 수 있다(정답을 고쳤거나 지표가 바뀌었을 때). 모르는 키는 무시한다.

use std::path::Path;

use serde::{Deserialize, Serialize};
use talkloft_core::Sensitive;

use crate::error::{EvalError, redact_serde_message};
use crate::manifest::Mic;
use crate::record::ItemRun;

#[derive(Debug, Clone, Deserialize)]
pub struct StageOutputs {
    pub id: String,
    #[serde(default = "builtin")]
    pub mic: Mic,
    #[serde(default)]
    pub texts: StageTexts,
    /// `raw` 나 두 번째 이후 제공자로 처리됐는지. 모르면 `None`.
    #[serde(default)]
    pub fallback: Option<bool>,
    /// 오디오 끝부터 최종 텍스트까지(실시간 재생 모드).
    #[serde(default)]
    pub tail_latency_ms: Option<u64>,
    /// 오디오부터 돌린 실행의 기록. 이전 실행의 `items.jsonl` 을 다시 채점할 때 그대로 넘긴다.
    #[serde(default)]
    pub run: Option<ItemRun>,
}

fn builtin() -> Mic {
    Mic::Builtin
}

/// 단계별 텍스트. 그 단계를 돌리지 않았으면 `None` 이고 그 단계 지표도 재지 않는다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageTexts {
    /// STT 출력(조각을 이어 붙인 원문).
    #[serde(default, with = "crate::sensitive_serde")]
    pub stt: Option<Sensitive<String>>,
    /// 사전 치환 후 텍스트. LLM 입력이다.
    #[serde(default, with = "crate::sensitive_serde")]
    pub replaced: Option<Sensitive<String>>,
    /// 최종 출력.
    #[serde(rename = "final", default, with = "crate::sensitive_serde")]
    pub final_text: Option<Sensitive<String>>,
}

pub fn read_stage_outputs(path: &Path) -> Result<Vec<StageOutputs>, EvalError> {
    let text = std::fs::read_to_string(path).map_err(|e| EvalError::io(path, e))?;
    parse_stage_outputs(&text)
}

/// 빈 줄은 건너뛴다. 오류에는 줄 번호만 싣는다.
pub fn parse_stage_outputs(text: &str) -> Result<Vec<StageOutputs>, EvalError> {
    parse_jsonl(text)
}

pub(crate) fn parse_jsonl<T: serde::de::DeserializeOwned>(text: &str) -> Result<Vec<T>, EvalError> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(i, line)| {
            serde_json::from_str(line).map_err(|e| EvalError::Jsonl {
                line: i + 1,
                // 문법 오류 메시지는 위치만 싣는다. 값을 싣는 것은 형식(Data) 오류다.
                message: match e.classify() {
                    serde_json::error::Category::Data => redact_serde_message(&e.to_string()),
                    _ => e.to_string(),
                },
            })
        })
        .collect()
}
