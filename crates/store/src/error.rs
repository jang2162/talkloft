/// 저장소 오류. 쿼리 값은 바인딩 매개변수로만 넘기므로 rusqlite 오류 문구에 행 내용이 들어가지 않는다.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("migration: {0}")]
    Migration(#[from] rusqlite_migration::Error),
    /// WAL 을 켤 수 없는 파일 시스템 등. 앱이 쓰는 중에 CLI 가 읽으려면 WAL 이어야 한다(D-17).
    #[error("journal_mode is {0:?}, expected \"wal\"")]
    JournalMode(String),
    /// 읽기 전용 열기에서, 이 판보다 새 앱이 마이그레이션한 DB다(D-17: 옛 CLI 가 새 DB를 연다).
    #[error(
        "database schema version {found} is newer than this build supports ({supported}); update talkloft"
    )]
    SchemaTooNew { found: u32, supported: u32 },
    /// 읽기 전용 열기에서, 아직 이 판까지 마이그레이션하지 않은 DB다. 읽기 전용 열기는 마이그레이션을
    /// 돌리지 않으므로 앱(또는 [`Store::open`](crate::Store::open))이 한 번 열어 올려야 한다.
    #[error(
        "database schema version {found} is older than this build expects ({supported}); open the talkloft app once to upgrade it"
    )]
    SchemaTooOld { found: u32, supported: u32 },
    /// 판 올리기 전 백업과 설정 DB 옮기기의 파일 작업.
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    /// [`position_between`](crate::position_between) 에 넘긴 값이 그 함수가 만드는 꼴이 아니거나 순서가 거꾸로다.
    #[error("invalid settings position")]
    InvalidPosition,
    /// 동기화로 받은 기록 행의 모양이 틀렸다(정규 ULID 가 아닌 ID 등).
    #[error("invalid history row: {0}")]
    InvalidHistoryRow(&'static str),
    /// 같은 밀리초 안에서 ULID 난수 부분이 넘쳤다.
    #[error("ULID generator overflowed")]
    IdOverflow,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
