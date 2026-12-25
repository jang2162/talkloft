//! HTTP 맞물림 시험의 공용 도구: 임시 데이터 폴더에서 루프백 임의 포트로 띄운 실제 서버, 실제 설정 DB 와
//! 클라이언트(`talkloft-sync`)와 HTTP 전송을 가진 기기.

use std::cell::Cell;
use std::net::SocketAddr;
use std::rc::Rc;
use std::sync::Arc;

use talkloft_store::{DeviceId, SettingsRow, SettingsStore, SettingsTable, UnixMillis};
use talkloft_sync::{
    AcceptAll, Clock, HttpTransport, OsRandom, PullReport, PushReport, Scope, SyncClient,
    SyncError, SyncKey, SyncReport, connect,
};
use talkloft_sync_proto::Seq;
use talkloft_sync_server::Db;
use talkloft_sync_server::db::{Authed, DB_FILE, NewInvite};

/// 실제 서버 하나. 버리면 멈추고 그 스레드를 기다린다.
pub struct TestServer {
    pub url: String,
    pub addr: SocketAddr,
    pub db: Arc<Db>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
    _dir: tempfile::TempDir,
}

impl TestServer {
    pub fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        // 릴레이가 상태 확인·청소 작업을 띄워 서버는 그 런타임 안에서 연다.
        let data = dir.path().to_owned();
        let (db_tx, db_rx) = std::sync::mpsc::channel();
        Self::with_router(
            move || {
                let server = super::open(&data, "sync,relay");
                db_tx.send(server.db.clone()).unwrap();
                server.device_router()
            },
            move || db_rx.recv().unwrap(),
            dir,
        )
    }

    /// 이 서버의 규칙이 아닌 처리기(일부러 틀리게 답하는 서버)를 띄운다.
    pub fn fake(router: axum::Router) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open_in(dir.path()).unwrap());
        Self::with_router(move || router, move || db, dir)
    }

    fn with_router(
        make: impl FnOnce() -> axum::Router + Send + 'static,
        db: impl FnOnce() -> Arc<Db>,
        dir: tempfile::TempDir,
    ) -> Self {
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let (addr_tx, addr_rx) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async move {
                let router = make();
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                addr_tx.send(listener.local_addr().unwrap()).unwrap();
                axum::serve(listener, router)
                    .with_graceful_shutdown(async {
                        let _ = stopped.await;
                    })
                    .await
                    .unwrap();
            });
        });
        let addr = addr_rx.recv().unwrap();
        Self {
            url: format!("http://{addr}"),
            addr,
            db: db(),
            stop: Some(stop),
            thread: Some(thread),
            _dir: dir,
        }
    }

    pub fn data_dir(&self) -> &std::path::Path {
        self._dir.path()
    }

    /// 수 둘을 내는 질의. `?1` 은 계정 ID 다.
    pub fn query(&self, sql: &str, account_id: &str) -> (i64, i64) {
        rusqlite::Connection::open(self._dir.path().join(DB_FILE))
            .unwrap()
            .query_row(sql, [account_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
    }

    /// 관리 명령 `invite create` 와 같은 일. 초대 코드를 돌려준다.
    pub fn invite(&self) -> String {
        self.db
            .create_invite(
                talkloft_sync_server::now_ms(),
                &NewInvite {
                    account_name: "",
                    note: "",
                    relay_enabled: true,
                    ttl_ms: 3_600_000,
                },
            )
            .unwrap()
            .1
    }

    /// 서버를 그 계정이 빈 옛 백업으로 되돌린 것과 같게 한다(sync.md 「되감긴 서버」): 봉투를 지우고 순번을 0으로.
    pub fn wipe_rows(&self, account_id: &str) {
        let conn = rusqlite::Connection::open(self._dir.path().join(DB_FILE)).unwrap();
        conn.execute("DELETE FROM envelope WHERE account_id = ?1", [account_id])
            .unwrap();
        conn.execute(
            "UPDATE account SET last_seq = 0 WHERE id = ?1",
            [account_id],
        )
        .unwrap();
    }

    /// 계정의 서버 행: `row_id` → (순번, 봉투).
    pub fn rows(&self, account_id: &str) -> Vec<talkloft_sync_proto::PulledRow> {
        let who = Authed {
            account_id: account_id.to_owned(),
            device_id: String::new(),
        };
        let mut out = Vec::new();
        let mut since: Seq = 0;
        loop {
            let page = self.db.pull(&who, since, 500).unwrap();
            let Some(last) = page.rows.last().map(|r| r.seq) else {
                break;
            };
            since = last;
            out.extend(page.rows);
            if !page.has_more {
                break;
            }
        }
        out
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// 손으로 돌리는 시계. 기기마다 하나다.
#[derive(Clone, Debug)]
pub struct ManualClock(pub Rc<Cell<i64>>);

impl ManualClock {
    pub fn at(ms: i64) -> Self {
        Self(Rc::new(Cell::new(ms)))
    }

    pub fn advance(&self, ms: i64) {
        self.0.set(self.0.get() + ms);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> UnixMillis {
        UnixMillis(self.0.get())
    }
}

pub fn device_id(n: u8) -> DeviceId {
    DeviceId::from_ulid(ulid::Ulid::from(u128::from(n)))
}

pub fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// 기기 하나: 실제 설정 DB(임시 폴더), 클라이언트, 서버에 HTTP 로 붙은 전송.
pub struct Device {
    pub name: &'static str,
    pub id: DeviceId,
    pub account_id: String,
    pub store: SettingsStore,
    pub client: SyncClient<OsRandom, ManualClock>,
    pub transport: HttpTransport,
    pub clock: ManualClock,
    pub rt: tokio::runtime::Runtime,
    _dir: tempfile::TempDir,
}

pub enum Join<'a> {
    Invite(&'a str),
    Link(&'a str),
}

impl Device {
    /// 초대 코드나 연결 토큰으로 서버에 붙는다(HTTP), 그 계정·기기 토큰으로 설정 DB 의 연결을 적는다.
    pub fn join(
        name: &'static str,
        n: u8,
        key: &SyncKey,
        server: &TestServer,
        how: Join<'_>,
        clock: ManualClock,
    ) -> Self {
        let rt = runtime();
        let id = device_id(n);
        let anonymous = HttpTransport::new(&server.url).unwrap();
        let connected = rt
            .block_on(async {
                match how {
                    Join::Invite(code) => {
                        anonymous.connect_invite(code, &id.to_string(), name).await
                    }
                    Join::Link(token) => anonymous.connect_link(token, &id.to_string(), name).await,
                }
            })
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut store = SettingsStore::open(SettingsStore::path_in(dir.path())).unwrap();
        connect(
            &mut store,
            &server.url,
            &connected.account_id,
            id,
            clock.now(),
        )
        .unwrap();
        Self {
            name,
            id,
            account_id: connected.account_id,
            store,
            client: SyncClient::new(key.derive(), id, OsRandom, clock.clone()),
            transport: anonymous.with_device_token(connected.device_token),
            clock,
            rt,
            _dir: dir,
        }
    }

    /// 이 기기가 새 기기에 건넬 연결 토큰.
    pub fn link_token(&self) -> String {
        self.rt
            .block_on(self.transport.create_link_token())
            .unwrap()
            .link_token
    }

    pub fn edit<T>(
        &mut self,
        f: impl FnOnce(&mut talkloft_store::SettingsWrite<'_>) -> talkloft_store::Result<T>,
    ) -> T {
        let now = self.clock.now();
        self.store.write_at(self.id, now, f).unwrap()
    }

    pub fn try_sync(&mut self) -> Result<SyncReport, SyncError> {
        self.rt.block_on(
            self.client
                .sync_now(&mut self.store, &mut self.transport, &mut AcceptAll),
        )
    }

    pub fn sync(&mut self) -> SyncReport {
        self.try_sync().unwrap()
    }

    pub fn pull(&mut self) -> PullReport {
        self.rt
            .block_on(
                self.client
                    .pull(&mut self.store, &mut self.transport, &mut AcceptAll),
            )
            .unwrap()
    }

    pub fn push(&mut self) -> PushReport {
        self.rt
            .block_on(self.client.push(&mut self.store, &mut self.transport))
            .unwrap()
    }

    pub fn row(&self, table: SettingsTable, key: &str) -> Option<SettingsRow> {
        self.store
            .rows(table)
            .unwrap()
            .into_iter()
            .find(|r| r.key == key)
    }

    /// 동기화 몫의 모든 행(톰스톤 포함), 처음 만든 기기·때는 빼고.
    pub fn synced_rows(&self) -> Vec<Comparable> {
        let mut out = Vec::new();
        for table in SettingsTable::ALL {
            for r in self.store.rows(table).unwrap() {
                if Scope::of(table, &r.key).is_none() {
                    continue;
                }
                out.push(Comparable::from(r, table));
            }
        }
        out.sort_by(|a, b| (a.table, &a.key).cmp(&(b.table, &b.key)));
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparable {
    pub table: SettingsTable,
    pub key: String,
    pub updated_at: i64,
    pub updated_by: DeviceId,
    pub deleted: bool,
    pub position: Option<String>,
    pub body: Option<String>,
}

impl Comparable {
    fn from(r: SettingsRow, table: SettingsTable) -> Self {
        Self {
            table,
            key: r.key,
            updated_at: r.updated_at.0,
            updated_by: r.updated_by,
            deleted: r.deleted_at.is_some(),
            position: r.position,
            body: r.body.map(|b| b.into_inner()),
        }
    }
}

/// 서버(실제 SQLite)의 행을 모두 열어 [`Comparable`] 로.
pub fn server_rows(server: &TestServer, key: &SyncKey, account_id: &str) -> Vec<Comparable> {
    let keys = key.derive();
    let mut out: Vec<Comparable> = server
        .rows(account_id)
        .into_iter()
        .map(|pulled| {
            match talkloft_sync::envelope::open(&keys, account_id, &pulled.envelope).unwrap() {
                talkloft_sync::envelope::Opened::Row(r) => {
                    let table = r.table;
                    Comparable {
                        table,
                        key: r.key,
                        updated_at: r.updated_at.0,
                        updated_by: r.updated_by,
                        deleted: r.deleted_at.is_some(),
                        position: r.position,
                        body: r.body.map(|b| b.into_inner()),
                    }
                }
                other => panic!("unexpected {other:?}"),
            }
        })
        .collect();
    out.sort_by(|a, b| (a.table, &a.key).cmp(&(b.table, &b.key)));
    out
}

pub fn shared_key() -> SyncKey {
    SyncKey::generate(&mut OsRandom).unwrap()
}
