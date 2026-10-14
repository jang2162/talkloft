//! 설정 폴더 감시(config.md 「불러오기, 검증, 변경 반영」: 파일이 바뀌면 다시 읽는다). runtime 은 다시 읽기만 하고
//! 감시는 앱 몫이다. 파일 시각·크기를 2초마다 비교한다 — 사람이 편집기로 저장하는 속도에는 충분하고 의존성이 없다.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use talkloft_config::{FileKind, RULES_FILE};

const POLL: Duration = Duration::from_secs(2);

/// 감시하는 파일(설정 세 개와 `prompts/`).
fn watched(dir: &Path) -> Vec<PathBuf> {
    FileKind::ALL
        .iter()
        .map(|kind| dir.join(kind.file_name()))
        .chain(std::iter::once(dir.join(RULES_FILE)))
        .collect()
}

type Signature = Vec<Option<(SystemTime, u64)>>;

pub fn signature(dir: &Path) -> Signature {
    watched(dir)
        .iter()
        .map(|p| {
            std::fs::metadata(p)
                .ok()
                .and_then(|m| Some((m.modified().ok()?, m.len())))
        })
        .collect()
}

/// 바뀔 때마다 `on_change` 를 부르는 스레드를 띄운다. 앱이 끝날 때까지 돈다.
pub fn spawn(dir: PathBuf, on_change: impl Fn() + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name("talkloft-config-watch".into())
        .spawn(move || {
            let mut last = signature(&dir);
            loop {
                std::thread::sleep(POLL);
                let now = signature(&dir);
                if now != last {
                    last = now;
                    on_change();
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "config watcher not started");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_changes_when_a_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let before = signature(dir.path());
        std::fs::write(dir.path().join("dictionary.yaml"), "version: 1\n").unwrap();
        let after = signature(dir.path());
        assert_ne!(before, after);
        std::fs::write(
            dir.path().join("dictionary.yaml"),
            "version: 1\nvocabulary: [a]\n",
        )
        .unwrap();
        assert_ne!(after, signature(dir.path()));
        // 다른 파일은 보지 않는다.
        let stable = signature(dir.path());
        std::fs::write(dir.path().join("notes.txt"), "x").unwrap();
        assert_eq!(stable, signature(dir.path()));
    }
}
