//! 릴레이 계정의 한도를 넘었다는 알림을 한 달에 한 번만 보이기(D-99). 한도를 넘은 뒤에는 말할 때마다 같은 일이 되풀이되므로,
//! 글이 들어간 받아쓰기에는 한도가 풀릴 때까지 다시 알리지 않는다. 받아쓰지 못했을 때는 부르는 쪽이 이것과 상관없이 알린다.
//!
//! 이 기기의 상태라 설정 DB 가 아니라 데이터 폴더의 파일에 둔다(언어 팩의 `language_packs.json` 과 같다). 한도의 이름과
//! 때만 있고 받아쓴 내용은 없다. 한도에 닿기 전에는 파일이 생기지 않는다.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use talkloft_core::LimitHit;
use talkloft_store::UnixMillis;

pub const LIMIT_NOTICE_FILE: &str = "limit_notice.json";
const FILE_VERSION: u32 = 1;

/// 서버가 풀리는 때를 알려 주지 않았을 때 다시 알리기까지.
const UNKNOWN_RESET_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Default, Serialize, Deserialize)]
struct Shown {
    version: u32,
    /// 한도 이름(`audio`·`tokens`) → 이때까지 다시 알리지 않는다(유닉스 밀리초).
    #[serde(default)]
    quiet_until: BTreeMap<String, i64>,
}

/// 이 한도를 지금 알릴 차례인가. 참이면 알린 것으로 적는다. 파일을 쓰지 못하면 다음에 한 번 더 알릴 뿐이다.
pub fn take(data_dir: &Path, hit: LimitHit, now: UnixMillis) -> bool {
    let path = data_dir.join(LIMIT_NOTICE_FILE);
    let mut shown = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<Shown>(&text).ok())
        .filter(|shown| shown.version == FILE_VERSION)
        .unwrap_or_default();
    let limit = hit.limit.as_str();
    if shown.quiet_until.get(limit).is_some_and(|at| now.0 < *at) {
        return false;
    }
    shown.version = FILE_VERSION;
    let until = hit.resets_at_ms.unwrap_or(now.0 + UNKNOWN_RESET_MS);
    shown.quiet_until.insert(limit.to_owned(), until);
    let text = serde_json::to_string_pretty(&shown).expect("the state serializes");
    let temp = data_dir.join(format!("{LIMIT_NOTICE_FILE}.tmp"));
    if let Err(error) = std::fs::write(&temp, text).and_then(|()| std::fs::rename(&temp, &path)) {
        tracing::warn!(%error, "limit notice state not written");
    }
    true
}

#[cfg(test)]
mod tests {
    use talkloft_core::RelayLimit;

    use super::*;

    fn hit(limit: RelayLimit, resets_at_ms: Option<i64>) -> LimitHit {
        LimitHit {
            limit,
            resets_at_ms,
        }
    }

    #[test]
    fn each_limit_is_told_once_until_it_resets() {
        let dir = tempfile::tempdir().unwrap();
        let audio = hit(RelayLimit::Audio, Some(1_000));
        assert!(take(dir.path(), audio, UnixMillis(10)));
        // 앱을 다시 켜도(파일에서 읽어도) 되풀이하지 않는다.
        assert!(!take(dir.path(), audio, UnixMillis(999)));
        // 다른 한도는 따로 센다.
        assert!(take(
            dir.path(),
            hit(RelayLimit::Tokens, Some(1_000)),
            UnixMillis(20)
        ));
        // 다음 달에 또 넘으면 다시 알린다.
        assert!(take(
            dir.path(),
            hit(RelayLimit::Audio, Some(2_000)),
            UnixMillis(1_000)
        ));
        assert!(!take(
            dir.path(),
            hit(RelayLimit::Audio, Some(2_000)),
            UnixMillis(1_999)
        ));
    }

    #[test]
    fn an_unknown_reset_or_a_broken_file_still_tells() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(LIMIT_NOTICE_FILE), "not json").unwrap();
        let unknown = hit(RelayLimit::Audio, None);
        assert!(take(dir.path(), unknown, UnixMillis(0)));
        assert!(!take(dir.path(), unknown, UnixMillis(UNKNOWN_RESET_MS - 1)));
        assert!(take(dir.path(), unknown, UnixMillis(UNKNOWN_RESET_MS)));
    }
}
