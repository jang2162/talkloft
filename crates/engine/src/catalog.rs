//! 실행 파일에 넣은 STT 모델 카탈로그(models.md 「카탈로그」, D-22).
//!
//! 원본은 `crates/engine/catalog/catalog.json` 이고 `catalog/generate.py` 가 Handy 카탈로그에서 만든다.
//! 앱은 실행 중에 카탈로그를 네트워크로 받아 오지 않는다(구현 안내 규칙 11).

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

const CATALOG_JSON: &str = include_str!("../catalog/catalog.json");

/// 카탈로그 전체.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    pub catalog_version: u32,
    pub source: CatalogSource,
    pub models: Vec<CatalogModel>,
}

/// 카탈로그를 만든 원본. 재현용 기록이다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogSource {
    pub handy_commit: String,
    pub handy_catalog_generated_at: String,
}

/// 모델 하나. `id` 는 설정(D-09)의 `stt.providers.*.model` 에 쓰는 이름이다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogModel {
    pub id: String,
    pub name: String,
    /// Hugging Face 저장소.
    pub repo: String,
    /// 받을 리비전. 브랜치가 아니라 커밋 해시 전체다.
    pub revision: String,
    pub license: String,
    pub languages: Vec<String>,
    pub capabilities: CatalogCapabilities,
    /// 첫 실행 추천(D-05, 기본은 D-44). 추천하지 않는 모델은 `None`.
    pub recommended: Option<Recommended>,
    pub default_quant: String,
    pub files: Vec<ModelFile>,
}

/// 카탈로그가 적어 둔 기능. 실제 지원 여부는 모델을 올린 뒤 엔진이 다시 확인한다
/// ([`crate::EngineCapabilities`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogCapabilities {
    pub vocabulary: bool,
    pub context_prompt: bool,
}

/// models.md 「카탈로그」 의 기본 / 저사양 / 실험.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Recommended {
    Default,
    LowSpec,
    Experimental,
}

/// 양자화별 파일. 크기와 sha256 이 맞아야 쓴다(규칙 12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelFile {
    pub quant: String,
    pub filename: String,
    pub size_bytes: u64,
    pub sha256: String,
}

impl Catalog {
    /// 실행 파일에 넣은 카탈로그.
    pub fn builtin() -> &'static Catalog {
        static CATALOG: OnceLock<Catalog> = OnceLock::new();
        CATALOG.get_or_init(|| {
            serde_json::from_str(CATALOG_JSON).expect("built-in catalog.json is valid")
        })
    }

    pub fn model(&self, id: &str) -> Option<&CatalogModel> {
        self.models.iter().find(|m| m.id == id)
    }
}

impl CatalogModel {
    /// `quant` 이 `None` 이면 기본 양자화.
    pub fn file(&self, quant: Option<&str>) -> Option<&ModelFile> {
        let quant = quant.unwrap_or(&self.default_quant);
        self.files.iter().find(|f| f.quant == quant)
    }

    pub fn quants(&self) -> impl Iterator<Item = &str> {
        self.files.iter().map(|f| f.quant.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_hex(value: &str, len: usize) -> bool {
        value.len() == len
            && value
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    }

    #[test]
    fn builtin_catalog_has_the_three_designed_models() {
        let ids: Vec<_> = Catalog::builtin()
            .models
            .iter()
            .map(|m| m.id.as_str())
            .collect();
        assert_eq!(
            ids,
            ["whisper-large-v3-turbo", "Qwen3-ASR-1.7B", "whisper-small"]
        );
    }

    /// D-44 「결정」: Qwen3-ASR-1.7B 가 기본, whisper-small 이 저사양, whisper-large-v3-turbo 는 추천 없음.
    #[test]
    fn recommended_follows_d44() {
        let recommended: Vec<_> = Catalog::builtin()
            .models
            .iter()
            .map(|m| (m.id.as_str(), m.recommended))
            .collect();
        assert_eq!(
            recommended,
            [
                ("whisper-large-v3-turbo", None),
                ("Qwen3-ASR-1.7B", Some(Recommended::Default)),
                ("whisper-small", Some(Recommended::LowSpec)),
            ]
        );
    }

    /// 규칙 12: 커밋으로 고정한 리비전, 해시가 있는 파일만.
    #[test]
    fn every_file_is_pinned_and_hashed() {
        let catalog = Catalog::builtin();
        assert!(is_hex(&catalog.source.handy_commit, 40));
        for model in &catalog.models {
            assert!(
                is_hex(&model.revision, 40),
                "{}: {}",
                model.id,
                model.revision
            );
            assert!(!model.files.is_empty(), "{}", model.id);
            for file in &model.files {
                assert!(is_hex(&file.sha256, 64), "{}: {}", model.id, file.filename);
                assert!(file.size_bytes > 0, "{}: {}", model.id, file.filename);
                assert!(file.filename.ends_with(".gguf"), "{}", file.filename);
                assert!(!file.filename.contains(['/', '\\']), "{}", file.filename);
            }
            assert!(
                model.file(None).is_some(),
                "{}: no default quant file",
                model.id
            );
            assert!(
                model.languages.iter().any(|l| l == "ko"),
                "{}: no ko",
                model.id
            );
        }
    }

    /// models.md 표의 Q8_0 크기(886 MB, 2.19 GB, 270 MB).
    #[test]
    fn default_files_match_the_designed_sizes() {
        let size = |id: &str| {
            Catalog::builtin()
                .model(id)
                .unwrap()
                .file(None)
                .unwrap()
                .size_bytes
        };
        assert_eq!(size("whisper-large-v3-turbo"), 886_381_760);
        assert_eq!(size("Qwen3-ASR-1.7B"), 2_185_030_624);
        assert_eq!(size("whisper-small"), 269_751_136);
        for model in &Catalog::builtin().models {
            assert_eq!(model.default_quant, "Q8_0");
        }
    }

    #[test]
    fn file_lookup_by_quant() {
        let small = Catalog::builtin().model("whisper-small").unwrap();
        assert_eq!(
            small.file(Some("Q4_K_M")).unwrap().filename,
            "whisper-small-Q4_K_M.gguf"
        );
        assert!(small.file(Some("Q9")).is_none());
        assert!(Catalog::builtin().model("whisper-tiny").is_none());
    }
}
