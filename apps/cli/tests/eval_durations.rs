//! `talkloft eval durations` 를 실행 파일로 돌리는 시험. 녹음은 임시 폴더의 합성 WAV다.

mod common;

use std::path::Path;
use std::process::Output;

use common::Sandbox;

/// 정답 칸에 눈에 띄는 낱말을 넣는다. 출력 어디에도 나오면 안 된다.
const MANIFEST: &str = "\
# 평가 세트 매니페스트
version: 1
items:
  - id: code-001
    category: ai_coding_question
    profile: ai_coding
    split: dev
    audio:
      builtin: code-001.builtin.wav
    duration_ms: null
    verbatim: 카나리아 말한 그대로
    expected: 카나리아 정답
    terms: [React]
    keep_korean: []
    note: 답변 함정
  - id: code-002
    category: ai_coding_question
    profile: ai_coding
    split: dev
    audio:
      builtin: code-002.builtin.wav
    duration_ms: null   # 녹음 후 채움
    verbatim: null
    expected: null
  - id: msg-001
    category: messenger
    profile: messenger
    split: holdout
    audio:
      builtin: msg-001.builtin.wav
    duration_ms: null
    verbatim: null
    expected: null
";

fn write_wav(path: &Path, seconds: f32) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).unwrap();
    for n in 0..(16_000.0 * seconds) as usize {
        writer.write_sample(((n % 64) as i16 - 32) * 100).unwrap();
    }
    writer.finalize().unwrap();
}

/// 작업 폴더: manifest.yaml, audio/(code-001 1.25초, code-002 3초, msg-001 없음).
fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("manifest.yaml"), MANIFEST).unwrap();
    std::fs::create_dir(dir.path().join("audio")).unwrap();
    write_wav(&dir.path().join("audio/code-001.builtin.wav"), 1.25);
    write_wav(&dir.path().join("audio/code-002.builtin.wav"), 3.0);
    dir
}

fn durations(dir: &Path, extra: &[&str], envs: &[(&str, &str)]) -> Output {
    let sandbox = Sandbox::new();
    let mut command = sandbox.command();
    command
        .current_dir(dir)
        .env_remove("TALKLOFT_EVAL_AUDIO")
        .args(["eval", "durations", "--manifest", "manifest.yaml"])
        .args(extra);
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8(o.stderr.clone()).unwrap()
}

#[test]
fn preview_shows_the_changes_and_leaves_the_manifest_alone() {
    let dir = fixture();
    let out = durations(dir.path(), &["--audio-dir", "audio"], &[]);
    let (o, e) = (stdout(&out), stderr(&out));
    assert!(out.status.success(), "{e}");
    assert!(o.contains("code-001: duration_ms null → 1250"), "{o}");
    assert!(o.contains("code-002: duration_ms null → 3000"), "{o}");
    assert!(o.contains("--write"), "{o}");
    assert!(!o.contains("msg-001"), "{o}");
    assert!(
        e.contains("변경할 값 2개, 변경 없음 0개, 녹음 파일이 없어 건너뛴 발화 1개"),
        "{e}"
    );
    assert!(!o.contains("카나리아") && !e.contains("카나리아"), "{o}{e}");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("manifest.yaml")).unwrap(),
        MANIFEST
    );
}

#[test]
fn write_changes_only_the_duration_lines() {
    let dir = fixture();
    // 오디오 폴더는 평가 실행처럼 환경 변수로도 받는다.
    let audio = dir.path().join("audio");
    let out = durations(
        dir.path(),
        &["--write"],
        &[("TALKLOFT_EVAL_AUDIO", audio.to_str().unwrap())],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("manifest.yaml에 저장했습니다"),
        "{}",
        stdout(&out)
    );

    let written = std::fs::read_to_string(dir.path().join("manifest.yaml")).unwrap();
    let expected = MANIFEST
        .replacen("    duration_ms: null\n", "    duration_ms: 1250\n", 1)
        .replace(
            "    duration_ms: null   # 녹음 후 채움\n",
            "    duration_ms: 3000   # 녹음 후 채움\n",
        );
    assert_eq!(written, expected);
    // 임시 파일이 남지 않는다.
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");

    // 다시 돌리면 바꿀 것이 없다.
    let out = durations(
        dir.path(),
        &["--audio-dir", "audio", "--write", "--json"],
        &[],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let value: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(value["written"], false);
    assert_eq!(value["changes"], serde_json::json!([]));
    assert_eq!(value["unchanged"], 2);
    assert_eq!(value["absent"], serde_json::json!(["msg-001"]));
}

#[test]
fn json_preview_lists_ids_and_values() {
    let dir = fixture();
    let out = durations(dir.path(), &["--audio-dir", "audio", "--json"], &[]);
    assert!(out.status.success(), "{}", stderr(&out));
    let o = stdout(&out);
    let value: serde_json::Value = serde_json::from_str(&o).unwrap();
    assert_eq!(value["written"], false);
    assert_eq!(
        value["changes"],
        serde_json::json!([
            { "id": "code-001", "from": null, "to": 1250 },
            { "id": "code-002", "from": null, "to": 3000 },
        ])
    );
    assert!(!o.contains("카나리아"), "{o}");
}

#[test]
fn without_an_audio_folder_it_fails_and_writes_nothing() {
    let dir = fixture();
    let out = durations(dir.path(), &["--write"], &[]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).starts_with("talkloft eval durations: "),
        "{}",
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("TALKLOFT_EVAL_AUDIO"),
        "{}",
        stderr(&out)
    );

    let out = durations(dir.path(), &["--audio-dir", "nope", "--write"], &[]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("nope"), "{}", stderr(&out));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("manifest.yaml")).unwrap(),
        MANIFEST
    );
}
