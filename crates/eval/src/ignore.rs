//! 받아쓴 텍스트가 든 결과·캐시 폴더를 git 밖에 둔다.

use std::io::Write as _;
use std::path::Path;

use crate::error::EvalError;

/// 결과·캐시 폴더의 최상위에 두는 파일 이름.
pub const GITIGNORE_FILE: &str = ".gitignore";

/// `dir` 을 만들고, 그 안에 `.gitignore`(`*` 한 줄)가 없으면 만든다. 결과·캐시 기본 위치는 매니페스트 옆이라
/// 루트 `.gitignore` 가 가리지 않는 자리(`eval/sets/results/`, 루트의 `results/` 등)에도 생긴다. 폴더가 스스로
/// 안을 가리게 하면 어디에 생겨도 내용이 `git status` 에 뜨지 않는다. 이미 있으면 사람이 고쳐 둔 것일 수 있어
/// 건드리지 않는다.
pub(crate) fn create_ignored_dir(dir: &Path) -> Result<(), EvalError> {
    std::fs::create_dir_all(dir).map_err(|e| EvalError::io(dir, e))?;
    let path = dir.join(GITIGNORE_FILE);
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(mut file) => file.write_all(b"*\n").map_err(|e| EvalError::io(&path, e)),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(EvalError::io(&path, e)),
    }
}
