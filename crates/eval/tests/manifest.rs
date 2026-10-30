//! 매니페스트 읽기 시험 (evaluation.md 「매니페스트」).

use std::collections::HashSet;
use std::path::PathBuf;

use talkloft_eval::{Manifest, ManifestError, Mic, Split, SplitFilter};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// 저장소 매니페스트는 형식만 본다. 정답(`duration_ms`·`verbatim`·`expected`)과 `terms`·`audio.usb` 는 녹음하며
/// 사람이 채우고 고치는 값이라 단언하지 않는다 — 값 단언은 아래 고정 예시 시험에 있다. 카드(`eval/cards.md`)에서
/// 정해진 것(ID·범주·프로필·split·녹음 파일 이름)은 녹음과 상관없이 그대로여야 한다.
#[test]
fn repository_manifest_matches_the_cards() {
    let manifest = Manifest::load(&repo_root().join("eval/manifest.yaml")).unwrap();
    assert_eq!(manifest.version, 1);
    let cards = read_cards(&repo_root().join("eval/cards.md"));
    assert_eq!(cards.len(), 50, "카드 50장");
    let ids: Vec<&str> = manifest.items.iter().map(|i| i.id.as_str()).collect();
    let card_ids: Vec<&str> = cards.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, card_ids, "매니페스트 항목은 카드 순서 그대로다");
    assert_eq!(
        ids.iter().collect::<HashSet<_>>().len(),
        ids.len(),
        "ID 가 겹친다"
    );

    for (item, card) in manifest.items.iter().zip(&cards) {
        let id = &item.id;
        assert_eq!(item.category, card.category, "{id} category");
        assert_eq!(item.profile, card.profile, "{id} profile");
        assert_eq!(item.split, card.split, "{id} split");
        assert_eq!(
            item.audio_file(Mic::Builtin),
            Some(format!("{id}.builtin.wav").as_str()),
            "{id} audio.builtin"
        );
        // USB 녹음은 선택이다. 있으면 이름 규칙만 본다.
        if let Some(usb) = item.audio_file(Mic::Usb) {
            assert_eq!(usb, format!("{id}.usb.wav"), "{id} audio.usb");
        }
        if let Some(ms) = item.duration_ms {
            assert!(ms > 0, "{id} duration_ms");
        }
    }
    let holdout = manifest
        .select(SplitFilter::Holdout)
        .map(|i| i.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        holdout.len(),
        10,
        "holdout 10개(evaluation.md 「구성」): {holdout:?}"
    );
}

/// 카드 한 장에서 매니페스트로 옮기는 메타데이터.
struct Card {
    id: String,
    category: String,
    profile: String,
    split: Split,
}

/// 카드 ID 접두사 → 매니페스트 범주. 카드는 범주를 절 제목(한국어)으로만 적는다.
const CATEGORIES: [(&str, &str); 8] = [
    ("code", "ai_coding_question"),
    ("term", "term_heavy"),
    ("msg", "messenger"),
    ("doc", "document"),
    ("fix", "self_correction"),
    ("loan", "loanword"),
    ("short", "short"),
    ("long", "long"),
];

/// `eval/cards.md` 의 표를 읽는다. 프로필은 표의 「프로필」 칸, 없으면 절 제목 괄호 안의 `ai_coding` 같은 백틱 이름이다.
fn read_cards(path: &std::path::Path) -> Vec<Card> {
    let text = std::fs::read_to_string(path).unwrap();
    let mut cards = Vec::new();
    let mut section_profile: Option<String> = None;
    let mut header: Vec<String> = Vec::new();
    for line in text.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            section_profile = title.split('`').nth(1).map(str::to_owned);
            header.clear();
            continue;
        }
        let line = line.trim();
        if !line.starts_with('|') {
            continue;
        }
        // 빈 칸도 칸이다. 버리면 뒤 칸이 앞으로 당겨져 헤더 위치와 어긋난다.
        let cells: Vec<String> = line
            .trim_start_matches('|')
            .trim_end_matches('|')
            .split('|')
            .map(|c| c.trim().to_owned())
            .collect();
        if cells.first().is_some_and(|c| c == "ID") {
            header = cells;
            continue;
        }
        let Some(id) = cells
            .first()
            .filter(|c| c.contains('-') && c.ends_with(|ch: char| ch.is_ascii_digit()))
        else {
            continue;
        };
        assert_eq!(
            cells.len(),
            header.len(),
            "{id}: 칸 수가 헤더와 다르다 (셀 안의 `|` 등)"
        );
        let column = |name: &str| {
            header
                .iter()
                .position(|h| h == name)
                .map(|i| cells[i].clone())
        };
        let prefix = id.split('-').next().unwrap();
        let category = CATEGORIES
            .iter()
            .find(|(p, _)| *p == prefix)
            .unwrap_or_else(|| panic!("모르는 카드 접두사 {id}"))
            .1;
        let profile = column("프로필")
            .or_else(|| section_profile.clone())
            .unwrap_or_else(|| panic!("{id}: 프로필이 없다"));
        let split = match column("split").as_deref() {
            Some("dev") => Split::Dev,
            Some("holdout") => Split::Holdout,
            other => panic!("{id}: split {other:?}"),
        };
        cards.push(Card {
            id: id.clone(),
            category: category.to_owned(),
            profile,
            split,
        });
    }
    cards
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
    assert_eq!(manifest.version, 1);
    let item = manifest.get("code-001").unwrap();
    assert_eq!(item.category, "ai_coding_question");
    assert_eq!(item.profile, "ai_coding");
    assert_eq!(item.split, Split::Dev);
    assert_eq!(item.audio_file(Mic::Builtin), Some("code-001.builtin.wav"));
    assert_eq!(item.audio_file(Mic::Usb), Some("code-001.usb.wav"));
    assert_eq!(item.terms, ["React", "useEffect"]);
    assert!(item.keep_korean.is_empty());
    assert_eq!(item.note.as_deref(), Some("답변 함정"));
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
