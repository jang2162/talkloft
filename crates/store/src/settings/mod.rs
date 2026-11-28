//! 설정 DB(`settings.db`, D-27). 테이블은 storage.md 「설정 DB」, 열기·읽기·쓰기 규칙은 config.md
//! 「불러오기, 검증, 변경 반영」이 원본이다.
//!
//! store 는 행만 다룬다. 값(`body`)은 JSON 문자열 그대로 주고받고, 그 모양·검증·`ConfigSet` 변환은
//! talkloft-config 와 runtime 몫이다.

mod position;
mod sync;

#[cfg(test)]
mod tests;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

use jiff::Zoned;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, TransactionBehavior, params};
use rusqlite_migration::{M, Migrations};

use crate::error::{Error, Result};
use crate::types::{
    DeviceId, SensitiveText, SettingsChangeId, SettingsChangeSource, UnixMillis, next_ulid,
};
use crate::upgrade::{backup_before_upgrade, user_version, with_suffix};

pub use position::{position_between, positions_between};
pub use sync::{
    SettingsRow, SettingsTable, SyncConnection, SyncRowState, SyncScopeState, SyncStamp,
};

/// 데이터 폴더 안의 설정 DB 파일 이름(config.md 「위치」).
pub const SETTINGS_DB_FILE: &str = "settings.db";

/// `settings_change` 에 남기는 최근 행 수. 넘으면 오래된 행을 실제로 지운다(storage.md 「설정 DB」).
pub const SETTINGS_CHANGE_KEEP: u32 = 50;

// 순서만 더한다. 이미 배포된 마이그레이션을 고치면 그 판을 이미 돌린 DB와 스키마가 갈라진다.
const MIGRATION_SLICE: &[M<'static>] = &[
    M::up(include_str!("migrations/0001_init.sql")),
    M::up(include_str!("migrations/0002_sync.sql")),
    M::up(include_str!("migrations/0003_language.sql")),
];

const MIGRATIONS: Migrations<'static> = Migrations::from_slice(MIGRATION_SLICE);

/// 설정 DB 마이그레이션을 모두 돌린 뒤의 `user_version`. 기록 DB의 [`SCHEMA_VERSION`](crate::SCHEMA_VERSION)
/// 과 따로 센다.
pub const SETTINGS_SCHEMA_VERSION: u32 = MIGRATION_SLICE.len() as u32;

/// 판을 올린 뒤 앱이 한 번 할 일(`settings_upgrade`, 3판)의 이름. store 는 뜻을 모르고 행만 지킨다.
///
/// `phase1_dictionary`: 1·2판에서 쓰던 DB 에만 남는다. host 가 1단계 처음 사전 항목 중 사용자 행에 없는 것을 언어
/// 문서의 `hide` 로 적고 같은 트랜잭션에서 지운다(storage.md 「설정 DB」, language-packs.md 「기존 사용자와 새 사용자」).
pub const UPGRADE_PHASE1_DICTIONARY: &str = "phase1_dictionary";

/// 설정 DB를 열지 못한 사유. config.md 「시작할 때 설정 DB를 읽지 못하면」의 저장 쪽 종류다. 행의 값을
/// 읽지 못하거나 검증에 실패한 것(「내용 오류」)은 config·runtime 이 가린다.
///
/// 앱의 [`SettingsStore::open`] 은 [`Unreadable`](Self::Unreadable)·[`TooNew`](Self::TooNew)·
/// [`UpgradeFailed`](Self::UpgradeFailed) 만 낸다. [`Missing`](Self::Missing)·[`TooOld`](Self::TooOld) 는
/// 만들지도 올리지도 않는 CLI 쪽 열기에서만 나온다.
#[derive(Debug, thiserror::Error)]
pub enum SettingsOpenError {
    /// 파일을 열 수 없거나 SQLite DB가 아니다(깨짐). WAL 로 바꾸지 못한 것도 여기에 든다.
    #[error("settings database cannot be opened: {0}")]
    Unreadable(#[source] Error),
    /// 더 새 판 앱이 만든 DB다. 파일은 건드리지 않았다.
    #[error(
        "settings database schema version {found} is newer than this build supports ({supported}); update talkloft"
    )]
    TooNew { found: u32, supported: u32 },
    /// 판을 올리다(또는 올리기 전 백업하다) 실패했다. 마이그레이션은 한 트랜잭션이라 DB는 올리기 전 판 그대로다.
    #[error("settings database upgrade failed: {0}")]
    UpgradeFailed(#[source] Error),
    /// CLI 쪽 열기: 파일이 없다. 설정 DB는 앱이 만든다.
    #[error("settings database does not exist; open the talkloft app once to create it")]
    Missing,
    /// CLI 쪽 열기: 아직 이 판까지 올리지 않은 DB다. CLI 는 판을 올리지 않는다.
    #[error(
        "settings database schema version {found} is older than this build expects ({supported}); open the talkloft app once to upgrade it"
    )]
    TooOld { found: u32, supported: u32 },
}

/// 문서 몫 한 행(`settings_document`). 이름은 storage.md 「설정 DB」 표의 다섯 가지다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsDocument {
    pub name: String,
    pub device_id: DeviceId,
    pub created_at: UnixMillis,
    pub updated_at: UnixMillis,
    /// 그 행을 마지막으로 쓴 기기(2판, D-71). `device_id` 는 처음 만든 기기다.
    pub updated_by: DeviceId,
    pub deleted_at: Option<UnixMillis>,
    /// JSON 문자열. 프롬프트·프로필 지시문처럼 사용자가 쓴 글이 들어 있어 `Debug` 에 내용을 내지 않는다.
    pub body: SensitiveText,
}

/// 프로필 한 행(`profile`). `body` 는 `id` 밖의 프로필 키(JSON).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsProfile {
    pub id: String,
    pub device_id: DeviceId,
    pub created_at: UnixMillis,
    pub updated_at: UnixMillis,
    /// 그 행을 마지막으로 쓴 기기(2판, D-71). `device_id` 는 처음 만든 기기다.
    pub updated_by: DeviceId,
    pub deleted_at: Option<UnixMillis>,
    pub position: String,
    pub body: SensitiveText,
}

/// 용어 한 행(`vocabulary_term`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsVocabularyTerm {
    pub term: String,
    pub device_id: DeviceId,
    pub created_at: UnixMillis,
    pub updated_at: UnixMillis,
    /// 그 행을 마지막으로 쓴 기기(2판, D-71). `device_id` 는 처음 만든 기기다.
    pub updated_by: DeviceId,
    pub deleted_at: Option<UnixMillis>,
    pub position: String,
}

/// 치환 규칙 한 행(`replacement`). `body` 는 `to`·`regex`·`particles`(JSON).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsReplacement {
    pub match_text: String,
    pub device_id: DeviceId,
    pub created_at: UnixMillis,
    pub updated_at: UnixMillis,
    /// 그 행을 마지막으로 쓴 기기(2판, D-71). `device_id` 는 처음 만든 기기다.
    pub updated_by: DeviceId,
    pub deleted_at: Option<UnixMillis>,
    pub position: String,
    pub body: SensitiveText,
}

/// 파일로 가져온 언어 팩 한 행(`language_pack`, 3판, D-76). `body` 는 팩 값의 JSON 이다(talkloft-config `packs::import`).
/// 동기화하지 않아 `updated_by` 가 없다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsLanguagePack {
    pub id: String,
    pub device_id: DeviceId,
    pub created_at: UnixMillis,
    pub updated_at: UnixMillis,
    pub deleted_at: Option<UnixMillis>,
    pub revision: u32,
    /// 프롬프트에 들어갈 규칙 줄·예시가 있어 `Debug` 에 내용을 내지 않는다.
    pub body: SensitiveText,
}

/// 한 읽기 트랜잭션에서 읽은 톰스톤이 아닌 모든 행. 항목은 `position` → 키 순이다.
/// 문서 행이 없는 몫은 빠져 있다(빈 문서로 읽는 것은 config 몫).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SettingsSnapshot {
    pub documents: Vec<SettingsDocument>,
    pub profiles: Vec<SettingsProfile>,
    pub vocabulary_terms: Vec<SettingsVocabularyTerm>,
    pub replacements: Vec<SettingsReplacement>,
    /// `id` 순.
    pub language_packs: Vec<SettingsLanguagePack>,
}

/// 변경 기록 한 행(`settings_change`). 가져오기·에이전트 적용·플레이그라운드 저장·되돌리기 한 번이다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsChange {
    pub id: SettingsChangeId,
    pub device_id: DeviceId,
    pub created_at: UnixMillis,
    pub source: SettingsChangeSource,
    /// 바뀐 몫 이름.
    pub kinds: Vec<String>,
    /// 그 몫들의 바꾸기 전 저장된 값(몫 이름 → 값, JSON 객체).
    pub before: SensitiveText,
}

/// [`SettingsStore::open_read_only`] 로 연 설정 DB. 읽기 메서드는 [`SettingsStore`] 의 것을 그대로 쓰고
/// (`Deref`), 쓰기([`SettingsStore::write`])는 `&mut SettingsStore` 가 있어야 해서 부를 수 없다.
/// 읽기 전용 연결에 쓰다가 실행 중에 실패하는 대신 컴파일이 막는다.
///
/// ```compile_fail
/// # fn f(path: &std::path::Path, device: talkloft_store::DeviceId) {
/// let mut store = talkloft_store::SettingsStore::open_read_only(path).unwrap();
/// let _ = store.write(device, |w| w.put_vocabulary_term("x", "V"));
/// # }
/// ```
///
/// 같은 코드가 [`SettingsStore::open_existing`] 으로 연 값에서는 컴파일된다:
///
/// ```no_run
/// # fn f(path: &std::path::Path, device: talkloft_store::DeviceId) {
/// let mut store = talkloft_store::SettingsStore::open_existing(path).unwrap();
/// let _ = store.write(device, |w| w.put_vocabulary_term("x", "V"));
/// # }
/// ```
pub struct ReadOnlySettingsStore(pub(crate) SettingsStore);

// 읽기 메서드를 하나씩 옮겨 적지 않으려고 `Deref` 를 쓴다. `DerefMut` 는 두지 않는다 — 그것이 쓰기를 막는 자리다.
impl std::ops::Deref for ReadOnlySettingsStore {
    type Target = SettingsStore;

    fn deref(&self) -> &SettingsStore {
        &self.0
    }
}

/// 설정 DB 연결 하나. 기록 DB의 [`Store`](crate::Store) 와 같이 블로킹이고 `Send` 지만 `Sync` 가 아니다.
pub struct SettingsStore {
    pub(crate) conn: Connection,
    created: bool,
}

impl SettingsStore {
    /// 데이터 폴더 안의 설정 DB 경로.
    pub fn path_in(data_dir: impl AsRef<Path>) -> PathBuf {
        data_dir.as_ref().join(SETTINGS_DB_FILE)
    }

    /// 앱의 열기. 없으면 만들고, WAL 로 바꾸고, 판이 낮으면 `<파일>.bak-<이전 판>` 으로 백업한 뒤 올린다.
    /// 더 새 판이면 파일을 건드리지 않고 [`SettingsOpenError::TooNew`].
    pub fn open(path: impl AsRef<Path>) -> Result<Self, SettingsOpenError> {
        open_app(path.as_ref(), &MIGRATIONS, SETTINGS_SCHEMA_VERSION)
    }

    /// CLI 의 읽기 전용 열기(`talkloft settings export` 등). 파일을 만들지 않고 판을 올리지 않는다.
    /// 판이 [`SETTINGS_SCHEMA_VERSION`] 과 다르면 열지 않는다. 돌려준 값에는 [`Self::write`] 가 없다.
    pub fn open_read_only(
        path: impl AsRef<Path>,
    ) -> Result<ReadOnlySettingsStore, SettingsOpenError> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        open_existing_with(path.as_ref(), flags, SETTINGS_SCHEMA_VERSION).map(ReadOnlySettingsStore)
    }

    /// CLI 의 읽기 쓰기 열기(`talkloft settings import`·`undo`). 읽기 전용 열기와 같이 파일을 만들지 않고
    /// 판을 올리지 않으며, 판이 다르면 열지 않는다. WAL 은 앱이 만들 때 이미 켰다(파일에 남는 설정이다).
    pub fn open_existing(path: impl AsRef<Path>) -> Result<Self, SettingsOpenError> {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        open_existing_with(path.as_ref(), flags, SETTINGS_SCHEMA_VERSION)
    }

    /// 이번 열기에서 빈 DB를 만들었는가(판 0에서 올렸는가). 첫 실행 안내와 기본 설정 넣기가 쓴다
    /// (config.md 「시작할 때」). CLI 쪽 열기는 늘 `false`.
    pub fn created(&self) -> bool {
        self.created
    }

    /// `PRAGMA user_version`.
    pub fn schema_version(&self) -> Result<u32> {
        user_version(&self.conn)
    }

    /// `PRAGMA data_version`. **다른 연결**이 커밋했을 때만 바뀐다 — 이 연결 자신의 커밋으로는 바뀌지 않는다.
    /// 그래서 앱은 설정을 쓰는 그 연결에서 이 값을 감시한다(config.md 「다른 프로세스가 쓴 변경」).
    pub fn data_version(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("PRAGMA data_version", [], |r| r.get(0))?)
    }

    /// 톰스톤이 아닌 모든 행을 한 읽기 트랜잭션 안에서 읽는다. 다른 연결의 쓰기가 도중에 커밋돼도 섞이지 않는다.
    pub fn read_all(&self) -> Result<SettingsSnapshot> {
        // 읽기만 하므로 `&self` 로 연다. 끝나면 버려서(롤백) 닫는다.
        let tx = self.conn.unchecked_transaction()?;
        read_all(&tx)
    }

    /// 변경 기록, 넣은 순서로 새것부터.
    pub fn recent_changes(&self, limit: u32) -> Result<Vec<SettingsChange>> {
        recent_changes(&self.conn, limit)
    }

    /// 문서·항목 행이 톰스톤까지 하나도 없고 변경 기록도 없다. [`SettingsWrite::is_empty`] 와 같다.
    pub fn is_empty(&self) -> Result<bool> {
        is_empty(&self.conn)
    }

    pub fn get_change(&self, id: &SettingsChangeId) -> Result<Option<SettingsChange>> {
        get_change(&self.conn, id)
    }

    /// 아직 끝내지 않은 판 올림 뒤 할 일([`UPGRADE_PHASE1_DICTIONARY`] 등), 이름 순.
    pub fn pending_upgrades(&self) -> Result<Vec<String>> {
        pending_upgrades(&self.conn)
    }

    /// 쓰기 트랜잭션. 쓰기 잠금으로 시작하고(`BEGIN IMMEDIATE`, 다른 연결이 쓰는 중이면 `busy_timeout` 안에서
    /// 기다린다), `f` 가 `Ok` 를 돌려주면 커밋, `Err` 면 아무것도 쓰지 않고 롤백한다.
    ///
    /// `f` 는 [`SettingsWrite::read_all`] 로 지금 행을 다시 읽고 그 위에 바꿀 것을 얹은 뒤, 검증을 통과했을
    /// 때만 `Ok` 를 돌려준다(config.md 「쓰기 경로」). 잠금을 잡은 뒤에 읽은 행이라, 앱과 CLI 가 같은 때 써도
    /// 한쪽 변경을 덮어 잃지 않는다.
    ///
    /// 새로 쓰거나 고친 행의 시각은 하나다: `max(지금, 이 트랜잭션이 고친 행들의 고치기 전 updated_at 중 가장 큰
    /// 값 + 1)`(D-71 「시계가 틀린 기기 대책」). 다른 기기에서 받은 값을 고치면 이 기기 시계가 늦어도 받은 값을
    /// 이긴다. 같은 행의 판 `(updated_at, updated_by)` 이 쓸 때마다 커지므로 두 판이 같으면 내용도 같다.
    pub fn write<T, E>(
        &mut self,
        device_id: DeviceId,
        f: impl FnOnce(&mut SettingsWrite<'_>) -> Result<T, E>,
    ) -> Result<T, E>
    where
        E: From<Error>,
    {
        self.write_at(device_id, UnixMillis::now(), f)
    }

    /// [`Self::write`] 를 정한 「지금」으로. 시계가 틀린 기기를 흉내 내는 시험과 동기화 흉내가 쓴다.
    pub fn write_at<T, E>(
        &mut self,
        device_id: DeviceId,
        now: UnixMillis,
        f: impl FnOnce(&mut SettingsWrite<'_>) -> Result<T, E>,
    ) -> Result<T, E>
    where
        E: From<Error>,
    {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(Error::from)?;
        let mut write = SettingsWrite {
            tx,
            device_id,
            now,
            touched: RefCell::new(Vec::new()),
            floor: Cell::new(None),
        };
        let out = f(&mut write)?;
        write.settle_time()?;
        write.tx.commit().map_err(Error::from)?;
        Ok(out)
    }

    /// 「기본값으로 초기화」·「YAML 가져오기」 전에 읽지 못한 설정 DB를 옆으로 옮긴다(config.md 「시작할 때
    /// 설정 DB를 읽지 못하면」). [`Self::move_aside_at`] 을 지금 사용자 시간대 시각으로 부른다.
    pub fn move_aside(path: impl AsRef<Path>) -> Result<PathBuf> {
        Self::move_aside_at(path, &Zoned::now())
    }

    /// `settings.db` 를 `settings.db.unreadable-YYYYMMDD-HHMMSS` 로, 있으면 `-wal`·`-shm` 도 같은 이름 뒤에
    /// 붙여 옮기고 새 이름을 돌려준다. 지우지 않는다. 같은 초에 이미 옮긴 것이 있으면 `-2`, `-3`… 을 붙인다.
    ///
    /// 이 파일을 연 연결이 없어야 한다(Windows 는 열린 파일을 옮기지 못한다). WAL 짝을 같은 이름 뒤에 붙이므로
    /// 옮긴 파일을 [`Self::open_read_only`] 로 열면 커밋됐지만 아직 본 파일에 옮겨 쓰지 않은 내용까지 보인다.
    pub fn move_aside_at(path: impl AsRef<Path>, now: &Zoned) -> Result<PathBuf> {
        let path = path.as_ref();
        let stamp = now.strftime("%Y%m%d-%H%M%S").to_string();
        let target = (1..)
            .map(|n| {
                let suffix = if n == 1 {
                    format!(".unreadable-{stamp}")
                } else {
                    format!(".unreadable-{stamp}-{n}")
                };
                with_suffix(path, &suffix)
            })
            .find(|t| {
                !t.exists() && !with_suffix(t, "-wal").exists() && !with_suffix(t, "-shm").exists()
            })
            .expect("an unused name exists");

        std::fs::rename(path, &target)?;
        for companion in ["-wal", "-shm"] {
            let from = with_suffix(path, companion);
            if !from.exists() {
                continue;
            }
            if let Err(e) = std::fs::rename(&from, with_suffix(&target, companion)) {
                // 본 파일만 옮겨진 채 남으면 새로 만드는 `settings.db` 가 옛 `-wal` 과 짝지어진다. 되돌려 둔다.
                let _ = std::fs::rename(&target, path);
                if companion == "-shm" {
                    let _ =
                        std::fs::rename(with_suffix(&target, "-wal"), with_suffix(path, "-wal"));
                }
                return Err(e.into());
            }
        }
        Ok(target)
    }
}

/// [`SettingsStore::write`] 안의 쓰기 트랜잭션. 놓으면(커밋하지 않으면) 롤백된다.
///
/// 항목을 넣는 메서드는 `position` 이 [`position_between`] 이 만드는 꼴이 아니면 쓰지 않고
/// [`Error::InvalidPosition`] 을 낸다. 그런 값이 들어가면 그 이웃에 넣으려는 나중의 `position_between` 이 원인과
/// 먼 자리에서 실패하기 때문이다.
///
/// 항목을 넣는 메서드는 같은 키가 톰스톤이면 되살린다(`created_at`·`device_id` 는 처음 만든 때 그대로,
/// 기록 DB와 같다). 값이 그대로면 행을 고치지 않고 `false` 를 돌려준다 — 2단계 동기화가 `updated_at` 으로
/// 나중 변경을 가리므로, 바꾸지 않은 행의 시각을 올리지 않는다.
pub struct SettingsWrite<'a> {
    pub(crate) tx: rusqlite::Transaction<'a>,
    device_id: DeviceId,
    now: UnixMillis,
    /// 이 트랜잭션이 실제로 고친 행. 커밋 전에 시각을 하나로 맞출 때 쓴다([`Self::settle_time`]).
    touched: RefCell<Vec<Touched>>,
    /// 고친 행들의 고치기 전 `updated_at` 중 가장 큰 값.
    floor: Cell<Option<UnixMillis>>,
}

struct Touched {
    table: &'static str,
    key_column: &'static str,
    key: String,
    inserted: bool,
}

impl SettingsWrite<'_> {
    /// 잠금을 잡은 뒤의 지금 행.
    pub fn read_all(&self) -> Result<SettingsSnapshot> {
        read_all(&self.tx)
    }

    /// 아직 처음 값을 넣지 않은 DB인가: 문서·항목 행이 톰스톤까지 하나도 없고 변경 기록도 없다. runtime 이 이것으로
    /// 처음 값을 넣을지와 「이번 실행에서 새로 만들었는가」를 정한다 — [`SettingsStore::created`] 는 마이그레이션을
    /// 커밋한 뒤 처음 값을 넣기 전에 죽으면 다음 실행에서 `false` 가 되어 빈 DB가 남는다. 톰스톤까지 세므로 사용자가
    /// 항목을 다 지운 DB는 비어 있지 않다(설정 DB의 톰스톤은 지우지 않는다).
    pub fn is_empty(&self) -> Result<bool> {
        is_empty(&self.tx)
    }

    /// 잠금을 잡은 뒤의 판 올림 뒤 할 일. [`SettingsStore::pending_upgrades`] 와 같다.
    pub fn pending_upgrades(&self) -> Result<Vec<String>> {
        pending_upgrades(&self.tx)
    }

    /// 판 올림 뒤 할 일 하나를 끝냈다고 적는다(행을 실제로 지운다). 없던 이름이면 `false`.
    pub fn finish_upgrade(&self, step: &str) -> Result<bool> {
        Ok(self
            .tx
            .execute("DELETE FROM settings_upgrade WHERE step = ?1", [step])?
            > 0)
    }

    /// 변경 기록 한 행의 `before` 를 바꾼다(판 올림 뒤 할 일만 쓴다 — 옛 기록을 새 판의 꼴로 옮겨 적을 때). 없는 ID 면
    /// `false`. 기록의 다른 열은 그대로다.
    pub fn set_change_before(&self, id: &SettingsChangeId, before: &str) -> Result<bool> {
        Ok(self.tx.execute(
            "UPDATE settings_change SET before = ?1 WHERE id = ?2",
            params![before, id],
        )? > 0)
    }

    /// 문서·항목 행 중 가장 이른 `created_at`(톰스톤 포함). 행이 없으면 `None`. 처음 값을 넣은 때에 가깝다.
    pub fn earliest_created_at(&self) -> Result<Option<UnixMillis>> {
        Ok(self.tx.query_row(
            "SELECT min(created_at) FROM ( \
             SELECT created_at FROM settings_document UNION ALL \
             SELECT created_at FROM profile UNION ALL \
             SELECT created_at FROM vocabulary_term UNION ALL \
             SELECT created_at FROM replacement)",
            [],
            |r| r.get(0),
        )?)
    }

    pub fn put_document(&self, name: &str, body: &str) -> Result<bool> {
        self.upsert(
            "settings_document",
            "name",
            name,
            "INSERT INTO settings_document \
             (name, device_id, created_at, updated_at, updated_by, deleted_at, body) \
             VALUES (?1, ?2, ?3, ?3, ?2, NULL, ?4) \
             ON CONFLICT (name) DO UPDATE SET \
             updated_at = excluded.updated_at, updated_by = excluded.updated_by, \
             deleted_at = NULL, body = excluded.body \
             WHERE deleted_at IS NOT NULL OR body IS NOT excluded.body",
            params![name, self.device_id, self.now, body],
        )
    }

    pub fn delete_document(&self, name: &str) -> Result<bool> {
        self.tombstone("settings_document", "name", name)
    }

    pub fn put_profile(&self, id: &str, position: &str, body: &str) -> Result<bool> {
        position::validated(position)?;
        self.upsert(
            "profile",
            "id",
            id,
            "INSERT INTO profile \
             (id, device_id, created_at, updated_at, updated_by, deleted_at, position, body) \
             VALUES (?1, ?2, ?3, ?3, ?2, NULL, ?4, ?5) \
             ON CONFLICT (id) DO UPDATE SET \
             updated_at = excluded.updated_at, updated_by = excluded.updated_by, deleted_at = NULL, \
             position = excluded.position, body = excluded.body \
             WHERE deleted_at IS NOT NULL OR position IS NOT excluded.position \
             OR body IS NOT excluded.body",
            params![id, self.device_id, self.now, position, body],
        )
    }

    pub fn delete_profile(&self, id: &str) -> Result<bool> {
        self.tombstone("profile", "id", id)
    }

    pub fn put_vocabulary_term(&self, term: &str, position: &str) -> Result<bool> {
        position::validated(position)?;
        self.upsert(
            "vocabulary_term",
            "term",
            term,
            "INSERT INTO vocabulary_term \
             (term, device_id, created_at, updated_at, updated_by, deleted_at, position) \
             VALUES (?1, ?2, ?3, ?3, ?2, NULL, ?4) \
             ON CONFLICT (term) DO UPDATE SET \
             updated_at = excluded.updated_at, updated_by = excluded.updated_by, \
             deleted_at = NULL, position = excluded.position \
             WHERE deleted_at IS NOT NULL OR position IS NOT excluded.position",
            params![term, self.device_id, self.now, position],
        )
    }

    pub fn delete_vocabulary_term(&self, term: &str) -> Result<bool> {
        self.tombstone("vocabulary_term", "term", term)
    }

    pub fn put_replacement(&self, match_text: &str, position: &str, body: &str) -> Result<bool> {
        position::validated(position)?;
        self.upsert(
            "replacement",
            "match_text",
            match_text,
            "INSERT INTO replacement \
             (match_text, device_id, created_at, updated_at, updated_by, deleted_at, position, body) \
             VALUES (?1, ?2, ?3, ?3, ?2, NULL, ?4, ?5) \
             ON CONFLICT (match_text) DO UPDATE SET \
             updated_at = excluded.updated_at, updated_by = excluded.updated_by, deleted_at = NULL, \
             position = excluded.position, body = excluded.body \
             WHERE deleted_at IS NOT NULL OR position IS NOT excluded.position \
             OR body IS NOT excluded.body",
            params![match_text, self.device_id, self.now, position, body],
        )
    }

    pub fn delete_replacement(&self, match_text: &str) -> Result<bool> {
        self.tombstone("replacement", "match_text", match_text)
    }

    /// 가져온 언어 팩 한 행을 넣는다(D-76 작업 C). 같은 `id` 가 톰스톤이면 되살린다. 값이 그대로면 고치지 않고 `false`.
    /// 동기화하지 않는 표라 `updated_by` 가 없고, 커밋 전 시각 맞추기([`Self::settle_time`])에도 들지 않는다 — 그
    /// 시각 규칙은 동기화의 행 단위 마지막 수정 우선을 위한 것이다.
    pub fn put_language_pack(&self, id: &str, revision: u32, body: &str) -> Result<bool> {
        Ok(self
            .tx
            .prepare_cached(
                "INSERT INTO language_pack \
             (id, device_id, created_at, updated_at, deleted_at, revision, body) \
             VALUES (?1, ?2, ?3, ?3, NULL, ?4, ?5) \
             ON CONFLICT (id) DO UPDATE SET \
             updated_at = excluded.updated_at, deleted_at = NULL, \
             revision = excluded.revision, body = excluded.body \
             WHERE deleted_at IS NOT NULL OR revision IS NOT excluded.revision \
             OR body IS NOT excluded.body",
            )?
            .execute(params![id, self.device_id, self.now, revision, body])?
            > 0)
    }

    /// 가져온 언어 팩 한 행을 지운다(톰스톤). 없거나 이미 지웠으면 `false`.
    pub fn delete_language_pack(&self, id: &str) -> Result<bool> {
        Ok(self
            .tx
            .prepare_cached(
                "UPDATE language_pack SET deleted_at = ?1, updated_at = ?1 \
             WHERE id = ?2 AND deleted_at IS NULL",
            )?
            .execute(params![self.now, id])?
            > 0)
    }

    /// 변경 기록 한 행을 더하고, [`SETTINGS_CHANGE_KEEP`] 개를 넘는 오래된 행은 실제로 지운다. 「오래된」은
    /// 넣은 순서(`seq`)다 — 시각으로 가리면 시계가 뒤로 간 뒤 방금 넣은 행이 가장 오래된 것으로 보여 바로 지워진다.
    pub fn record_change(
        &self,
        source: SettingsChangeSource,
        kinds: &[&str],
        before: &str,
    ) -> Result<SettingsChange> {
        let id = next_ulid(std::time::SystemTime::now()).ok_or(Error::IdOverflow)?;
        let change = SettingsChange {
            id: SettingsChangeId::from_ulid(id),
            device_id: self.device_id,
            created_at: self.now,
            source,
            kinds: kinds.iter().map(|k| (*k).to_owned()).collect(),
            before: SensitiveText::new(before),
        };
        let kinds_json = serde_json::to_string(&change.kinds).expect("string list serializes");
        self.tx.execute(
            "INSERT INTO settings_change \
             (id, seq, device_id, created_at, updated_at, source, kinds, before) \
             VALUES (?1, (SELECT coalesce(max(seq), 0) + 1 FROM settings_change), \
             ?2, ?3, ?3, ?4, ?5, ?6)",
            params![
                change.id,
                change.device_id,
                change.created_at,
                change.source,
                kinds_json,
                before
            ],
        )?;
        self.tx.execute(
            "DELETE FROM settings_change WHERE seq NOT IN \
             (SELECT seq FROM settings_change ORDER BY seq DESC LIMIT ?1)",
            [SETTINGS_CHANGE_KEEP],
        )?;
        Ok(change)
    }

    /// 되돌리기가 잠금 안에서 기록을 읽을 때.
    pub fn get_change(&self, id: &SettingsChangeId) -> Result<Option<SettingsChange>> {
        get_change(&self.tx, id)
    }

    pub fn recent_changes(&self, limit: u32) -> Result<Vec<SettingsChange>> {
        recent_changes(&self.tx, limit)
    }

    // `table`·`key_column` 은 이 파일 안의 상수만 넘긴다. 바깥 입력을 SQL 에 이어 붙이지 않는다.
    fn upsert(
        &self,
        table: &'static str,
        key_column: &'static str,
        key: &str,
        sql: &str,
        params: impl rusqlite::Params,
    ) -> Result<bool> {
        let before = self.updated_at_of(table, key_column, key)?;
        let changed = self.tx.prepare_cached(sql)?.execute(params)? > 0;
        if changed {
            self.touch(table, key_column, key, before);
        }
        Ok(changed)
    }

    fn tombstone(&self, table: &'static str, key_column: &'static str, key: &str) -> Result<bool> {
        let before = self.updated_at_of(table, key_column, key)?;
        let sql = format!(
            "UPDATE {table} SET deleted_at = ?1, updated_at = ?1, updated_by = ?2 \
             WHERE {key_column} = ?3 AND deleted_at IS NULL"
        );
        let changed =
            self.tx
                .prepare_cached(&sql)?
                .execute(params![self.now, self.device_id, key])?
                > 0;
        if changed {
            self.touch(table, key_column, key, before);
        }
        Ok(changed)
    }

    fn updated_at_of(
        &self,
        table: &'static str,
        key_column: &'static str,
        key: &str,
    ) -> Result<Option<UnixMillis>> {
        let sql = format!("SELECT updated_at FROM {table} WHERE {key_column} = ?1");
        Ok(self
            .tx
            .prepare_cached(&sql)?
            .query_row([key], |r| r.get(0))
            .optional()?)
    }

    fn touch(
        &self,
        table: &'static str,
        key_column: &'static str,
        key: &str,
        before: Option<UnixMillis>,
    ) {
        let mut touched = self.touched.borrow_mut();
        // 같은 트랜잭션에서 한 행을 두 번 고치면 두 번째의 「고치기 전」은 이 트랜잭션의 시각이라 보지 않는다.
        if touched.iter().any(|t| t.table == table && t.key == key) {
            return;
        }
        if let Some(before) = before {
            self.floor
                .set(Some(self.floor.get().map_or(before, |f| f.max(before))));
        }
        touched.push(Touched {
            table,
            key_column,
            key: key.to_owned(),
            inserted: before.is_none(),
        });
    }

    /// 커밋 바로 전: 고친 행의 시각을 `max(지금, floor + 1)` 하나로 맞춘다. 대개 `floor` 가 지금보다 작아 아무것도
    /// 하지 않는다. 행을 쓸 때 시각을 미리 알 수 없는 것은 어느 행을 고칠지가 `f` 가 끝나야 정해지기 때문이다.
    fn settle_time(&self) -> Result<()> {
        let Some(floor) = self.floor.get() else {
            return Ok(());
        };
        let at = UnixMillis(floor.0.saturating_add(1));
        if at <= self.now {
            return Ok(());
        }
        for t in self.touched.borrow().iter() {
            let (table, key_column) = (t.table, t.key_column);
            let created = if t.inserted { "?1" } else { "created_at" };
            let sql = format!(
                "UPDATE {table} SET updated_at = ?1, created_at = {created}, \
                 deleted_at = CASE WHEN deleted_at IS NULL THEN NULL ELSE ?1 END \
                 WHERE {key_column} = ?2"
            );
            self.tx.prepare_cached(&sql)?.execute(params![at, t.key])?;
        }
        Ok(())
    }
}

fn open_app(
    path: &Path,
    migrations: &Migrations<'_>,
    latest: u32,
) -> Result<SettingsStore, SettingsOpenError> {
    use SettingsOpenError::{TooNew, Unreadable, UpgradeFailed};

    if path.exists() {
        reject_newer(path, latest)?;
    }
    let mut conn = Connection::open(path).map_err(|e| Unreadable(e.into()))?;
    // 기록 DB와 같은 이유로 무엇보다 먼저 건다(store.rs `BUSY_TIMEOUT`).
    conn.busy_timeout(crate::store::BUSY_TIMEOUT)
        .map_err(|e| Unreadable(e.into()))?;
    // SQLite DB가 아니면 여기서 드러난다. 더 새 판은 위에서 걸렀고, 이 검사는 그 사이에 다른 프로세스가 올린 경우다.
    let found = user_version(&conn).map_err(Unreadable)?;
    if found > latest {
        return Err(TooNew {
            found,
            supported: latest,
        });
    }
    let mode: String = conn
        .query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))
        .map_err(|e| Unreadable(e.into()))?;
    if !mode.eq_ignore_ascii_case("wal") {
        return Err(Unreadable(Error::JournalMode(mode)));
    }
    if found > 0 && found < latest {
        backup_before_upgrade(&conn, path, found).map_err(UpgradeFailed)?;
    }
    migrations
        .to_latest(&mut conn)
        .map_err(|e| UpgradeFailed(e.into()))?;
    Ok(SettingsStore {
        conn,
        created: found == 0,
    })
}

fn open_existing_with(
    path: &Path,
    flags: OpenFlags,
    latest: u32,
) -> Result<SettingsStore, SettingsOpenError> {
    use SettingsOpenError::{Missing, TooNew, TooOld, Unreadable};

    // SQLite 의 「열 수 없음」은 없는 파일과 권한 문제를 가리지 않는다. CLI 는 둘을 다르게 알리므로 먼저 본다.
    if !path.exists() {
        return Err(Missing);
    }
    if flags.contains(OpenFlags::SQLITE_OPEN_READ_WRITE) {
        reject_newer(path, latest)?;
    }
    let conn = Connection::open_with_flags(path, flags).map_err(|e| Unreadable(e.into()))?;
    conn.busy_timeout(crate::store::BUSY_TIMEOUT)
        .map_err(|e| Unreadable(e.into()))?;
    let found = user_version(&conn).map_err(Unreadable)?;
    if found > latest {
        return Err(TooNew {
            found,
            supported: latest,
        });
    }
    if found < latest {
        return Err(TooOld {
            found,
            supported: latest,
        });
    }
    Ok(SettingsStore {
        conn,
        created: false,
    })
}

/// 이미 있는 파일의 판을 읽기 전용 연결로 보고 더 새 판이면 [`SettingsOpenError::TooNew`].
///
/// 읽기 쓰기 연결로 판을 보면 안 된다. 그 연결이 마지막으로 닫히면서 남은 `-wal` 을 본 파일에 옮겨 쓰고
/// `-wal` 을 지운다 — 내용은 같아도 더 새 판 앱의 파일을 바꾼 것이다. 읽기 전용 연결은 닫을 때 체크포인트하지
/// 않는다(`newer_schema_with_a_leftover_wal_is_left_alone`). `immutable` URI 는 쓰지 않는다 — WAL 을 아예
/// 보지 않아, 판 올리기가 아직 WAL 에만 있으면 옛 판으로 읽는다.
fn reject_newer(path: &Path, latest: u32) -> Result<(), SettingsOpenError> {
    use SettingsOpenError::{TooNew, Unreadable};

    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags).map_err(|e| Unreadable(e.into()))?;
    conn.busy_timeout(crate::store::BUSY_TIMEOUT)
        .map_err(|e| Unreadable(e.into()))?;
    let found = user_version(&conn).map_err(Unreadable)?;
    if found > latest {
        return Err(TooNew {
            found,
            supported: latest,
        });
    }
    Ok(())
}

fn read_all(conn: &Connection) -> Result<SettingsSnapshot> {
    fn rows<T>(
        conn: &Connection,
        sql: &str,
        map: fn(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>> {
        let mut stmt = conn.prepare_cached(sql)?;
        let rows = stmt.query_map([], map)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    Ok(SettingsSnapshot {
        documents: rows(
            conn,
            "SELECT * FROM settings_document WHERE deleted_at IS NULL ORDER BY name",
            |r| {
                Ok(SettingsDocument {
                    name: r.get("name")?,
                    device_id: r.get("device_id")?,
                    created_at: r.get("created_at")?,
                    updated_at: r.get("updated_at")?,
                    updated_by: r.get("updated_by")?,
                    deleted_at: r.get("deleted_at")?,
                    body: r.get("body")?,
                })
            },
        )?,
        profiles: rows(
            conn,
            "SELECT * FROM profile WHERE deleted_at IS NULL ORDER BY position, id",
            |r| {
                Ok(SettingsProfile {
                    id: r.get("id")?,
                    device_id: r.get("device_id")?,
                    created_at: r.get("created_at")?,
                    updated_at: r.get("updated_at")?,
                    updated_by: r.get("updated_by")?,
                    deleted_at: r.get("deleted_at")?,
                    position: r.get("position")?,
                    body: r.get("body")?,
                })
            },
        )?,
        vocabulary_terms: rows(
            conn,
            "SELECT * FROM vocabulary_term WHERE deleted_at IS NULL ORDER BY position, term",
            |r| {
                Ok(SettingsVocabularyTerm {
                    term: r.get("term")?,
                    device_id: r.get("device_id")?,
                    created_at: r.get("created_at")?,
                    updated_at: r.get("updated_at")?,
                    updated_by: r.get("updated_by")?,
                    deleted_at: r.get("deleted_at")?,
                    position: r.get("position")?,
                })
            },
        )?,
        replacements: rows(
            conn,
            "SELECT * FROM replacement WHERE deleted_at IS NULL ORDER BY position, match_text",
            |r| {
                Ok(SettingsReplacement {
                    match_text: r.get("match_text")?,
                    device_id: r.get("device_id")?,
                    created_at: r.get("created_at")?,
                    updated_at: r.get("updated_at")?,
                    updated_by: r.get("updated_by")?,
                    deleted_at: r.get("deleted_at")?,
                    position: r.get("position")?,
                    body: r.get("body")?,
                })
            },
        )?,
        language_packs: rows(
            conn,
            "SELECT * FROM language_pack WHERE deleted_at IS NULL ORDER BY id",
            |r| {
                Ok(SettingsLanguagePack {
                    id: r.get("id")?,
                    device_id: r.get("device_id")?,
                    created_at: r.get("created_at")?,
                    updated_at: r.get("updated_at")?,
                    deleted_at: r.get("deleted_at")?,
                    revision: r.get("revision")?,
                    body: r.get("body")?,
                })
            },
        )?,
    })
}

fn pending_upgrades(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare_cached("SELECT step FROM settings_upgrade ORDER BY step")?;
    let steps = stmt
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(steps)
}

fn is_empty(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT NOT EXISTS (SELECT 1 FROM settings_document) \
         AND NOT EXISTS (SELECT 1 FROM profile) \
         AND NOT EXISTS (SELECT 1 FROM vocabulary_term) \
         AND NOT EXISTS (SELECT 1 FROM replacement) \
         AND NOT EXISTS (SELECT 1 FROM settings_change)",
        [],
        |r| r.get(0),
    )?)
}

fn recent_changes(conn: &Connection, limit: u32) -> Result<Vec<SettingsChange>> {
    let mut stmt =
        conn.prepare_cached("SELECT * FROM settings_change ORDER BY seq DESC LIMIT ?1")?;
    let rows = stmt.query_map([limit], change_from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn get_change(conn: &Connection, id: &SettingsChangeId) -> Result<Option<SettingsChange>> {
    Ok(conn
        .query_row(
            "SELECT * FROM settings_change WHERE id = ?1",
            [id],
            change_from_row,
        )
        .optional()?)
}

fn change_from_row(row: &Row<'_>) -> rusqlite::Result<SettingsChange> {
    let kinds: String = row.get("kinds")?;
    let kinds = serde_json::from_str(&kinds).map_err(|e| {
        let index = row.as_ref().column_index("kinds").unwrap_or(0);
        rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(SettingsChange {
        id: row.get("id")?,
        device_id: row.get("device_id")?,
        created_at: row.get("created_at")?,
        source: row.get("source")?,
        kinds,
        before: row.get("before")?,
    })
}
