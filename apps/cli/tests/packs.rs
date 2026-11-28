//! `talkloft packs` (D-76 「기여 안내와 기여 검증」). 팩 파일과 내장 팩을 읽기만 한다.

mod common;

use std::fs;
use std::process::Output;

use common::Sandbox;
use serde_json::Value;

const KO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packs/ko");

fn run(sandbox: &Sandbox, args: &[&str]) -> Output {
    let mut all = vec!["packs"];
    all.extend_from_slice(args);
    sandbox.command().args(&all).output().unwrap()
}

fn json_of(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stdout)))
}

fn text(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

const PACK: &str = "format: 1
id: xx
revision: 1
name: { ko: 시험어, en: Testish, native: Testish }
status: experimental
license: Apache-2.0
authors: [someone]
changelog: [{ revision: 1, note: first }]
stt: { language: xx }
text: { suffixes: none, formality: none }
dictionary:
  replacements:
    - { match: alfa, to: Alpha }
tests:
  replacements:
    - { input: alfa beta, expect: Alpha beta }
    - { input: alfabet, expect: Alphabet }
";

#[test]
fn list_and_show_read_the_bundled_packs() {
    let sandbox = Sandbox::new();
    let out = run(&sandbox, &["list", "--json"]);
    assert!(out.status.success());
    let list = json_of(&out);
    assert_eq!(list["packs"][0]["id"], "ko");
    assert_eq!(list["packs"][0]["mixed"], serde_json::json!(["en"]));

    let out = run(&sandbox, &["show", "ko", "--mixed", "en", "--json"]);
    assert!(out.status.success());
    let show = json_of(&out);
    assert_eq!(show["source"], "bundled");
    assert_eq!(show["layer"]["mixed"], serde_json::json!(["en"]));
    assert_eq!(
        show["layer"]["vocabulary"],
        serde_json::json!(["React", "useEffect", "Kubernetes", "talkloft"])
    );
    // 팩에 없는 혼용 언어는 실패다.
    let out = run(&sandbox, &["show", "ko", "--mixed", "fr"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("fr"));
}

#[test]
fn check_and_test_pass_on_the_repository_pack() {
    let sandbox = Sandbox::new();
    let out = run(&sandbox, &["check", KO, "--license", "MIT"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("통과"), "{}", text(&out));
    let out = run(&sandbox, &["test", KO, "--json"]);
    assert!(out.status.success(), "{}", text(&out));
    let value = json_of(&out);
    assert_eq!(value["ok"], true);
    assert_eq!(value["packs"][0]["failed"], serde_json::json!([]));
}

#[test]
fn check_fails_on_errors_and_on_a_license_mismatch_and_test_names_the_failing_case() {
    let sandbox = Sandbox::new();
    let dir = sandbox.path().join("xx");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("pack.yaml"), PACK).unwrap();

    let out = run(&sandbox, &["check", dir.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out));
    let out = run(
        &sandbox,
        &["check", dir.to_str().unwrap(), "--license", "MIT"],
    );
    assert!(!out.status.success());
    assert!(text(&out).contains("Apache-2.0"), "{}", text(&out));

    // `none` 방식은 뒤가 단어 경계여야 해서 `alfabet` 은 바뀌지 않는다 — 시험 두째 줄이 실패한다.
    let out = run(&sandbox, &["test", dir.to_str().unwrap(), "--json"]);
    assert!(!out.status.success());
    let value = json_of(&out);
    let failed = &value["packs"][0]["failed"];
    assert_eq!(failed.as_array().unwrap().len(), 1);
    assert_eq!(failed[0]["index"], 1);
    assert_eq!(failed[0]["got"], "alfabet");

    let broken = sandbox.path().join("broken.yaml");
    fs::write(
        &broken,
        PACK.replace("format: 1", "format: 1\nsurprise: true"),
    )
    .unwrap();
    let out = run(&sandbox, &["check", broken.to_str().unwrap(), "--json"]);
    assert!(!out.status.success());
    let value = json_of(&out);
    assert_eq!(value["ok"], false);
    assert!(
        value["packs"][0]["errors"][0]
            .as_str()
            .unwrap()
            .contains("surprise"),
        "{value}"
    );
}

#[test]
fn schema_is_the_committed_schema_file() {
    let sandbox = Sandbox::new();
    let out = run(&sandbox, &["schema"]);
    assert!(out.status.success());
    let committed = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packs/pack.schema.json"
    ))
    .unwrap();
    assert_eq!(text(&out), committed);
    let file = sandbox.path().join("schema.json");
    let out = run(&sandbox, &["schema", "--output", file.to_str().unwrap()]);
    assert!(out.status.success());
    assert_eq!(fs::read_to_string(file).unwrap(), committed);
}
