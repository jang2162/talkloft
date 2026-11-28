//! 받아쓴 텍스트가 든 결과·캐시 폴더는 저장소의 어느 자리에 생겨도 git 이 보지 않는다.
//!
//! 결과·캐시 기본 위치는 매니페스트 옆이라, 매니페스트가 `eval/` 바로 아래가 아니면 루트 `.gitignore` 가 가리지
//! 않는 자리에 생긴다. 실제 `git check-ignore` 로 확인한다. 사람의 전역 설정(전역 excludes)이 결과를 바꾸지 않게
//! 전역·시스템 설정을 끄고 돌린다.

use std::path::Path;
use std::process::Command;

use talkloft_core::{Sensitive, SttProvenance, Transcript, TranscriptStatus};
use talkloft_eval::{
    GITIGNORE_FILE, MicFilter, RunInfo, RunSummary, SplitFilter, SttCache, SttCacheKey,
    SttModelKey, VadKey, write_run,
};

/// 저장소(`repo/`)와 빈 전역 설정 파일(`gitconfig`)을 담는 폴더 안에서 돈다.
fn git(repo: &Path, args: &[&str]) -> std::process::Output {
    let empty_config = repo.parent().unwrap().join("gitconfig");
    std::fs::write(&empty_config, "").unwrap();
    Command::new("git")
        .current_dir(repo)
        .env("GIT_CONFIG_GLOBAL", &empty_config)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .output()
        .expect("git 이 있어야 한다")
}

fn ignored(repo: &Path, path: &Path) -> bool {
    let path = path.to_str().unwrap();
    let out = git(repo, &["check-ignore", "-q", "--no-index", path]);
    // 0: 무시됨, 1: 무시 안 됨, 그 밖: git 오류.
    assert!(
        matches!(out.status.code(), Some(0 | 1)),
        "git check-ignore: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.status.code() == Some(0)
}

fn run_info() -> RunInfo {
    RunInfo {
        run_id: "r1".to_owned(),
        mode: "score".to_owned(),
        manifest: "eval/sets/a.yaml".into(),
        input: None,
        split: SplitFilter::Dev,
        mic: MicFilter::Builtin,
        tone_classifier: false,
        skipped: 0,
        missing: Vec::new(),
        pipeline: None,
        language: None,
    }
}

fn cache_key() -> SttCacheKey {
    SttCacheKey::new(
        "ab".repeat(32),
        SttModelKey {
            model: "m".into(),
            quant: None,
            fingerprint: None,
            engine: None,
        },
        VadKey {
            backend: "earshot".into(),
            pause_ms: 400,
            max_chunk_ms: 12_000,
            silero_model: None,
        },
        None,
        Vec::new(),
    )
}

fn transcript() -> Transcript {
    Transcript {
        text: Sensitive::from("카나리아"),
        chunks: Vec::new(),
        status: TranscriptStatus::Complete,
        provider: None,
        model: None,
        language: None,
        provenance: SttProvenance::default(),
        vocabulary: Vec::new(),
        failed_attempts: Vec::new(),
        vocabulary_echo_chunks: 0,
        context_echo_chunks: 0,
        weak_chunks: Vec::new(),
    }
}

#[test]
fn results_and_cache_outside_the_root_gitignore_are_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let repo = &dir.path().join("repo");
    std::fs::create_dir(repo).unwrap();
    assert!(git(repo, &["init", "-q"]).status.success());
    // 매니페스트가 `eval/sets/` 에 있으면 기본 위치는 `eval/sets/results/`·`eval/sets/cache/` 다.
    let sets = repo.join("eval/sets");
    let results = sets.join("results");
    let cache_root = sets.join("cache");
    // 대조군: 아무것도 가리지 않은 같은 자리의 파일은 무시되지 않는다(시험이 늘 통과하는 것이 아님을 보인다).
    std::fs::create_dir_all(&sets).unwrap();
    std::fs::write(sets.join("a.yaml"), "version: 1\nitems: []\n").unwrap();
    assert!(!ignored(repo, &sets.join("a.yaml")));

    write_run(
        &results.join("r1"),
        &run_info(),
        &[],
        &RunSummary::from_items(&[], MicFilter::Builtin),
    )
    .unwrap();
    let cache = SttCache::new(&cache_root);
    assert!(cache.put(&cache_key(), &transcript(), 900).unwrap());

    let cache_files: Vec<_> = std::fs::read_dir(cache_root.join("stt"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(cache_files.len(), 1);
    for path in [
        results.join("r1/items.jsonl"),
        results.join("r1/summary.md"),
        cache_files[0].clone(),
    ] {
        assert!(path.is_file(), "{}", path.display());
        assert!(ignored(repo, &path), "{}", path.display());
    }
    // 매니페스트는 여전히 git 이 본다 — 폴더 밖까지 가리지 않는다.
    assert!(!ignored(repo, &sets.join("a.yaml")));
}

#[test]
fn an_existing_gitignore_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let results = dir.path().join("results");
    let cache_root = dir.path().join("cache");
    for top in [&results, &cache_root] {
        std::fs::create_dir_all(top).unwrap();
        std::fs::write(top.join(GITIGNORE_FILE), "# 사람이 쓴 것\n*.jsonl\n").unwrap();
    }

    write_run(
        &results.join("r1"),
        &run_info(),
        &[],
        &RunSummary::from_items(&[], MicFilter::Builtin),
    )
    .unwrap();
    SttCache::new(&cache_root)
        .put(&cache_key(), &transcript(), 900)
        .unwrap();

    for top in [&results, &cache_root] {
        assert_eq!(
            std::fs::read_to_string(top.join(GITIGNORE_FILE)).unwrap(),
            "# 사람이 쓴 것\n*.jsonl\n"
        );
    }
}

#[test]
fn a_new_top_folder_gets_a_catch_all_gitignore() {
    let dir = tempfile::tempdir().unwrap();
    let results = dir.path().join("given/results");
    write_run(
        &results.join("r1"),
        &run_info(),
        &[],
        &RunSummary::from_items(&[], MicFilter::Builtin),
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(results.join(GITIGNORE_FILE)).unwrap(),
        "*\n"
    );
    // 실행 폴더 안이나 그 위에는 만들지 않는다.
    assert!(!results.join("r1").join(GITIGNORE_FILE).exists());
    assert!(!dir.path().join("given").join(GITIGNORE_FILE).exists());
}
