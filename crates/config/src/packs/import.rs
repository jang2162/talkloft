//! 파일로 가져오는 팩(D-76 「어디서 받는가」, 작업 C). 읽기·검증은 [`super::parse_pack`] 그대로이고, 여기는 가져오기 전에
//! 사람에게 보일 미리보기와 설정 DB 에 둔 본문을 다시 읽는 일을 한다. 쓰기는 쓰기 경로(`talkloft-host`)가 한다.
//!
//! 팩의 규칙 줄은 정리 프롬프트의 시스템 줄에 그대로 들어간다(D-76 「안전」). 그래서 미리보기는 메타데이터와 항목 수에
//! 더해 **언어 층 전문**(바탕 칸과 혼용 칸마다의 언어 자리 줄·스타일 뒤 줄·예시)을 싣는다.

use std::fmt::Write as _;
use std::path::Path;

use serde::Serialize;

use super::{LanguagePack, PackExample, PackPrompt, PackSource, find, limits, parse_pack};
use crate::diagnostic::Diagnostic;

/// 가져오면 무엇을 갈아 끼우는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Replaces {
    /// 같은 `id` 의 가져온 팩이 이미 있다. 가져오면 그것을 바꾼다.
    Imported { revision: u32 },
    /// 같은 `id` 의 내장 팩이 있다. 가져오면 이 기기에서 그것 대신 쓴다(D-76 「어디서 받는가」).
    Bundled { revision: u32 },
}

/// 팩 전체(바탕 칸 + 모든 혼용 칸)의 항목 수.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct PackCounts {
    pub vocabulary: usize,
    pub replacements: usize,
    /// 언어 자리 줄(`prompt.rules`).
    pub rules: usize,
    /// 스타일 뒤 줄(모든 스타일 합).
    pub style_rules: usize,
    pub common_examples: usize,
    /// 스타일 예시(모든 스타일 합).
    pub style_examples: usize,
    pub tests: usize,
}

/// 언어 층 한 칸(바탕 칸이나 혼용 칸 하나)의 프롬프트 글 전문.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LayerSection {
    /// 혼용 칸이면 그 언어 코드. 바탕 칸은 `None`.
    pub mixed: Option<String>,
    /// `<RULES>` 의 언어 자리에 들어갈 줄.
    pub rules: Vec<String>,
    /// 내장 스타일 이름 → 그 스타일 규칙 뒤에 붙는 줄. 빈 스타일은 뺀다.
    pub style_rules: Vec<(String, Vec<String>)>,
    /// `common` 이나 내장 스타일 이름 → 예시. 빈 것은 뺀다.
    pub examples: Vec<(String, Vec<PackExample>)>,
}

/// 가져오기 미리보기(D-76 「어디서 받는가」: 팩 메타데이터, 사전 항목 수, 조립될 프롬프트 언어 층 전문).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackPreview {
    pub pack: LanguagePack,
    pub replaces: Option<Replaces>,
    /// 같은 본문의 가져온 팩이 이미 있다(가져와도 바뀌는 것이 없다).
    pub unchanged: bool,
    pub counts: PackCounts,
    pub sections: Vec<LayerSection>,
}

/// 가져올 팩 파일을 읽고 검증해 미리보기를 만든다. `imported` 는 이 기기에 이미 가져온 팩이다. 오류는
/// [`parse_pack`] 의 진단 그대로다(위치·키 경로). 글이 [`limits::FILE_BYTES`] 를 넘으면 YAML 을 읽지도 않는다.
pub fn preview_file(
    imported: &[LanguagePack],
    path: &Path,
    text: &str,
) -> Result<PackPreview, Vec<Diagnostic>> {
    if let Some(error) = too_large(path, text.len() as u64) {
        return Err(vec![error]);
    }
    let pack = parse_pack(path, text)?;
    Ok(preview(imported, pack))
}

/// 검증한 팩의 미리보기.
pub fn preview(imported: &[LanguagePack], pack: LanguagePack) -> PackPreview {
    let (replaces, unchanged) = match find(imported, &pack.id) {
        Some((old, PackSource::Imported)) => (
            Some(Replaces::Imported {
                revision: old.revision,
            }),
            *old == pack,
        ),
        Some((old, _)) => (
            Some(Replaces::Bundled {
                revision: old.revision,
            }),
            false,
        ),
        None => (None, false),
    };
    let mut sections = vec![section(None, &pack.prompt)];
    sections.extend(
        pack.mixed
            .iter()
            .map(|(code, mixed)| section(Some(code.clone()), &mixed.prompt)),
    );
    PackPreview {
        counts: counts(&pack),
        replaces,
        unchanged,
        sections,
        pack,
    }
}

/// 파일 크기가 [`limits::FILE_BYTES`] 를 넘으면 그 진단. CLI 는 파일을 열기 전에 메타데이터의 크기로 부른다.
pub fn too_large(path: &Path, bytes: u64) -> Option<Diagnostic> {
    (bytes > limits::FILE_BYTES).then(|| Diagnostic {
        severity: crate::diagnostic::Severity::Error,
        kind: crate::diagnostic::DiagnosticKind::General,
        file: path.to_path_buf(),
        location: None,
        path: crate::diagnostic::KeyPath::root(),
        message: format!(
            "팩 파일이 {} 바이트입니다. 가져오는 팩은 {} 바이트까지입니다",
            bytes,
            limits::FILE_BYTES
        ),
    })
}

fn section(mixed: Option<String>, prompt: &PackPrompt) -> LayerSection {
    LayerSection {
        mixed,
        rules: prompt.rules.clone(),
        style_rules: prompt
            .style_rules
            .entries()
            .into_iter()
            .filter(|(_, lines)| !lines.is_empty())
            .map(|(style, lines)| (style.to_owned(), lines.clone()))
            .collect(),
        examples: std::iter::once(("common", &prompt.examples.common))
            .chain(prompt.examples.styles())
            .filter(|(_, examples)| !examples.is_empty())
            .map(|(scope, examples)| (scope.to_owned(), examples.clone()))
            .collect(),
    }
}

fn counts(pack: &LanguagePack) -> PackCounts {
    let mut counts = PackCounts {
        tests: pack.tests.replacements.len(),
        ..PackCounts::default()
    };
    let prompts = std::iter::once((&pack.prompt, &pack.dictionary))
        .chain(pack.mixed.values().map(|m| (&m.prompt, &m.dictionary)));
    for (prompt, dictionary) in prompts {
        counts.vocabulary += dictionary.vocabulary.len();
        counts.replacements += dictionary.replacements.len();
        counts.rules += prompt.rules.len();
        counts.style_rules += prompt
            .style_rules
            .entries()
            .iter()
            .map(|(_, l)| l.len())
            .sum::<usize>();
        counts.common_examples += prompt.examples.common.len();
        counts.style_examples += prompt
            .examples
            .styles()
            .iter()
            .map(|(_, e)| e.len())
            .sum::<usize>();
    }
    counts
}

/// 언어 층 전문을 사람이 읽는 글로. 언어 자리 줄은 정리 프롬프트에 들어가는 꼴(`- <줄>`) 그대로 쓴다. 화면 언어와
/// 무관한 구조 글(영어 제목)이다 — CLI 가 그대로 찍고, 데스크톱 화면은 [`LayerSection`] 을 제 문구로 그린다.
pub fn layer_text(sections: &[LayerSection]) -> String {
    let mut out = String::new();
    for section in sections {
        match &section.mixed {
            None => out.push_str("[base]\n"),
            Some(code) => {
                let _ = writeln!(out, "[mixed: {code}]");
            }
        }
        if !section.rules.is_empty() {
            out.push_str("rules (language slot of <RULES>):\n");
            for line in &section.rules {
                let _ = writeln!(out, "- {line}");
            }
        }
        for (style, lines) in &section.style_rules {
            let _ = writeln!(out, "style rules ({style}):");
            for line in lines {
                let _ = writeln!(out, "- {line}");
            }
        }
        for (scope, examples) in &section.examples {
            let _ = writeln!(out, "examples ({scope}):");
            for example in examples {
                let _ = writeln!(out, "  input: {}", example.input);
                let _ = writeln!(out, "  output: {}", example.output);
            }
        }
        out.push('\n');
    }
    out
}

/// 설정 DB 에 둔 본문(`language_pack.body`, 팩 값의 JSON)을 다시 읽는다. JSON 은 YAML 이라 [`parse_pack`] 을 그대로 지나
/// 가져올 때와 같은 검증(모르는 키·한도·`format` 판)을 받는다. `id` 는 행의 키와 같아야 한다.
pub fn parse_stored(id: &str, body: &str) -> Result<LanguagePack, Vec<Diagnostic>> {
    let path = format!("language_pack/{id}");
    let pack = parse_pack(Path::new(&path), body)?;
    if pack.id != id {
        return Err(vec![Diagnostic {
            severity: crate::diagnostic::Severity::Error,
            kind: crate::diagnostic::DiagnosticKind::General,
            file: path.into(),
            location: None,
            path: crate::diagnostic::KeyPath::root().key("id"),
            message: "본문의 `id`가 행의 `id`와 다릅니다".to_owned(),
        }]);
    }
    Ok(pack)
}

/// 설정 DB 에 쓸 본문. [`parse_stored`] 가 다시 읽는 꼴이다.
pub fn stored_body(pack: &LanguagePack) -> String {
    serde_json::to_string(pack).expect("팩 값은 JSON 으로 바뀐다")
}
