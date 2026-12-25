//! `talkloft eval` 을 실행 파일로 끝까지 돌리는 시험. 텍스트 입력만 쓴다(STT·LLM 없음).

mod common;

use std::path::Path;
use std::process::Output;

use common::Sandbox;

const MANIFEST: &str = "\
version: 1
items:
  - id: msg-001
    category: messenger
    profile: messenger
    split: dev
    audio: { builtin: msg-001.builtin.wav }
    verbatim: 서버 React 배포했어
    expected: 서버 React 배포했어요.
    terms: [React]
    keep_korean: [서버]
  - id: short-001
    category: short
    profile: messenger
    split: dev
    audio: { builtin: short-001.builtin.wav }
    verbatim: 좋아
    expected: 좋아.
";

const OUTPUTS_A: &str = r#"{"id":"msg-001","texts":{"stt":"서버 리액트 배포했어","replaced":"서버 React 배포했어","final":"카나리아-9d1 server React 배포했습니다."}}
{"id":"short-001","texts":{"stt":"좋아","replaced":"좋아","final":"좋아"}}
"#;

const OUTPUTS_B: &str = r#"{"id":"msg-001","texts":{"stt":"서버 리액트 배포했어","replaced":"서버 React 배포했어","final":"서버 React 배포했어요."}}
{"id":"short-001","texts":{"stt":"좋아","replaced":"좋아","final":"좋아"}}
"#;

fn talkloft(dir: &Path, args: &[&str]) -> Output {
    let sandbox = Sandbox::new();
    sandbox
        .command()
        .current_dir(dir)
        .env_remove("TALKLOFT_EVAL_AUDIO")
        .args(args)
        .output()
        .unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8(o.stderr.clone()).unwrap()
}

fn setup() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("manifest.yaml"), MANIFEST).unwrap();
    std::fs::write(dir.path().join("a.jsonl"), OUTPUTS_A).unwrap();
    std::fs::write(dir.path().join("b.jsonl"), OUTPUTS_B).unwrap();
    dir
}

fn score(dir: &Path, input: &str, run_id: &str, extra: &[&str]) -> Output {
    let mut args = vec![
        "eval",
        "score",
        input,
        "--manifest",
        "manifest.yaml",
        "--results-dir",
        "results",
        "--run-id",
        run_id,
    ];
    args.extend_from_slice(extra);
    talkloft(dir, &args)
}

#[test]
fn score_writes_run_files() {
    let dir = setup();
    let out = score(dir.path(), "a.jsonl", "run-a", &[]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));

    let run_dir = dir.path().join("results/run-a");
    let items = std::fs::read_to_string(run_dir.join("items.jsonl")).unwrap();
    assert_eq!(items.lines().count(), 2);
    let summary = std::fs::read_to_string(run_dir.join("summary.md")).unwrap();
    assert!(summary.starts_with("# 평가 결과 run-a\n"), "{summary}");
    assert!(summary.contains("| 최종 CER |"), "{summary}");

    // 사람용 출력은 표준 출력에 지표 표를 싣는다.
    let text = stdout(&out);
    assert!(text.contains("| 최종 CER |"), "{text}");
    assert!(text.contains("results/run-a"), "{text}");
    // 진행 안내와 오류에 받아쓴 내용을 싣지 않는다.
    assert!(!stderr(&out).contains("카나리아"), "{}", stderr(&out));
    assert!(!text.contains("카나리아"), "{text}");
}

#[test]
fn score_json_stdout_is_only_json() {
    let dir = setup();
    let out = score(dir.path(), "a.jsonl", "run-a", &["--json"]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));

    // 표준 출력 전체가 JSON 값 하나다(규칙 13). 진행 안내는 표준 오류로 간다.
    let value: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(value["run_id"], "run-a");
    assert!(value["run_dir"].as_str().unwrap().ends_with("run-a"));
    let builtin = &value["summary"]["mics"]["builtin"];
    assert_eq!(builtin["metrics"]["items"], 2);
    assert_eq!(builtin["metrics"]["final_cer"]["edits"], 16);
    // core 말투 분류기가 붙어 말투 유지율이 숫자로 나온다. 배포했어 → 배포했습니다(0), 좋아 → 좋아(1).
    assert_eq!(builtin["metrics"]["tone_retention"]["hits"], 1);
    assert_eq!(builtin["metrics"]["tone_retention"]["total"], 2);
    assert_eq!(builtin["metrics"]["tone_retention"]["rate"], 0.5);
    assert_eq!(value["run"]["tone_classifier"], true);
    // 기본 --mic builtin 이면 USB 요약은 없다.
    assert!(value["summary"]["mics"].get("usb").is_none());
    assert!(!stderr(&out).is_empty());
}

#[test]
fn rerun_with_same_id_does_not_overwrite() {
    let dir = setup();
    assert!(score(dir.path(), "a.jsonl", "run-a", &[]).status.success());
    let before = std::fs::read_to_string(dir.path().join("results/run-a/items.jsonl")).unwrap();
    let out = score(dir.path(), "b.jsonl", "run-a", &["--json"]);
    assert!(!out.status.success());
    assert!(stdout(&out).is_empty(), "{}", stdout(&out));
    assert!(stderr(&out).contains("이미 있습니다"), "{}", stderr(&out));
    let after = std::fs::read_to_string(dir.path().join("results/run-a/items.jsonl")).unwrap();
    assert_eq!(before, after);
}

#[test]
fn compare_two_runs() {
    let dir = setup();
    assert!(score(dir.path(), "a.jsonl", "run-a", &[]).status.success());
    assert!(score(dir.path(), "b.jsonl", "run-b", &[]).status.success());

    let out = talkloft(
        dir.path(),
        &[
            "eval",
            "compare",
            "run-a",
            "run-b",
            "--results-dir",
            "results",
            "--json",
        ],
    );
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let value: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    let changed = value["changed"].as_array().unwrap();
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0]["id"], "msg-001");
    assert_eq!(changed[0]["stages"], serde_json::json!(["final"]));
    let final_cer = value["metrics"]["builtin"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["key"] == "final_cer")
        .unwrap();
    assert_eq!(final_cer["b"], 0.0);

    // 실행 폴더 경로로도 가리킬 수 있다. 사람용 출력은 바뀐 발화를 나란히 싣는다.
    let out = talkloft(
        dir.path(),
        &["eval", "compare", "results/run-a", "results/run-b"],
    );
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("msg-001 (builtin)"), "{text}");
    assert!(text.contains("서버 React 배포했어요."), "{text}");
}

/// 실행 이름은 작업 폴더에 같은 이름 폴더가 있어도 `--results-dir` 안의 실행을 연다. 작업 폴더의 것은 `./이름` 으로
/// 가리킨다.
#[test]
fn compare_prefers_the_results_dir_over_a_same_named_folder() {
    let dir = setup();
    assert!(score(dir.path(), "a.jsonl", "run-a", &[]).status.success());
    assert!(score(dir.path(), "b.jsonl", "run-b", &[]).status.success());
    std::fs::create_dir(dir.path().join("run-a")).unwrap();
    std::fs::write(dir.path().join("run-a/items.jsonl"), "not json\n").unwrap();

    let args = [
        "eval",
        "compare",
        "run-a",
        "run-b",
        "--results-dir",
        "results",
        "--json",
    ];
    let out = talkloft(dir.path(), &args);
    assert!(out.status.success(), "stderr: {}", stderr(&out));

    let out = talkloft(
        dir.path(),
        &[
            "eval",
            "compare",
            "./run-a",
            "run-b",
            "--results-dir",
            "results",
        ],
    );
    assert!(!out.status.success(), "{}", stdout(&out));
}

#[test]
fn compare_missing_run_fails() {
    let dir = setup();
    let out = talkloft(
        dir.path(),
        &[
            "eval",
            "compare",
            "nope-a",
            "nope-b",
            "--results-dir",
            "results",
            "--json",
        ],
    );
    assert!(!out.status.success());
    assert!(stdout(&out).is_empty());
    assert!(stderr(&out).contains("nope-a"), "{}", stderr(&out));
}

/// 오디오부터 돌리는 평가는 오디오 폴더가 있어야 한다. 없으면 runtime 을 띄우기 전에 멈춘다.
#[test]
fn pipeline_mode_needs_an_audio_folder() {
    let dir = setup();
    for extra in [
        &[][..],
        &["--realtime"],
        &["--json"],
        &["--llm", "anthropic-fast"],
    ] {
        let mut args = vec!["eval", "--manifest", "manifest.yaml"];
        args.extend_from_slice(extra);
        let out = talkloft(dir.path(), &args);
        assert!(!out.status.success(), "{extra:?}");
        assert!(stdout(&out).is_empty(), "{extra:?}: {}", stdout(&out));
        let err = stderr(&out);
        assert!(err.contains("TALKLOFT_EVAL_AUDIO"), "{extra:?}: {err}");
        assert!(err.contains("talkloft eval score"), "{extra:?}: {err}");
    }
    let out = talkloft(
        dir.path(),
        &[
            "eval",
            "--manifest",
            "manifest.yaml",
            "--audio-dir",
            "nowhere",
        ],
    );
    assert!(!out.status.success());
    assert!(stderr(&out).contains("nowhere"), "{}", stderr(&out));
}

#[test]
fn pipeline_mode_validates_manifest_first() {
    let dir = setup();
    std::fs::write(
        dir.path().join("bad.yaml"),
        "version: 1\nitems:\n  - id: x\n",
    )
    .unwrap();
    let out = talkloft(dir.path(), &["eval", "--manifest", "bad.yaml"]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("items[0]"), "{}", stderr(&out));
}

#[test]
fn bad_input_line_reports_line_without_content() {
    let dir = setup();
    std::fs::write(
        dir.path().join("bad.jsonl"),
        "{\"id\":\"msg-001\"}\n{\"id\":\"short-001\",\"texts\":\"카나리아-9d1\"}\n",
    )
    .unwrap();
    let out = score(dir.path(), "bad.jsonl", "run-bad", &[]);
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(err.contains("bad.jsonl"), "{err}");
    assert!(err.contains("2번째 줄"), "{err}");
    assert!(!err.contains("카나리아"), "{err}");
}

const OUTPUTS_USB: &str = r#"{"id":"msg-001","mic":"usb","texts":{"stt":"서버 React 배포했어","replaced":"서버 React 배포했어","final":"서버 React 배포했어요."}}
"#;

/// evaluation.md 「마이크 비교」: --mic all 이면 마이크마다 지표를 따로 내고 목표는 내장 마이크에만 건다.
#[test]
fn mic_all_keeps_mics_apart() {
    let dir = setup();
    std::fs::write(
        dir.path().join("all.jsonl"),
        format!("{OUTPUTS_A}{OUTPUTS_USB}"),
    )
    .unwrap();
    let out = score(
        dir.path(),
        "all.jsonl",
        "run-all",
        &["--mic", "all", "--json"],
    );
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let value: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    let mics = &value["summary"]["mics"];
    // 내장 마이크 값은 USB 줄과 섞이지 않는다: 오류 16 / 정답 14자.
    assert_eq!(mics["builtin"]["metrics"]["items"], 2);
    assert_eq!(mics["builtin"]["metrics"]["final_cer"]["edits"], 16);
    assert_eq!(mics["usb"]["metrics"]["items"], 1);
    assert_eq!(mics["usb"]["metrics"]["final_cer"]["edits"], 0);

    let summary = std::fs::read_to_string(dir.path().join("results/run-all/summary.md")).unwrap();
    assert!(
        summary.contains("## 내장 마이크 (builtin, 기준)"),
        "{summary}"
    );
    assert!(summary.contains("## USB 마이크 (usb, 참고)"), "{summary}");

    let text = stdout(&score(
        dir.path(),
        "all.jsonl",
        "run-all-2",
        &["--mic", "all"],
    ));
    let usb_part = &text[text.find("usb:").unwrap()..];
    assert!(!usb_part.contains("95% 이상"), "{text}");
}

#[test]
fn closed_stdout_ends_quietly() {
    // 바뀐 발화가 많은 두 실행을 비교해 표준 출력이 파이프 버퍼보다 커지게 한다.
    let dir = tempfile::tempdir().unwrap();
    let mut manifest = String::from("version: 1\nitems:\n");
    let (mut a, mut b) = (String::new(), String::new());
    let long = "긴 문장 ".repeat(100);
    for n in 0..300 {
        manifest.push_str(&format!(
            "  - id: msg-{n:03}\n    category: messenger\n    profile: messenger\n    split: dev\n    audio: {{ builtin: msg-{n:03}.builtin.wav }}\n    verbatim: {long}\n    expected: {long}\n"
        ));
        a.push_str(&format!(
            "{{\"id\":\"msg-{n:03}\",\"texts\":{{\"final\":\"{long}A\"}}}}\n"
        ));
        b.push_str(&format!(
            "{{\"id\":\"msg-{n:03}\",\"texts\":{{\"final\":\"{long}B\"}}}}\n"
        ));
    }
    std::fs::write(dir.path().join("manifest.yaml"), manifest).unwrap();
    std::fs::write(dir.path().join("a.jsonl"), a).unwrap();
    std::fs::write(dir.path().join("b.jsonl"), b).unwrap();
    assert!(score(dir.path(), "a.jsonl", "run-a", &[]).status.success());
    assert!(score(dir.path(), "b.jsonl", "run-b", &[]).status.success());

    for json_flag in [true, false] {
        let mut args = vec![
            "eval",
            "compare",
            "run-a",
            "run-b",
            "--results-dir",
            "results",
        ];
        if json_flag {
            args.push("--json");
        }
        let full = talkloft(dir.path(), &args);
        assert!(
            full.stdout.len() > 256 * 1024,
            "output too small to fill a pipe: {}",
            full.stdout.len()
        );
        let sandbox = Sandbox::new();
        let mut child = sandbox
            .command()
            .current_dir(dir.path())
            .args(&args)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        drop(child.stdout.take());
        let out = child.wait_with_output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(0),
            "json={json_flag} stderr: {}",
            stderr(&out)
        );
        assert!(
            out.stderr.is_empty(),
            "json={json_flag} stderr: {}",
            stderr(&out)
        );
    }
}
