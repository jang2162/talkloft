//! 매니페스트 읽기 시험 (evaluation.md 「매니페스트」).

use std::path::PathBuf;

use talkloft_eval::{Manifest, ManifestError, Mic, Split, SplitFilter};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn reads_repository_manifest() {
    let manifest = Manifest::load(&repo_root().join("eval/manifest.yaml")).unwrap();
    assert_eq!(manifest.version, 1);
    let item = manifest.get("code-001").unwrap();
    assert_eq!(item.category, "ai_coding_question");
    assert_eq!(item.profile, "ai_coding");
    assert_eq!(item.split, Split::Dev);
    assert_eq!(item.audio_file(Mic::Builtin), Some("code-001.builtin.wav"));
    assert_eq!(item.audio_file(Mic::Usb), Some("code-001.usb.wav"));
    // 녹음 전이라 정답이 비어 있다(null).
    assert_eq!(item.duration_ms, None);
    assert!(item.verbatim.is_none());
    assert!(item.expected.is_none());
    assert_eq!(item.terms, ["React", "useEffect"]);
    assert!(item.keep_korean.is_empty());
    assert_eq!(item.note.as_deref(), Some("답변 함정"));
}

/// 설계 문서의 예시 블록을 그대로 읽는다. 문서가 바뀌면 이 시험이 형식 차이를 잡는다.
#[test]
fn reads_design_example() {
    let doc =
        std::fs::read_to_string(repo_root().join("docs/guides/design/evaluation.md")).unwrap();
    let section = &doc[doc.find("## 매니페스트").unwrap()..];
    let start = section.find("```yaml\n").unwrap() + "```yaml\n".len();
    let block = &section[start..start + section[start..].find("```").unwrap()];

    let manifest = Manifest::parse(block).unwrap();
    let item = manifest.get("code-001").unwrap();
    assert_eq!(item.duration_ms, Some(5200));
    assert_eq!(
        item.verbatim.as_ref().unwrap().expose(),
        "음 그 React에서 useEffect 의존성 배열 어 빼먹으면 어떻게 돼"
    );
    assert_eq!(
        item.expected.as_ref().unwrap().expose(),
        "React에서 useEffect 의존성 배열을 빼먹으면 어떻게 돼?"
    );
    // 정답 문장은 Debug 로 새지 않는다(규칙 3).
    let debug = format!("{item:?}");
    assert!(!debug.contains("의존성"), "leaked: {debug}");
}

const MINIMAL: &str = "\
version: 1
items:
  - id: a
    category: c
    profile: p
    split: dev
    audio: { builtin: a.builtin.wav }
  - id: b
    category: c
    profile: p
    split: holdout
    audio: { builtin: b.builtin.wav }
";

#[test]
fn optional_fields_default_and_split_filter() {
    let manifest = Manifest::parse(MINIMAL).unwrap();
    let a = manifest.get("a").unwrap();
    assert_eq!(a.audio_file(Mic::Usb), None);
    assert!(a.terms.is_empty() && a.keep_korean.is_empty() && a.note.is_none());

    let ids = |f| {
        manifest
            .select(f)
            .map(|i| i.id.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(SplitFilter::Dev), ["a"]);
    assert_eq!(ids(SplitFilter::Holdout), ["b"]);
    assert_eq!(ids(SplitFilter::All), ["a", "b"]);
}

fn parse_err(text: &str) -> ManifestError {
    Manifest::parse(text).unwrap_err()
}

#[test]
fn rejects_unknown_key_with_path() {
    // 오타 난 키를 모른 척 넘기면 그 발화의 과잉 복원율이 조용히 0이 된다.
    let err =
        parse_err(&MINIMAL.replace("split: holdout", "split: holdout\n    keep_koran: [서버]"));
    let message = err.to_string();
    assert!(message.contains("items[1]"), "{message}");
    assert!(message.contains("keep_koran"), "{message}");
}

#[test]
fn rejects_bad_split_with_path() {
    let err = parse_err(&MINIMAL.replace("split: holdout", "split: test"));
    let message = err.to_string();
    assert!(message.contains("items[1].split"), "{message}");
}

#[test]
fn type_error_does_not_leak_value() {
    // 정답 칸을 한 줄 밀려 쓰면 문장이 숫자 칸에 들어간다. 그 문장이 오류에 실리면 안 된다.
    let err = parse_err(&MINIMAL.replace(
        "split: holdout",
        "split: holdout\n    duration_ms: 카나리아-3 정답 문장",
    ));
    let message = err.to_string();
    assert!(message.contains("items[1].duration_ms"), "{message}");
    assert!(message.contains("invalid type: string"), "{message}");
    assert!(!message.contains("카나리아"), "{message}");
    // 열거형의 모르는 값도 지운다.
    let err = parse_err(&MINIMAL.replace("split: holdout", "split: 카나리아-4"));
    assert!(!err.to_string().contains("카나리아"), "{err}");
}

#[test]
fn rejects_missing_builtin_audio() {
    let err = parse_err(&MINIMAL.replace(
        "audio: { builtin: b.builtin.wav }",
        "audio: { usb: b.usb.wav }",
    ));
    assert!(err.to_string().contains("items[1].audio"), "{err}");
}

#[test]
fn rejects_duplicate_id() {
    let err = parse_err(&MINIMAL.replace("id: b", "id: a"));
    assert!(
        matches!(err, ManifestError::DuplicateId(ref id) if id == "a"),
        "{err}"
    );
}

#[test]
fn rejects_other_versions() {
    let err = parse_err(&MINIMAL.replace("version: 1", "version: 2"));
    assert!(matches!(err, ManifestError::UnsupportedVersion(2)), "{err}");
}

#[test]
fn syntax_error_has_line() {
    let err = parse_err("version: 1\nitems: a: b\n");
    assert!(matches!(err, ManifestError::Syntax { .. }), "{err}");
    assert!(err.to_string().contains("2줄"), "{err}");
}

#[test]
fn load_reports_missing_file_path() {
    let err = Manifest::load(std::path::Path::new("/nonexistent/manifest.yaml")).unwrap_err();
    assert!(
        err.to_string().contains("/nonexistent/manifest.yaml"),
        "{err}"
    );
}
