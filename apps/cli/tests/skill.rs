//! `talkloft skill install`(playground.md 「에이전트 스킬」). 대상은 언제나 임시 폴더다 — `--target` 이거나, 없으면
//! 샌드박스의 가짜 `HOME` 아래.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Output;

use common::Sandbox;
use serde_json::Value;

/// 저장소의 스킬 원본 폴더.
fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/talkloft-tuning")
}

/// 폴더 아래 모든 파일(상대 경로 → 바이트).
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let meta = std::fs::symlink_metadata(&path).unwrap();
            if meta.is_dir() {
                walk(root, &path, out);
            } else {
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, std::fs::read(&path).unwrap_or_default());
            }
        }
    }
    let mut out = BTreeMap::new();
    if dir.exists() {
        walk(dir, dir, &mut out);
    }
    out
}

fn install(sandbox: &Sandbox, args: &[&str]) -> Output {
    sandbox
        .command()
        .args(["skill", "install"])
        .args(args)
        .current_dir(sandbox.path())
        .output()
        .unwrap()
}

fn json_of(out: &Output) -> Value {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn statuses(value: &Value) -> Vec<(String, String)> {
    value["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["path"].as_str().unwrap().to_owned(),
                f["status"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn installs_exactly_the_repository_package_and_keeps_edits_without_force() {
    let sandbox = Sandbox::new();
    let target = sandbox.path().join("agent/skills/talkloft-tuning");
    let target_arg = target.to_str().unwrap();
    let everything_before = tree(sandbox.path());

    let first = json_of(&install(&sandbox, &["--target", target_arg, "--json"]));
    assert_eq!(first["target"], target_arg);
    assert!(statuses(&first).iter().all(|(_, s)| s == "written"));
    // 설치한 것은 원본 폴더와 바이트까지 같다(원본에 더한 파일을 실행 파일에 넣지 않았으면 여기서 걸린다).
    assert_eq!(tree(&target), tree(&source()));
    // 대상 밖(가짜 HOME 의 .claude 등)에는 아무것도 생기지 않았다.
    let mut outside = tree(sandbox.path());
    outside.retain(|path, _| !path.starts_with("agent/"));
    assert_eq!(outside, everything_before);

    let again = json_of(&install(&sandbox, &["--target", target_arg, "--json"]));
    assert!(statuses(&again).iter().all(|(_, s)| s == "unchanged"));

    // 사람이 고친 파일은 --force 없이 덮지 않고, 그때는 아무것도 쓰지 않는다.
    std::fs::write(target.join("SKILL.md"), "내가 고친 스킬").unwrap();
    std::fs::remove_file(target.join("examples/session.md")).unwrap();
    std::fs::write(target.join("notes.md"), "패키지 밖 파일").unwrap();
    let refused = install(&sandbox, &["--target", target_arg, "--json"]);
    assert!(!refused.status.success());
    assert!(refused.stdout.is_empty());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("SKILL.md"));
    assert_eq!(
        std::fs::read_to_string(target.join("SKILL.md")).unwrap(),
        "내가 고친 스킬"
    );
    assert!(!target.join("examples/session.md").exists());

    let forced = json_of(&install(
        &sandbox,
        &["--target", target_arg, "--force", "--json"],
    ));
    let forced = statuses(&forced);
    assert!(forced.contains(&("SKILL.md".to_owned(), "replaced".to_owned())));
    assert!(forced.contains(&("examples/session.md".to_owned(), "written".to_owned())));
    let mut installed = tree(&target);
    // 패키지에 없는 파일은 지우지 않는다.
    assert_eq!(
        installed.remove("notes.md").unwrap(),
        "패키지 밖 파일".as_bytes()
    );
    assert_eq!(installed, tree(&source()));
}

#[cfg(unix)]
#[test]
fn a_symlink_inside_the_target_is_refused_and_nothing_outside_is_written() {
    // 링크마다 따로 본다: 하나만 링크인 경우에 그 검사가 빠지면 다른 검사가 대신 거부해 주지 않는다.
    let cases: [(&str, bool, bool); 3] = [
        ("both", true, true),
        ("skill-md-only", true, false),
        ("examples-only", false, true),
    ];
    for (name, link_skill_md, link_examples) in cases {
        let sandbox = Sandbox::new();
        let target = sandbox.path().join("skills/talkloft-tuning");
        let outside = sandbox.path().join("outside");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("victim.md"), "건드리면 안 됨").unwrap();
        if link_skill_md {
            std::os::unix::fs::symlink(outside.join("victim.md"), target.join("SKILL.md")).unwrap();
        }
        if link_examples {
            std::os::unix::fs::symlink(&outside, target.join("examples")).unwrap();
        }

        for force in [false, true] {
            let mut args = vec!["--target", target.to_str().unwrap()];
            if force {
                args.push("--force");
            }
            let out = install(&sandbox, &args);
            assert!(!out.status.success(), "{name} force={force}");
            assert!(
                String::from_utf8_lossy(&out.stderr).contains("심볼릭 링크"),
                "{name} force={force}"
            );
            assert_eq!(
                tree(&outside),
                BTreeMap::from([("victim.md".to_owned(), "건드리면 안 됨".as_bytes().to_vec())]),
                "{name} force={force}"
            );
            // 거부는 아무것도 쓰지 않는다(링크가 아닌 자리에도).
            let mut inside = tree(&target);
            inside.retain(|path, _| !path.starts_with("examples") && path != "SKILL.md");
            assert!(inside.is_empty(), "{name}: {:?}", inside.keys());
        }
    }
}

#[test]
fn without_target_it_installs_under_home_claude_skills() {
    let sandbox = Sandbox::new();
    let out = json_of(&install(&sandbox, &["--json"]));
    let expected = sandbox.path().join(".claude/skills/talkloft-tuning");
    assert_eq!(out["target"], expected.to_str().unwrap());
    assert_eq!(tree(&expected), tree(&source()));
    let mut all = tree(sandbox.path());
    all.retain(|path, _| !path.starts_with(".claude/skills/talkloft-tuning/"));
    assert!(all.is_empty(), "{:?}", all.keys().collect::<Vec<_>>());
}

#[test]
fn package_examples_parse_as_patch_and_variant() {
    let patch = std::fs::read_to_string(source().join("examples/patch-keep-endings.yaml")).unwrap();
    let patch: talkloft_core::playground::Patch =
        talkloft_config::read_yaml_typed(Path::new("patch-keep-endings.yaml"), &patch)
            .unwrap_or_else(|d| {
                panic!(
                    "{:?}",
                    d.iter().map(ToString::to_string).collect::<Vec<_>>()
                )
            });
    assert!(!patch.is_empty());
    let variant =
        std::fs::read_to_string(source().join("examples/variant-keep-endings.yaml")).unwrap();
    let variant: talkloft_core::playground::Variant =
        talkloft_config::read_yaml_typed(Path::new("variant-keep-endings.yaml"), &variant)
            .unwrap_or_else(|d| {
                panic!(
                    "{:?}",
                    d.iter().map(ToString::to_string).collect::<Vec<_>>()
                )
            });
    assert_eq!(variant.name.as_deref(), Some("keep-endings"));
    // 스킬 본문이 설계 「에이전트 스킬」의 금지를 담고 있다.
    let skill = std::fs::read_to_string(source().join("SKILL.md")).unwrap();
    assert!(skill.starts_with("---\nname: talkloft-tuning\n"));
    for needle in [
        "settings import",
        "settings undo",
        "dict add",
        "vocabulary_len",
        "confirm: true",
        "--redact",
    ] {
        assert!(skill.contains(needle), "{needle}");
    }
}
