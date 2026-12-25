//! `talkloft-server`: 동기화 서버와 모델 릴레이를 한 프로세스, 한 포트로 연다(D-91). 두 라이브러리를 함께 아는 것은
//! 이 크레이트뿐이다. 동기화는 암호문만, 릴레이는 평문을 메모리에서만 다루는 규칙은 각 라이브러리가 지킨다.

pub mod admin;
pub mod device;
pub mod migrate;
pub mod qr;
pub mod relay_store;
pub mod usage;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;

use anyhow::{Context, bail};
use talkloft_relay::{HealthTiming, SessionSettings};
use talkloft_relay_proto::ConnectUri;
use talkloft_sync_server::Db;
use talkloft_sync_server::db::{DB_FILE, LEGACY_DB_FILE, migrate_in};
pub use talkloft_sync_server::guard::TrustedProxies;

pub use device::DbAuth;
pub use relay_store::{RelayState, RelayStore};
pub use usage::UsageRecorder;

/// 기기 주소의 기본 듣기 주소. 컨테이너는 `0.0.0.0:8787` 로 바꾼다.
pub const DEFAULT_LISTEN: &str = "127.0.0.1:8787";

/// 옛 릴레이의 토큰 DB 파일 이름.
pub(crate) const LEGACY_RELAY_DB_FILE: &str = "relay.db";

/// 켜는 쪽(`TALKLOFT_ROLES`). 꺼진 쪽의 주소는 404 다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Roles {
    pub sync: bool,
    pub relay: bool,
}

impl FromStr for Roles {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (sync, relay) = match text {
            "sync,relay" => (true, true),
            "sync" => (true, false),
            "relay" => (false, true),
            _ => return Err("use `sync,relay`, `sync` or `relay`".to_owned()),
        };
        Ok(Self { sync, relay })
    }
}

#[derive(Clone, Debug)]
pub struct ServerOptions {
    pub data_dir: PathBuf,
    pub roles: Roles,
    /// 기기가 이 서버에 닿는 주소. 초대·연결 링크의 앞부분이다.
    pub public_url: Option<String>,
    pub admin: Option<AdminOptions>,
    /// DB 를 열 때 판을 올린다. 거짓이면 옛 판의 DB 를 거절한다.
    pub migrate_on_start: bool,
    /// 릴레이가 동시에 여는 세션 수(모든 계정). 세션 하나가 가장 나쁜 경우 약 38 MB 를 쥔다.
    pub max_sessions: usize,
    /// `X-Forwarded-For` 를 믿을 앞단(`TRUST_PROXY`).
    pub trust_proxy: Option<TrustedProxies>,
}

#[derive(Clone, Debug)]
pub struct AdminOptions {
    pub listen: SocketAddr,
    pub public_url: Option<reqwest::Url>,
}

// ---- 관리 명령과 콘솔이 함께 쓰는 링크와 기간 ----

/// 초대가 살아 있는 날 수의 범위.
pub const INVITE_DAYS: std::ops::RangeInclusive<u32> = 1..=90;

/// 초대의 수명(밀리초). [`INVITE_DAYS`] 밖이면 `None`.
pub fn invite_ttl_ms(days: u32) -> Option<i64> {
    INVITE_DAYS
        .contains(&days)
        .then(|| i64::from(days) * 24 * 60 * 60 * 1000)
}

/// 링크의 앞부분이 될 공개 주소. compose 가 빈 값으로 넘길 수 있어 빈 주소는 「주소 없음」이다.
pub fn link_base(public_url: Option<&str>) -> Option<&str> {
    let url = public_url?.trim().trim_end_matches('/');
    (!url.is_empty()).then_some(url)
}

/// 초대 링크. `prefix` 는 `talkloft_sync_proto::path` 의 초대·복구 앞부분이다.
pub fn invite_link(base: &str, prefix: &str, code: &str) -> String {
    format!("{base}{prefix}{code}")
}

/// 릴레이 연결 링크. 기기가 읽지 못할 주소면 `None`.
pub fn relay_link(base: &str, token: &str) -> Option<String> {
    let uri = ConnectUri {
        base_url: base.to_owned(),
        token: token.to_owned(),
    }
    .to_uri();
    ConnectUri::parse(&uri).is_ok().then_some(uri)
}

/// 만들기 전에 [`relay_link`] 가 되는 주소인지 본다 — 만든 뒤에 실패하면 토큰을 볼 길이 없다.
pub fn is_link_base(base: &str) -> bool {
    relay_link(base, &"x".repeat(43)).is_some()
}

/// 연 서버. 듣기는 [`run`] 이 한다.
pub struct Server {
    pub db: Arc<Db>,
    /// 릴레이를 켜지 않았으면 `None`.
    pub relay: Option<Arc<RelayStore>>,
    pub usage: Arc<UsageRecorder>,
    pub options: ServerOptions,
}

impl Server {
    /// 데이터 폴더를 열고 릴레이 설정을 읽는다. 릴레이의 작업을 띄우므로 tokio 런타임 안에서 부른다.
    pub fn open(options: ServerOptions) -> anyhow::Result<Self> {
        let dir = &options.data_dir;
        let db = Arc::new(open_db(dir, options.migrate_on_start)?);
        let usage = Arc::new(UsageRecorder::new(db.clone()));
        let relay = if options.roles.relay {
            Some(Arc::new(RelayStore::open(
                &dir.join(relay_store::RELAY_DIR),
                Arc::new(DbAuth(db.clone())),
                SessionSettings {
                    max_sessions: options.max_sessions,
                    ..SessionSettings::default()
                },
                HealthTiming::default(),
                usage.clone(),
            )?))
        } else {
            None
        };
        Ok(Self {
            db,
            relay,
            usage,
            options,
        })
    }

    /// 기기 주소의 라우터.
    pub fn device_router(&self) -> axum::Router {
        let sync = self.options.roles.sync.then(|| {
            talkloft_sync_server::http::router(self.db.clone(), self.options.trust_proxy.clone())
        });
        device::router(
            sync,
            self.relay.clone(),
            self.db.clone(),
            self.usage.clone(),
        )
    }
}

/// 데이터 폴더의 계정 DB 를 연다. 서버와 관리 명령이 함께 쓴다. `migrate` 가 거짓이면 판을 올리지 않고,
/// 옛 판이거나 없는 DB 는 거절한다.
pub fn open_db(dir: &Path, migrate: bool) -> anyhow::Result<Db> {
    refuse_legacy_folder(dir)?;
    let db = if migrate {
        Db::open_in(dir)
    } else {
        Db::open_migrated_in(dir)
    };
    db.with_context(|| format!("open the database in {}", dir.display()))
}

/// 데이터 폴더의 DB 판을 올린다(`migrate`). 돌려주는 값은 올리기 전의 판이다.
pub fn migrate_db(dir: &Path) -> anyhow::Result<u32> {
    refuse_legacy_folder(dir)?;
    migrate_in(dir).with_context(|| format!("migrate the database in {}", dir.display()))
}

/// 옛 서버의 데이터만 있는 폴더나 옮기기가 끝나지 않은 폴더를 그냥 열면 빈 서버로 떠서 기기가 모두 401 이 된다.
/// `server.db` 를 만들기 전에 거절한다.
pub fn refuse_legacy_folder(dir: &Path) -> anyhow::Result<()> {
    if dir.join(DB_FILE).try_exists()? {
        return Ok(());
    }
    if !migrate::unfinished(dir)?.is_empty() {
        bail!(
            "a move into {} did not finish or is still running. If no `talkloft-server \
             import-legacy` is running, stop the server, remove only the leftover `.migrate-*` \
             folders there, and move again",
            dir.display()
        );
    }
    for old in [LEGACY_DB_FILE, LEGACY_RELAY_DB_FILE] {
        if dir.join(old).try_exists()? {
            bail!(
                "{} has `{old}` from an old server. Move its data into an empty folder first with \
                 `talkloft-server import-legacy` (or its old form `talkloft-server migrate \
                 --sync-data ...`)",
                dir.display()
            );
        }
    }
    Ok(())
}

/// 기기 주소로 듣는다. 도는 동안 사용량을 5초마다 쓴다. `shutdown` 이 끝나면 받던 요청을 마치고, 열린 릴레이 세션을
/// 버리고 멈춘다. 마지막 몫은 런타임을 끝낸 뒤 부르는 쪽이 [`UsageRecorder::flush`] 로 쓴다 — 버려진 업스트림 호출이
/// 그때까지 적힌다.
pub async fn run(
    server: &Server,
    listener: tokio::net::TcpListener,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    let writer = usage::spawn_writer(&server.usage);
    let service = server
        .device_router()
        .into_make_service_with_connect_info::<SocketAddr>();
    let result = axum::serve(listener, service)
        .with_graceful_shutdown(shutdown)
        .await;
    writer.abort();
    if let Some(relay) = &server.relay {
        relay.app().sessions().close_all();
    }
    result
}

/// 콘솔을 켰으면 그 포트를 연다. 열지 못하면 오류다 — 기기 포트만 뜬 채로 넘어가지 않는다.
pub async fn bind_admin(server: &Server) -> anyhow::Result<Option<tokio::net::TcpListener>> {
    let Some(admin) = &server.options.admin else {
        return Ok(None);
    };
    let listener = tokio::net::TcpListener::bind(admin.listen)
        .await
        .with_context(|| format!("open the admin console on {}", admin.listen))?;
    Ok(Some(listener))
}

/// 콘솔의 포트로 듣는다.
pub async fn run_admin(
    server: Arc<Server>,
    listener: tokio::net::TcpListener,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(listener, admin::router(server))
        .with_graceful_shutdown(shutdown)
        .await
}
