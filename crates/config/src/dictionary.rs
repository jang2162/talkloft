//! `dictionary.yaml` 타입. 형식은 docs/guides/design/config.md 「dictionary.yaml」.
//! 치환 적용은 talkloft-core가 한다.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::packs::{DEFAULT_MIXED, DEFAULT_PRIMARY};
use crate::version::CURRENT_VERSION;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct Dictionary {
    pub version: u32,
    /// 받아쓰기 언어 고르기와 팩 사전 끄기(D-76). 설정 DB 에서는 사전 몫의 문서 행 `language` 다.
    pub language: DictionaryLanguage,
    /// STT 용어 힌트(Whisper 제외, D-39)와 LLM 프롬프트에 함께 쓰는 목록. 앞쪽이 우선이다.
    pub vocabulary: Vec<String>,
    /// 사전 치환. STT 출력에 적용한다.
    pub replacements: Vec<Replacement>,
}

impl Default for Dictionary {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            language: DictionaryLanguage::default(),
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

/// `dictionary.yaml` 의 `language:`(D-76 「설정: 고르기와 켜고 끄기」). 프로필은 `primary`·`mixed` 만 덮어쓴다
/// ([`crate::profiles::ProfileLanguage`]).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct DictionaryLanguage {
    /// 주 언어 팩 `id`. 한 발화에 쓰는 팩은 이것 하나다.
    pub primary: String,
    /// 혼용 언어 0~2개, 고른 순서. 주 언어 팩의 `mixed` 칸에 있는 것만 쓸 수 있다.
    pub mixed: Vec<String>,
    /// 거짓이면 팩의 용어·치환을 쓰지 않는다(프롬프트 언어 층은 그대로).
    pub pack_dictionary: bool,
    /// 쓰지 않을 팩 항목의 자연 키. 팩에 없는 키는 쓰이지 않을 뿐 오류가 아니다.
    pub hide: PackHide,
}

impl Default for DictionaryLanguage {
    fn default() -> Self {
        Self {
            primary: DEFAULT_PRIMARY.to_owned(),
            mixed: DEFAULT_MIXED
                .iter()
                .map(|code| (*code).to_owned())
                .collect(),
            pack_dictionary: true,
            hide: PackHide::default(),
        }
    }
}

/// 끈 팩 항목: 용어 문자열과 치환 `match`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct PackHide {
    pub vocabulary: Vec<String>,
    pub replacements: Vec<String>,
}
