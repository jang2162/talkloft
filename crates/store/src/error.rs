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
    /// 같은 밀리초 안에서 ULID 난수 부분이 넘쳤다.
    #[error("ULID generator overflowed")]
    IdOverflow,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
