//! `talkloft settings export·import·history·undo` 를 실행 파일로 끝까지 돌리는 시험(config.md 「CLI가 설정을 읽는
//! 자리」). 설정 DB는 앱 대신 `common::settings_db` 가 만든다 — CLI 는 만들지 않는다.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use common::Sandbox;
use serde_json::{Value, json};
use talkloft_store::{SettingsSnapshot, SettingsStore};

struct Home {
    sandbox: Sandbox,
}

impl Home {
    fn new() -> Self {
        Self {
            sandbox: Sandbox::new(),
        }
    }

    fn path(&self) -> &Path {
        self.sandbox.path()
    }

    fn data_dir(&self) -> PathBuf {
        self.path().join("data")
    }

    fn db(&self) -> PathBuf {
        SettingsStore::path_in(self.data_dir())
    }

    fn with_db(self) -> Self {
        common::settings_db(&self.data_dir(), &[]);
        self
    }

    fn talkloft(&self, args: &[&str]) -> Output {
        let data_dir = self.data_dir();
        let mut all = vec!["settings"];
        all.extend_from_slice(args);
        all.extend(["--data-dir", data_dir.to_str().unwrap()]);
        self.sandbox
            .command()
            .args(&all)
            .current_dir(self.path())
            .output()
            .unwrap()
    }

    fn rows(&self) -> SettingsSnapshot {
        SettingsStore::open_read_only(self.db())
            .unwrap()
            .read_all()
            .unwrap()
    }

    fn vocabulary(&self) -> Vec<String> {
        self.rows()
            .vocabulary_terms
            .into_iter()
            .map(|r| r.term)
            .collect()
    }
}

fn stdout(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8(o.stderr.clone()).unwrap()
}

fn ok(o: &Output) -> String {
    assert!(o.status.success(), "stderr: {}", stderr(o));
    stdout(o)
}

fn json_of(o: &Output) -> Value {
    serde_json::from_str(&ok(o)).unwrap_or_else(|e| panic!("{e}: {}", stdout(o)))
}

fn dictionary(dir: &Path, vocabulary: &str) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let path = dir.join("dictionary.yaml");
    fs::write(
        &path,
        format!("version: 1\nvocabulary: [{vocabulary}]\nreplacements: []\n"),
    )
    .unwrap();
    path
}

// --- 설정 DB가 없거나 읽지 못할 때 -----------------------------------------------------

/// `--data-dir` 을 받으면 CLI 로그도 그 폴더의 `logs/` 에 쓴다. 기본 데이터 폴더가 있어도 거기에는 쓰지 않는다 —
/// 임시 폴더로 돌린 명령이 실제 데이터 폴더에 로그를 남기지 않게.
#[test]
fn logs_go_to_the_given_data_dir_not_the_default_one() {
    let home = Home::new().with_db();
    let default = home.sandbox.data_dir();
    fs::create_dir_all(&default).unwrap();
    ok(&home.talkloft(&["export", "--output", "out"]));
    let logs = |dir: &Path| -> Vec<String> {
        fs::read_dir(dir.join("logs"))
            .map(|entries| {
                entries
                    .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    };
    let given = logs(&home.data_dir());
    assert!(
        given.iter().any(|name| name.starts_with("cli-")),
        "받은 데이터 폴더에 CLI 로그가 없다: {given:?}"
    );
    assert_eq!(
        logs(&default),
        Vec::<String>::new(),
        "기본 데이터 폴더에 썼다"
    );
}

#[test]
fn every_subcommand_refuses_a_missing_db_without_creating_it() {
    let home = Home::new();
    let file = dictionary(&home.path().join("in"), "Tauri");
    for args in [
        vec!["export", "--output", "out"],
        vec!["import", file.to_str().unwrap()],
        vec!["import", file.to_str().unwrap(), "--yes"],
        vec!["history"],
        vec!["undo", "01JAAAAAAAAAAAAAAAAAAAAAAA"],
    ] {
        let out = home.talkloft(&args);
        assert!(!out.status.success(), "{args:?}");
        assert!(
            stderr(&out).contains("설정 DB가 없습니다"),
            "{args:?}: {}",
            stderr(&out)
        );
    }
    assert!(!home.db().exists());
}

#[test]
fn import_and_undo_refuse_an_unreadable_db_but_export_and_history_still_work() {
    let home = Home::new().with_db();
    // 다른 판 실행 파일이 검증을 거치지 않고 쓴 값: 같은 판이지만 내용 오류.
    let mut store = SettingsStore::open_existing(home.db()).unwrap();
    store
        .write("01JAAAAAAAAAAAAAAAAAAAAAAA".parse().unwrap(), |w| {
            w.put_document("config", r#"{"stt":{"default":"ghost"}}"#)
        })
        .unwrap();
    drop(store);
    let before = home.rows();
    let file = dictionary(&home.path().join("in"), "Tauri");

    for args in [
        vec!["import", file.to_str().unwrap(), "--yes"],
        vec!["undo", "01JAAAAAAAAAAAAAAAAAAAAAAA", "--yes"],
    ] {
        let out = home.talkloft(&args);
        assert!(!out.status.success(), "{args:?}");
        let err = stderr(&out);
        assert!(err.contains("내용 오류") && err.contains("거부"), "{err}");
    }
    assert_eq!(home.rows(), before);

    // 복구용 내보내기: 저장된 값 그대로 쓰고, 오류 키 경로를 함께 보인다.
    let out = home.talkloft(&["export", "--output", "out"]);
    ok(&out);
    let config = fs::read_to_string(home.path().join("out/config.yaml")).unwrap();
    assert!(config.contains("default: ghost"), "{config}");
    assert!(stderr(&out).contains("stt.default"), "{}", stderr(&out));
    ok(&home.talkloft(&["history"]));
}

#[test]
fn a_newer_db_is_left_alone_and_the_message_says_to_update() {
    let home = Home::new().with_db();
    rusqlite::Connection::open(home.db())
        .unwrap()
        .pragma_update(None, "user_version", 99)
        .unwrap();
    let out = home.talkloft(&["export", "--output", "out"]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("newer"), "{}", stderr(&out));
    assert!(!home.path().join("out").exists());
}

// --- export ----------------------------------------------------------------------------

#[test]
fn export_writes_stored_values_and_refuses_to_overwrite_anything() {
    let home = Home::new().with_db();
    let value = json_of(&home.talkloft(&["export", "--output", "out", "--json"]));
    let files: Vec<String> = value["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap().to_owned())
        .collect();
    assert!(
        files.iter().any(|f| f.ends_with("config.yaml")),
        "{files:?}"
    );
    assert!(files.iter().any(|f| f.ends_with("profiles.yaml")));
    assert_eq!(value["valid"], true);
    let config = fs::read_to_string(home.path().join("out/config.yaml")).unwrap();
    assert!(
        config.starts_with("# yaml-language-server: $schema=config.schema.json\n"),
        "{config}"
    );
    assert!(config.contains("\n# talkloft config.yaml"), "{config}");
    // 저장하지 않은 앱 기본값은 주석 줄이다.
    assert!(config.contains("# "), "{config}");

    // 하나라도 있으면 아무것도 쓰지 않는다.
    let before = fs::read_to_string(home.path().join("out/config.yaml")).unwrap();
    fs::remove_file(home.path().join("out/profiles.yaml")).unwrap();
    let out = home.talkloft(&["export", "--output", "out"]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("아무것도 저장하지 않았습니다"),
        "{}",
        stderr(&out)
    );
    assert!(!home.path().join("out/profiles.yaml").exists());
    assert_eq!(
        fs::read_to_string(home.path().join("out/config.yaml")).unwrap(),
        before
    );

    // 고른 몫만.
    ok(&home.talkloft(&["export", "--output", "only", "--only", "dictionary"]));
    let names: Vec<_> = fs::read_dir(home.path().join("only"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["dictionary.yaml"]);
    assert!(
        !home
            .talkloft(&["export", "-o", "x", "--only", "nope"])
            .status
            .success()
    );
}

/// `settings schema` 는 설정 DB 없이 돈다(타입에서 만든다). 내보낸 YAML 맨 위의 `$schema` 줄이 같은 폴더에 쓴 스키마
/// 파일을 가리킨다.
#[test]
fn schema_writes_files_the_exported_yaml_points_to_without_reading_settings() {
    let bare = Home::new();
    let value = json_of(&bare.talkloft(&["schema", "--output", "out", "--json"]));
    let mut files: Vec<String> = value["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            let path = PathBuf::from(f.as_str().unwrap());
            let rel = path.strip_prefix(bare.path()).unwrap_or(&path).to_owned();
            rel.to_string_lossy().replace('\\', "/")
        })
        .collect();
    files.sort();
    assert_eq!(
        files,
        [
            "out/config.schema.json",
            "out/dictionary.schema.json",
            "out/profiles.schema.json",
            "out/prompts/examples.schema.json",
            "out/prompts/styles.schema.json",
        ]
    );
    for file in &files {
        let schema: Value =
            serde_json::from_str(&fs::read_to_string(bare.path().join(file)).unwrap()).unwrap();
        assert!(
            schema["title"].as_str().unwrap().starts_with("talkloft "),
            "{file}"
        );
    }
    // 설정 DB도 데이터 폴더도 만들지 않는다.
    assert!(!bare.data_dir().exists());

    // 하나라도 있으면 아무것도 쓰지 않는다.
    fs::remove_file(bare.path().join("out/profiles.schema.json")).unwrap();
    let out = bare.talkloft(&["schema", "--output", "out"]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("아무것도 저장하지 않았습니다"),
        "{}",
        stderr(&out)
    );
    assert!(!bare.path().join("out/profiles.schema.json").exists());

    // 내보낸 몫 파일과 같은 폴더에 쓰면 머리의 `$schema` 가 그 파일을 가리킨다.
    let home = Home::new().with_db();
    ok(&home.talkloft(&["export", "--output", "out"]));
    ok(&home.talkloft(&["schema", "--output", "out"]));
    let mut checked = 0;
    for part in ["config.yaml", "profiles.yaml", "dictionary.yaml"] {
        let yaml = home.path().join("out").join(part);
        let Ok(text) = fs::read_to_string(&yaml) else {
            continue;
        };
        checked += 1;
        let first = text.lines().next().unwrap();
        let schema = first
            .strip_prefix("# yaml-language-server: $schema=")
            .unwrap_or_else(|| panic!("{part}: {first}"));
        assert!(
            yaml.parent().unwrap().join(schema).is_file(),
            "{part}: {schema}"
        );
    }
    assert!(checked >= 2, "내보낸 YAML 이 없다");
}

#[test]
fn export_reads_a_db_moved_aside_by_reset() {
    let home = Home::new().with_db();
    ok(&home.talkloft(&[
        "import",
        dictionary(&home.path().join("in"), "Moved")
            .to_str()
            .unwrap(),
        "--yes",
    ]));
    let moved = SettingsStore::move_aside(home.db()).unwrap();
    let out = home.talkloft(&["export", "--output", "out", "--db", moved.to_str().unwrap()]);
    ok(&out);
    let dictionary = fs::read_to_string(home.path().join("out/dictionary.yaml")).unwrap();
    assert!(dictionary.contains("Moved"), "{dictionary}");
}

// --- import ----------------------------------------------------------------------------

#[test]
fn import_without_yes_only_previews_and_with_yes_writes_one_change() {
    let home = Home::new().with_db();
    let before = home.rows();
    let file = dictionary(&home.path().join("in"), "Tauri, React");

    let preview = ok(&home.talkloft(&["import", file.to_str().unwrap()]));
    // 새 설정 DB 의 사용자 사전은 비어 있다(D-76) — 둘 다 새로 더한다.
    assert!(preview.contains("dictionary.yaml: 추가 2"), "{preview}");
    assert!(preview.contains("용어 추가: Tauri, React"), "{preview}");
    assert!(preview.contains("--yes"), "{preview}");
    assert_eq!(home.rows(), before, "미리보기는 쓰지 않는다");

    let value = json_of(&home.talkloft(&["import", file.to_str().unwrap(), "--yes", "--json"]));
    assert_eq!(value["written"], true);
    assert_eq!(value["change"]["source"], "import");
    assert_eq!(value["change"]["kinds"], json!(["dictionary"]));
    assert_eq!(home.vocabulary(), ["Tauri", "React"]);
    let history = json_of(&home.talkloft(&["history", "--json"]));
    assert_eq!(history["changes"].as_array().unwrap().len(), 1);
}

#[test]
fn import_preview_shows_a_reordered_list() {
    let home = Home::new().with_db();
    common::put_phase1_dictionary(&home.data_dir());
    let current = home.vocabulary();
    assert!(current.len() >= 2);
    let mut reversed = current.clone();
    reversed.reverse();
    let file = dictionary(&home.path().join("in"), &reversed.join(", "));
    let preview = ok(&home.talkloft(&["import", file.to_str().unwrap()]));
    // 용어는 같고 순서만 바뀌었다(이 파일에 없는 치환 규칙은 지움으로 센다). 순서 바뀜은 수에 넣지 않고 따로 보인다.
    assert!(
        preview.contains("dictionary.yaml: 추가 0, 변경됨 0,"),
        "{preview}"
    );
    assert!(preview.contains(", 순서 변경됨\n"), "{preview}");
    assert!(preview.contains("용어 순서 변경됨"), "{preview}");
    let value = json_of(&home.talkloft(&["import", file.to_str().unwrap(), "--json"]));
    assert_eq!(value["preview"][0]["reordered"], true);
}

#[test]
fn an_invalid_import_names_the_file_and_line_and_writes_nothing() {
    let home = Home::new().with_db();
    let before = home.rows();
    let dir = home.path().join("in");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("profiles.yaml"),
        "version: 1\ndefault: ghost\nprofiles: []\n",
    )
    .unwrap();
    let out = home.talkloft(&["import", dir.to_str().unwrap(), "--yes"]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("profiles.yaml"), "{}", stderr(&out));
    assert_eq!(home.rows(), before);
}

/// 기본 config.yaml 의 단축키 줄을 바꾼 파일을 `dir` 에 쓴다.
fn config_with_hotkeys(dir: &Path, record: &str, paste_last: &str, profiles: &str) -> PathBuf {
    let text = talkloft_config::defaults::default_text(
        talkloft_config::FileKind::Config,
        talkloft_config::Platform::MacOs,
    )
    .unwrap()
    .replace("    keys: right_option", &format!("    keys: {record}"))
    .replace("  paste_last: null", &format!("  paste_last: {paste_last}"))
    .replace(
        "  edit_selection: null",
        &format!("  edit_selection: null\n  profiles:\n{profiles}"),
    );
    fs::create_dir_all(dir).unwrap();
    let path = dir.join("config.yaml");
    fs::write(&path, text).unwrap();
    path
}

/// 꼴 밖 릴레이 ID 가 든 백업을 가져오면 미리보기(`--yes` 없음)부터 그 키와 할 일을 보이고 쓰지 않는다. 쓰기 경로도
/// 거절한다(host `new_relay_id_problems`). 꼴 안의 ID 로 고치면 들어간다.
#[test]
fn import_refuses_a_new_relay_id_outside_the_shape_and_says_what_to_do() {
    let home = Home::new().with_db();
    let before = home.rows();
    let backup = |dir: &str, id: &str| {
        let mut text = talkloft_config::defaults::default_text(
            talkloft_config::FileKind::Config,
            talkloft_config::Platform::MacOs,
        )
        .unwrap()
        .to_string();
        text.push_str(&format!(
            "pipeline:\n  relays:\n    {id}:\n      base_url: https://relay.example.ts.net\n      token: keychain:relay-{id}\n"
        ));
        let dir = home.path().join(dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.yaml");
        fs::write(&path, text).unwrap();
        path
    };
    let file = backup("odd", "Home");
    for args in [vec!["import"], vec!["import", "--yes"]] {
        let mut args = args;
        args.insert(1, file.to_str().unwrap());
        let out = home.talkloft(&args);
        assert!(!out.status.success(), "{args:?}");
        let err = stderr(&out);
        assert!(err.contains("error: pipeline.relays.Home:"), "{err}");
        assert!(err.contains("가져온 설정이 없습니다"), "{err}");
        assert!(err.contains("다시 가져오세요"), "{err}");
        assert_eq!(home.rows(), before);
    }
    let file = backup("fixed", "home");
    let out = home.talkloft(&["import", file.to_str().unwrap(), "--yes"]);
    assert!(out.status.success(), "{}", stderr(&out));
}

/// D-36: 늘 등록되는 단축키(프로필 단축키 포함)에 입력 키를 넣는 가져오기는 그 키 경로와 이유를 보이고 쓰지 않는다.
#[test]
fn import_refuses_typing_keys_for_always_registered_hotkeys() {
    let home = Home::new().with_db();
    let before = home.rows();
    let file = config_with_hotkeys(
        &home.path().join("in"),
        "a",
        "shift+a",
        "    ai_coding: space\n",
    );
    for args in [vec!["import"], vec!["import", "--yes"]] {
        let mut args = args;
        args.insert(1, file.to_str().unwrap());
        let out = home.talkloft(&args);
        assert!(!out.status.success(), "{args:?}");
        let err = stderr(&out);
        for path in [
            "hotkeys.record",
            "hotkeys.paste_last",
            "hotkeys.profiles.ai_coding",
        ] {
            assert!(
                err.contains(&format!("error: {path}: 수정 키")),
                "{path}: {err}"
            );
        }
        assert_eq!(home.rows(), before);
    }

    let file = config_with_hotkeys(
        &home.path().join("ok"),
        "f5",
        "ctrl+alt+space",
        "    ai_coding: right_cmd\n",
    );
    let value = json_of(&home.talkloft(&["import", file.to_str().unwrap(), "--yes", "--json"]));
    assert_eq!(value["change"]["kinds"], json!(["config"]));
    let config = home
        .rows()
        .documents
        .into_iter()
        .find(|d| d.name == "config")
        .unwrap();
    let body: Value = serde_json::from_str(config.body.expose()).unwrap();
    assert_eq!(body["hotkeys"]["record"]["keys"], "f5");
    assert_eq!(body["hotkeys"]["cancel"], "escape");
    assert_eq!(body["hotkeys"]["paste_last"], "ctrl+alt+space");
}

/// 다른 단축키에 져서 쓰지 않는 `preview_once` 는 설정 화면의 그 줄에 보이지만, CLI 에는 줄이 없으므로 경고로 알린다.
#[test]
fn import_warns_about_a_recording_key_that_is_not_used() {
    let home = Home::new().with_db();
    let file = config_with_hotkeys(&home.path().join("in"), "right_option", "null", "    {}");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.replace("  cancel: escape", "  cancel: tab")).unwrap();
    let file = file.to_str().unwrap();
    for args in [
        vec!["import", file, "--json"],
        vec!["import", file, "--yes", "--json"],
    ] {
        let value = json_of(&home.talkloft(&args));
        assert_eq!(
            value["warnings"][0]["path"], "hotkeys.preview_once",
            "{value}"
        );
    }
}

#[test]
fn merge_keeps_items_missing_from_the_file() {
    let home = Home::new().with_db();
    let before = home.vocabulary();
    let file = dictionary(&home.path().join("in"), "Tauri");
    ok(&home.talkloft(&["import", file.to_str().unwrap(), "--merge", "--yes"]));
    let mut expected = before.clone();
    expected.push("Tauri".into());
    assert_eq!(home.vocabulary(), expected);
}

#[test]
fn exported_files_import_back_without_changes() {
    let home = Home::new().with_db();
    ok(&home.talkloft(&["export", "--output", "out"]));
    let value = json_of(&home.talkloft(&[
        "import",
        home.path().join("out").to_str().unwrap(),
        "--json",
    ]));
    for part in value["preview"].as_array().unwrap() {
        assert_eq!(
            part["counts"],
            json!({ "added": 0, "changed": 0, "removed": 0 }),
            "{part}"
        );
        assert_eq!(part["reordered"], false, "{part}");
    }
}

// --- history·undo ----------------------------------------------------------------------

#[test]
fn undo_previews_then_restores_and_is_recorded() {
    let home = Home::new().with_db();
    let original = home.vocabulary();
    let file = dictionary(&home.path().join("in"), "OnlyThis");
    ok(&home.talkloft(&["import", file.to_str().unwrap(), "--yes"]));
    assert_eq!(home.vocabulary(), ["OnlyThis"]);
    let history = json_of(&home.talkloft(&["history", "--json"]));
    let id = history["changes"][0]["id"].as_str().unwrap().to_owned();
    let text = ok(&home.talkloft(&["history"]));
    assert!(
        text.contains(&id) && text.contains("import") && text.contains("dictionary"),
        "{text}"
    );

    let preview = ok(&home.talkloft(&["undo", &id]));
    assert!(preview.contains("용어 삭제: OnlyThis"), "{preview}");
    assert_eq!(home.vocabulary(), ["OnlyThis"], "미리보기는 쓰지 않는다");

    let value = json_of(&home.talkloft(&["undo", &id, "--yes", "--json"]));
    assert_eq!(value["change"]["source"], "undo");
    assert_eq!(home.vocabulary(), original);
    let history = json_of(&home.talkloft(&["history", "--json"]));
    assert_eq!(history["changes"].as_array().unwrap().len(), 2);

    let out = home.talkloft(&["undo", "01JBBBBBBBBBBBBBBBBBBBBBBB"]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("없습니다"), "{}", stderr(&out));
    assert!(!home.talkloft(&["undo", "not-an-id"]).status.success());
}
