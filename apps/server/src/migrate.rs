//! 옛 서버 둘(동기화 `sync.db`, 릴레이 `relay.db`·`relay.yaml`)의 데이터를 빈 데이터 폴더로 옮긴다(D-91 「배포와
//! 옮기기」). 원본은 파일을 읽기만 한다: SQLite 로 열면 원본 옆에 `-shm`·`-wal` 이 생기므로 사본을 연다. 모든 일은
//! 대상 안의 임시 폴더에서 하고, 끝까지 성공한 뒤에만 이름을 바꿔 자리에 놓는다.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};
use rusqlite::Connection;
use talkloft_relay::RelayConfig;
use talkloft_sync_server::Db;
use talkloft_sync_server::db::{DB_FILE, LEGACY_DB_FILE};

use crate::LEGACY_RELAY_DB_FILE;
use crate::relay_store::{CONFIG_FILE, RELAY_DIR, prepare_private_dir};

/// 옮기는 동안 대상 안에 두는 임시 폴더의 이름 앞부분.
const WORK_PREFIX: &str = ".migrate-";

/// 옛 릴레이의 토큰을 받는 계정의 이름.
const RELAY_ACCOUNT_NAME: &str = "가져온 릴레이 기기";

/// 옮길 원본. 저마다 선택이고 하나는 있어야 한다.
#[derive(Clone, Debug)]
pub struct MigrateSources {
    /// 옛 동기화 서버의 데이터 폴더.
    pub sync_data: Option<PathBuf>,
    /// 옛 릴레이의 데이터 폴더.
    pub relay_data: Option<PathBuf>,
    /// 옛 릴레이의 `relay.yaml`.
    pub relay_config: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct MigrateReport {
    /// 옮긴 뒤의 계정 수.
    pub accounts: u64,
    /// 옮긴 릴레이 토큰 수.
    pub relay_devices: u64,
    /// 여기서 읽지 못한 키 참조(`llm[0].api_key: <까닭>`).
    pub unreadable_keys: Vec<String>,
}

/// `target` 은 새 서버의 데이터 폴더다. 이미 쓰는 폴더이거나 원본 폴더(그 안)이면 아무것도 바꾸지 않고 거절한다.
pub fn migrate(target: &Path, from: &MigrateSources, now: i64) -> anyhow::Result<MigrateReport> {
    if from.sync_data.is_none() && from.relay_data.is_none() && from.relay_config.is_none() {
        bail!("nothing to move: give --sync-data, --relay-data or --relay-config");
    }
    refuse_source_as_target(target, from)?;
    refuse_used_target(target)?;

    // 원본이 빠졌거나 설정이 틀렸으면 아무것도 만들기 전에 끝낸다.
    let sync_db = existing(from.sync_data.as_deref(), LEGACY_DB_FILE)?;
    let relay_db = existing(from.relay_data.as_deref(), LEGACY_RELAY_DB_FILE)?;
    let config = from.relay_config.as_deref().map(read_config).transpose()?;

    std::fs::create_dir_all(target)
        .with_context(|| format!("create the data folder {}", target.display()))?;
    // 버리면 지워진다. 프로세스가 죽어 남으면 `open_db` 가 끝나지 않은 옮기기로 안다.
    let work = work_dir(target)?;

    let new_db = work.path().join(DB_FILE);
    if let Some(source) = &sync_db {
        copy_database(source, &new_db)?;
        check_old_database(&new_db, 1..=2).with_context(|| format!("read {}", source.display()))?;
    }
    let tokens = match &relay_db {
        Some(source) => {
            let copy = work.path().join(LEGACY_RELAY_DB_FILE);
            copy_database(source, &copy)?;
            read_tokens(&copy).with_context(|| format!("read {}", source.display()))?
        }
        None => Vec::new(),
    };

    // 열면 판이 올라간다.
    let db = Db::open(&new_db).context("upgrade the database")?;
    if !tokens.is_empty() {
        let account = db.create_account(RELAY_ACCOUNT_NAME, true, now)?;
        for token in &tokens {
            db.import_relay_token(
                &account,
                &token.name,
                &token.hash,
                token.created_at,
                token.last_used_at,
            )
            .context("move a relay device")?;
        }
    }
    let accounts = db.accounts()?.len() as u64;
    drop(db);
    checkpoint(&new_db)?;

    let unreadable_keys = match config {
        Some((bytes, parsed)) => {
            std::fs::write(work.path().join(CONFIG_FILE), bytes)?;
            parsed.missing_keys()
        }
        None => Vec::new(),
    };
    place(work.path(), target, from.relay_config.is_some())?;

    Ok(MigrateReport {
        accounts,
        relay_devices: tokens.len() as u64,
        unreadable_keys,
    })
}

/// `dir` 에 있는 임시 폴더의 이름. 옮기는 중이거나 옮기다 죽어 남은 것이다. 없는 폴더는 빈 목록이다.
pub fn unfinished(dir: &Path) -> std::io::Result<Vec<String>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut found = Vec::new();
    for entry in entries {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name.starts_with(WORK_PREFIX) {
            found.push(name);
        }
    }
    found.sort();
    Ok(found)
}

/// 토큰 해시와 봉투의 사본이 들어 0700 이다.
fn work_dir(target: &Path) -> anyhow::Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(WORK_PREFIX);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    builder
        .tempdir_in(target)
        .context("create a temporary folder in the data folder")
}

/// `server.db` 가 옮기기를 마친 표시라 마지막에 놓는다. 어느 이름 바꾸기든 실패하면 놓은 것을 도로 치운다.
fn place(work: &Path, target: &Path, with_config: bool) -> anyhow::Result<()> {
    // 시작한 뒤에 다른 실행이 놓은 것을 덮지 않는다.
    refuse_used_target(target)?;
    let relay = target.join(RELAY_DIR);
    let config = relay.join(CONFIG_FILE);
    let made_relay = with_config && !relay.try_exists()?;
    let mut placed_config = false;
    let placed = (|| {
        if with_config {
            prepare_private_dir(&relay).with_context(|| format!("prepare {}", relay.display()))?;
            std::fs::rename(work.join(CONFIG_FILE), &config).context("put relay.yaml in place")?;
            placed_config = true;
        }
        std::fs::rename(work.join(DB_FILE), target.join(DB_FILE)).context("put server.db in place")
    })();
    if placed.is_err() {
        if placed_config {
            let _ = std::fs::remove_file(&config);
        }
        if made_relay {
            let _ = std::fs::remove_dir(&relay);
        }
    }
    placed
}

/// 대상이 원본 폴더이거나 그 안이면 원본 폴더에 파일이 생긴다. 아직 없는 대상은 있는 조상까지 올라가 본다.
fn refuse_source_as_target(target: &Path, from: &MigrateSources) -> anyhow::Result<()> {
    let target = std::path::absolute(target)?;
    let existing = target
        .ancestors()
        .find_map(|p| p.canonicalize().ok())
        .context("resolve the data folder")?;
    for source in [&from.sync_data, &from.relay_data].into_iter().flatten() {
        let Ok(source) = source.canonicalize() else {
            continue;
        };
        ensure!(
            !existing.ancestors().any(|p| same_folder(p, &source)),
            "the data folder is inside the source folder {}; use another, empty folder",
            source.display()
        );
    }
    // 설정 파일이 든 폴더는 그 안까지 막지 않는다: compose 폴더 아래에 새 데이터 폴더를 두는 것은 흔하다.
    let config_dir = from
        .relay_config
        .as_deref()
        .and_then(|p| p.canonicalize().ok());
    if let Some(dir) = config_dir.as_deref().and_then(Path::parent)
        && target.canonicalize().is_ok_and(|t| same_folder(&t, dir))
    {
        bail!(
            "the data folder is the source folder of relay.yaml ({}); use another, empty folder",
            dir.display()
        );
    }
    Ok(())
}

/// 경로 글자가 달라도(대소문자를 가리지 않는 파일 시스템, 두 번 붙인 볼륨) 같은 폴더를 알아본다.
fn same_folder(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (std::fs::metadata(a), std::fs::metadata(b)) {
            (Ok(a), Ok(b)) => (a.dev(), a.ino()) == (b.dev(), b.ino()),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        a == b
    }
}

fn refuse_used_target(target: &Path) -> anyhow::Result<()> {
    let used = [
        DB_FILE.to_owned(),
        format!("{DB_FILE}-wal"),
        format!("{DB_FILE}-shm"),
        LEGACY_DB_FILE.to_owned(),
        LEGACY_RELAY_DB_FILE.to_owned(),
        format!("{RELAY_DIR}/{CONFIG_FILE}"),
    ];
    for name in used {
        // `relay` 가 파일이면 그 아래는 없는 것이다. 마지막 단계에서 걸린다.
        ensure!(
            !target.join(&name).exists(),
            "{} already has `{name}`; this command moves only into a data folder that no server has \
             used (do not delete data in use to make room)",
            target.display()
        );
    }
    Ok(())
}

fn existing(dir: Option<&Path>, file: &str) -> anyhow::Result<Option<PathBuf>> {
    let Some(dir) = dir else { return Ok(None) };
    let path = dir.join(file);
    ensure!(path.is_file(), "{} has no `{file}`", dir.display());
    Ok(Some(path))
}

/// 옛 릴레이는 틀린 설정으로 뜨지 않았다. 여기서 틀리면 키 참조를 살필 수 없어 옮기지 않는다.
fn read_config(path: &Path) -> anyhow::Result<(Vec<u8>, RelayConfig)> {
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let text = std::str::from_utf8(&bytes)
        .with_context(|| format!("{} is not UTF-8 text", path.display()))?;
    let parsed = RelayConfig::parse(path, text)
        .context("relay.yaml is not valid; fix it or leave out --relay-config")?;
    Ok((bytes, parsed))
}

/// DB 와 `-wal` 만 복사한다(`-shm` 은 SQLite 가 다시 만든다). 도는 원본의 사본은 행을 잃고도 내용 검사를 지날 수
/// 있어, 누가 쥐고 있는지 먼저 보고 복사한 뒤 원본과 다시 견준다.
fn copy_database(from: &Path, to: &Path) -> anyhow::Result<()> {
    copy_database_with(from, to, || {})
}

/// `between` 은 복사와 견주기 사이에 돈다. 시험이 그 사이에 원본을 바꾼다.
fn copy_database_with(from: &Path, to: &Path, between: impl FnOnce()) -> anyhow::Result<()> {
    // 원본이 둘이라 어느 서버를 멈출지 파일로 알린다.
    let still_running = || {
        format!(
            "the old server is still running ({} is in use); stop it and migrate again",
            from.display()
        )
    };
    #[cfg(unix)]
    ensure!(!is_locked(from)?, still_running());
    // `fs::copy` 는 읽기 전용 권한까지 옮기므로 내용만 옮긴다.
    for suffix in ["", "-wal"] {
        let source = with_suffix(from, suffix);
        let mut reader = match std::fs::File::open(&source) {
            Ok(file) => file,
            Err(e) if !suffix.is_empty() && e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e).with_context(|| format!("read {}", source.display())),
        };
        std::io::copy(
            &mut reader,
            &mut std::fs::File::create(with_suffix(to, suffix))?,
        )
        .with_context(|| format!("copy {}", source.display()))?;
    }
    between();
    // `-wal` 이 생기거나 사라진 것도 다름이다.
    for suffix in ["", "-wal"] {
        let source = read_if_present(&with_suffix(from, suffix))?;
        ensure!(
            source == read_if_present(&with_suffix(to, suffix))?,
            still_running()
        );
    }
    Ok(())
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn read_if_present(path: &Path) -> anyhow::Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("read {}", path.display())),
    }
}

/// 다른 프로세스가 SQLite 연결을 쥐고 있는가. SQLite 는 연결을 쥔 동안 DB 파일의 공유 잠금 구간을 잠근다. 묻기만
/// 하므로 원본은 그대로다. 물을 수 없는 파일 시스템이면 아니라고 답하고 복사 뒤의 견주기에 맡긴다.
#[cfg(unix)]
fn is_locked(path: &Path) -> anyhow::Result<bool> {
    use std::os::fd::AsRawFd;

    /// SQLite 의 `SHARED_FIRST`·`SHARED_SIZE`.
    const SHARED_FIRST: libc::off_t = 0x4000_0002;
    const SHARED_SIZE: libc::off_t = 510;

    let file = std::fs::File::open(path).with_context(|| format!("read {}", path.display()))?;
    // SAFETY: `flock` 은 정수 칸만 있는 C 구조체라 0 으로 채운 값이 옳다.
    let mut lock: libc::flock = unsafe { std::mem::zeroed() };
    lock.l_type = libc::F_WRLCK as _;
    lock.l_whence = libc::SEEK_SET as _;
    lock.l_start = SHARED_FIRST;
    lock.l_len = SHARED_SIZE;
    // SAFETY: 열린 파일의 fd 와 살아 있는 `flock` 을 넘기고, `F_GETLK` 는 그 구조체에만 쓴다.
    let asked = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETLK, &mut lock) };
    Ok(asked == 0 && i64::from(lock.l_type) != i64::from(libc::F_UNLCK))
}

/// 빈 파일이나 다른 DB 를 판 올리기에 넘기면 빈 서버가 만들어진다. 판 번호와 내용 검사로 거른다.
fn check_old_database(
    path: &Path,
    versions: std::ops::RangeInclusive<u32>,
) -> anyhow::Result<Connection> {
    let conn = Connection::open(path)?;
    let version: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    ensure!(
        versions.contains(&version),
        "database version {version} is not one this command moves"
    );
    let check: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    ensure!(check == "ok", "the database is damaged");
    Ok(conn)
}

struct OldToken {
    name: String,
    hash: Vec<u8>,
    created_at: i64,
    last_used_at: Option<i64>,
}

fn read_tokens(path: &Path) -> anyhow::Result<Vec<OldToken>> {
    let conn = check_old_database(path, 1..=1)?;
    let mut stmt = conn.prepare(
        "SELECT name, token_hash, created_at, last_used_at FROM token ORDER BY created_at, name",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(OldToken {
            name: r.get(0)?,
            hash: r.get(1)?,
            created_at: r.get(2)?,
            last_used_at: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// 이름을 바꾸는 것은 DB 파일 하나라 `-wal` 의 내용이 모두 그 안에 있어야 한다.
fn checkpoint(path: &Path) -> anyhow::Result<()> {
    let conn = Connection::open(path)?;
    let busy: i64 = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
    ensure!(busy == 0, "the new database is in use");
    Ok(())
}

#[cfg(test)]
mod tests;
