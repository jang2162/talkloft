//! 매니페스트 읽기 시험 (evaluation.md 「매니페스트」).

use std::collections::HashSet;
use std::path::PathBuf;

use talkloft_eval::{Manifest, ManifestError, Mic, Split, SplitFilter};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// 카드(`eval/cards.md`)가 평가 세트의 구성을 정한다: 50장, ID 가 겹치지 않고 holdout 10장(evaluation.md 「구성」).
#[test]
fn cards_define_fifty_items_with_ten_holdout() {
    let cards = read_cards(&repo_root().join("eval/cards.md"));
    assert_eq!(cards.len(), 50, "카드 50장");
    let ids: Vec<&str> = cards.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids.iter().collect::<HashSet<_>>().len(),
        ids.len(),
        "ID 가 겹친다"
    );
    let holdout = cards.iter().filter(|c| c.split == Split::Holdout).count();
    assert_eq!(holdout, 10, "holdout 10장(evaluation.md 「구성」)");
}

/// 저장소의 예시 매니페스트(`eval/manifest.example.yaml`, D-83)는 읽히고, 항목은 카드에 있는 ID 를 카드 순서대로 쓰며
/// 카드에서 정해진 것(범주·프로필·split·녹음 파일 이름)이 카드와 같다. 예시를 복사해 채우는 사람이 형식을 그대로 받는다.
#[test]
fn example_manifest_follows_the_cards() {
    let manifest = Manifest::load(&repo_root().join("eval/manifest.example.yaml")).unwrap();
    assert_eq!(manifest.version, 1);
    assert!(!manifest.items.is_empty(), "예시가 비었다");
    let cards = read_cards(&repo_root().join("eval/cards.md"));
    let positions: Vec<usize> = manifest
        .items
        .iter()
        .map(|item| {
            cards
                .iter()
                .position(|c| c.id == item.id)
                .unwrap_or_else(|| panic!("{} 는 카드에 없다", item.id))
        })
        .collect();
    assert!(
        positions.windows(2).all(|w| w[0] < w[1]),
        "예시 항목은 카드 순서를 따른다"
    );
    for item in &manifest.items {
        let card = cards.iter().find(|c| c.id == item.id).unwrap();
        check_card_fields(item, card);
        assert!(
            item.verbatim.is_some() && item.expected.is_some(),
            "{} 예시는 정답을 채워 보인다",
            item.id
        );
    }
}

/// 개인 평가 매니페스트(`eval/manifest.yaml`, 저장소에 없음 — D-83)가 카드 50장과 맞는지 본다. 그 파일이 있는 기기에서
/// `cargo test -p talkloft-eval -- --ignored private_manifest` 로 돌린다. 형식만 보고 정답(`duration_ms`·`verbatim`·
/// `expected`)과 `terms`·`audio.usb` 값은 단언하지 않는다 — 녹음하며 사람이 채우고 고치는 값이다.
#[test]
#[ignore = "needs the private eval/manifest.yaml (D-83)"]
fn private_manifest_matches_the_cards() {
    let manifest = Manifest::load(&repo_root().join("eval/manifest.yaml")).unwrap();
    assert_eq!(manifest.version, 1);
    let cards = read_cards(&repo_root().join("eval/cards.md"));
    let ids: Vec<&str> = manifest.items.iter().map(|i| i.id.as_str()).collect();
    let card_ids: Vec<&str> = cards.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, card_ids, "매니페스트 항목은 카드 순서 그대로다");
    for (item, card) in manifest.items.iter().zip(&cards) {
        check_card_fields(item, card);
    }
}

/// 합성 시험 픽스처(`eval/fixtures/synthetic-manifest.yaml`)는 읽히고 모든 항목에 정답이 있다. ffi·host 의 동등
/// 시험이 이 파일의 `verbatim`·`expected` 를 가짜 STT·LLM 의 답으로 쓴다.
#[test]
fn synthetic_fixture_has_answers_for_every_item() {
    let manifest =
        Manifest::load(&repo_root().join("eval/fixtures/synthetic-manifest.yaml")).unwrap();
    assert!(manifest.items.len() >= 10, "{}", manifest.items.len());
    for item in &manifest.items {
        assert!(
            item.verbatim.is_some() && item.expected.is_some(),
            "{}",
            item.id
        );
        assert!(
            ["ai_coding", "messenger", "document"].contains(&item.profile.as_str()),
            "{} 는 기본 프로필을 쓴다",
            item.id
        );
    }
}

/// 카드에서 정해진 칸이 매니페스트 항목과 같은지 본다.
fn check_card_fields(item: &talkloft_eval::ManifestItem, card: &Card) {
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
    assert!(matches!(err, ManifestError::NotFound { .. }), "{err:?}");
    let message = err.to_string();
    assert!(message.contains("/nonexistent/manifest.yaml"), "{message}");
    // 개인 매니페스트는 저장소에 없다(D-83). 어디에 두고 무엇을 보고 만드는지 알린다.
    assert!(message.contains("eval/manifest.example.yaml"), "{message}");
    assert!(message.contains("--manifest"), "{message}");
}
