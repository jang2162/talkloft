//! `dictionary.yaml` 타입. 형식은 docs/guides/design/config.md 「dictionary.yaml」.
//! 치환 적용은 talkloft-core가 한다.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::version::CURRENT_VERSION;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct Dictionary {
    pub version: u32,
    /// STT 용어 힌트(Whisper 제외, D-39)와 LLM 프롬프트에 함께 쓰는 목록. 앞쪽이 우선이다.
    pub vocabulary: Vec<String>,
    /// 사전 치환. STT 출력에 적용한다.
    pub replacements: Vec<Replacement>,
}

impl Default for Dictionary {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            vocabulary: Vec::new(),
            replacements: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct Replacement {
    /// 찾을 문자열. 2단계 동기화의 자연 키다.
    #[serde(rename = "match")]
    pub pattern: String,
    pub to: String,
    /// `true`면 `pattern`을 Rust `regex` 문법으로 읽는다. 컴파일에 실패한 규칙은 건너뛰고 경고한다.
    #[serde(default)]
    pub regex: bool,
    /// 뒤에 붙은 한국어 조사·복수 접미사 `들`·`하다` 활용형을 살려 둔 채 치환한다.
    /// `false`면 뒤가 단어 경계일 때만 치환한다.
    #[serde(default = "yes")]
    pub particles: bool,
}

fn yes() -> bool {
    true
}
