//! 플레이그라운드 서비스(core `playground`)에 넣을 재료: 설정으로 만든 LLM 체인과 실행 결과 파일.
//!
//! core 는 네트워크와 파일을 모르므로(규칙 1) 체인은 [`AssemblyChains`] 가 앱과 같은 [`Assembly`] 로 만들고, 결과는
//! [`RunFiles`] 가 데이터 폴더 `playground/runs/` 에 JSONL 로 쓴다(playground.md 「저장소 변경」 끝). 둘 다 기록 DB 와
//! 설정 DB 에 쓰지 않는다.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use talkloft_config::ConfigSet;
use talkloft_core::LlmChain;
use talkloft_core::playground::{ExperimentKind, LlmChains, RunSink, VariantChains};

use crate::assembly::Assembly;
use crate::secrets::Secrets;

/// 데이터 폴더 안 실행 결과 폴더.
pub const RUNS_DIR: &str = "playground/runs";

/// 변형마다 그 설정으로 [`Assembly`] 를 만들어 체인을 낸다. 앱과 같은 제공자 설정과 API 키(보안 저장소)를 쓴다
/// (playground.md 「전체 구조」).
pub struct AssemblyChains {
    secrets: Secrets,
}

impl AssemblyChains {
    pub fn new(secrets: Secrets) -> Self {
        Self { secrets }
    }
}

impl LlmChains for AssemblyChains {
    fn prepare(&self, settings: Arc<ConfigSet>) -> Result<Box<dyn VariantChains>, String> {
        let assembly = Assembly::build(settings, &self.secrets).map_err(|e| e.to_string())?;
        Ok(Box::new(AssemblyVariant(assembly)))
    }
}

struct AssemblyVariant(Assembly);

impl VariantChains for AssemblyVariant {
    fn chain(&self, names: &[String]) -> Result<LlmChain, String> {
        self.0.llm_chain(names).map_err(|e| e.to_string())
    }

    /// 키를 얻지 못한 제공자. 그 제공자는 `auth` 로 실패하고 체인의 다음 칸으로 간다. 제공자 이름과 사유만 싣는다.
    fn warnings(&self) -> Vec<String> {
        self.0
            .key_problems()
            .iter()
            .map(|p| {
                format!(
                    "LLM 제공자 `{}` 의 키를 얻지 못했다({}). 이 제공자는 실패하고 체인의 다음 칸으로 간다",
                    p.provider, p.error
                )
            })
            .collect()
    }
}

/// `<데이터 폴더>/playground/runs/<실행 ID>-<replay|compare>.jsonl` 에 쓴다. 받아쓴 내용이 들어 있어 unix 에서는
/// 새로 만드는 폴더를 0700, 파일을 0600 으로 만든다. 같은 이름이 있으면 덮지 않고 실패한다. 지우지 않는다 — 지우는
/// 것은 사람 몫이다.
pub struct RunFiles {
    dir: PathBuf,
}

impl RunFiles {
    pub fn in_data_dir(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join(RUNS_DIR),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl RunSink for RunFiles {
    fn save(&self, run_id: &str, kind: ExperimentKind, jsonl: &str) -> Result<String, String> {
        let path = self.dir.join(format!("{run_id}-{}.jsonl", kind.as_str()));
        write_private(&self.dir, &path, jsonl.as_bytes())
            .map_err(|e| format!("`{}`: {e}", path.display()))?;
        Ok(path.display().to_string())
    }
}

fn write_private(dir: &Path, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        builder.mode(0o700);
        options.mode(0o600);
    }
    builder.create(dir)?;
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_files_are_private_and_never_overwritten() {
        let data = tempfile::tempdir().unwrap();
        let files = RunFiles::in_data_dir(data.path());
        let saved = files
            .save("01JRUN", ExperimentKind::Compare, "{\"type\":\"run\"}\n")
            .unwrap();
        let path = data.path().join("playground/runs/01JRUN-compare.jsonl");
        assert_eq!(saved, path.display().to_string());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{\"type\":\"run\"}\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&path), 0o600);
            assert_eq!(mode(&data.path().join("playground/runs")), 0o700);
            assert_eq!(mode(&data.path().join("playground")), 0o700);
        }
        let again = files.save("01JRUN", ExperimentKind::Compare, "other");
        assert!(again.is_err(), "{again:?}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "{\"type\":\"run\"}\n");
    }
}
