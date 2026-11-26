//! 흉내 시험의 공용 도구: 정한 난수, 정한 시계, 기기 하나(설정 DB + 클라이언트 + 메모리 전송), 즉시 끝나는
//! 퓨처를 돌리는 `block_on`.

#![allow(dead_code)]

use std::cell::Cell;
use std::future::Future;
use std::pin::pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use talkloft_store::{DeviceId, SettingsRow, SettingsStore, SettingsTable, UnixMillis};
use talkloft_sync::{
    AcceptAll, Clock, MemoryServer, MemoryTransport, RandomSource, RandomUnavailable, Scope,
    SyncClient, SyncKey, SyncReport, connect,
};

pub const ACCOUNT: &str = "acct-1";

/// 메모리 전송의 퓨처는 기다리지 않고 끝나므로 한 번 깨워 보면 된다.
pub fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    match future.as_mut().poll(&mut cx) {
        Poll::Ready(out) => out,
        Poll::Pending => panic!("memory transport futures complete immediately"),
    }
}

/// splitmix64. 시험의 「무작위」는 모두 이것이라 씨앗이 같으면 같은 순서로 돈다.
#[derive(Clone, Debug)]
pub struct Seeded(pub u64);

impl Seeded {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

impl RandomSource for Seeded {
    fn fill(&mut self, out: &mut [u8]) -> Result<(), RandomUnavailable> {
        for chunk in out.chunks_mut(8) {
            let bytes = self.next().to_le_bytes();
            chunk.copy_from_slice(&bytes[..chunk.len()]);
        }
        Ok(())
    }
}

/// 손으로 돌리는 시계. 기기마다 하나이고 서로 어긋나게 둘 수 있다.
#[derive(Clone, Debug)]
pub struct ManualClock(pub Rc<Cell<i64>>);

impl ManualClock {
    pub fn at(ms: i64) -> Self {
        Self(Rc::new(Cell::new(ms)))
    }

    pub fn advance(&self, ms: i64) {
        self.0.set(self.0.get() + ms);
    }

    pub fn set(&self, ms: i64) {
        self.0.set(ms);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> UnixMillis {
        UnixMillis(self.0.get())
    }
}

pub fn device_id(n: u8) -> DeviceId {
    // 기기 ID 순서를 정해 둔다: 1 < 2 < 3.
    DeviceId::from_ulid(ulid::Ulid::from(u128::from(n)))
}

pub struct Device {
    pub name: &'static str,
    pub id: DeviceId,
    pub store: SettingsStore,
    pub client: SyncClient<Seeded, ManualClock>,
    pub transport: MemoryTransport,
    pub clock: ManualClock,
    _dir: tempfile::TempDir,
}

impl Device {
    pub fn new(
        name: &'static str,
        n: u8,
        key: &SyncKey,
        server: &MemoryServer,
        clock: ManualClock,
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut store = SettingsStore::open(SettingsStore::path_in(dir.path())).unwrap();
        let id = device_id(n);
        connect(&mut store, "memory://", ACCOUNT, id, clock.now()).unwrap();
        let client = SyncClient::new(key.derive(), id, Seeded(u64::from(n) * 7919), clock.clone());
        Self {
            name,
            id,
            store,
            client,
            transport: server.transport(),
            clock,
            _dir: dir,
        }
    }

    /// 이 기기 시계로 설정 쓰기 한 번.
    pub fn edit<T>(
        &mut self,
        f: impl FnOnce(&mut talkloft_store::SettingsWrite<'_>) -> talkloft_store::Result<T>,
    ) -> T {
        let now = self.clock.now();
        self.store.write_at(self.id, now, f).unwrap()
    }

    pub fn sync(&mut self) -> SyncReport {
        block_on(
            self.client
                .sync_now(&mut self.store, &mut self.transport, &mut AcceptAll),
        )
        .unwrap()
    }

    pub fn pull(&mut self) -> talkloft_sync::PullReport {
        block_on(
            self.client
                .pull(&mut self.store, &mut self.transport, &mut AcceptAll),
        )
        .unwrap()
    }

    pub fn push(&mut self) -> talkloft_sync::PushReport {
        block_on(self.client.push(&mut self.store, &mut self.transport)).unwrap()
    }

    pub fn row(&self, table: SettingsTable, key: &str) -> Option<SettingsRow> {
        self.store
            .rows(table)
            .unwrap()
            .into_iter()
            .find(|r| r.key == key)
    }

    /// 동기화 몫의 모든 행(톰스톤 포함), 처음 만든 기기·때는 빼고. 수렴 비교에 쓴다.
    pub fn synced_rows(&self) -> Vec<Comparable> {
        let mut out = Vec::new();
        for table in SettingsTable::ALL {
            for r in self.store.rows(table).unwrap() {
                if Scope::of(table, &r.key).is_none() {
                    continue;
                }
                out.push(Comparable {
                    table,
                    key: r.key,
                    updated_at: r.updated_at.0,
                    updated_by: r.updated_by,
                    deleted: r.deleted_at.is_some(),
                    position: r.position,
                    body: r.body.map(|b| b.into_inner()),
                });
            }
        }
        out
    }

    /// 읽는 순서(`position`, 키) 그대로의 살아 있는 용어.
    pub fn terms_in_order(&self) -> Vec<String> {
        self.store
            .read_all()
            .unwrap()
            .vocabulary_terms
            .into_iter()
            .map(|t| t.term)
            .collect()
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

pub fn shared_key() -> SyncKey {
    SyncKey::generate(&mut Seeded(42)).unwrap()
}

/// 서버의 행을 모두 열어 [`Comparable`] 로. 서버가 「모든 기기가 합친 결과」와 같은지 볼 때 쓴다.
pub fn server_rows(server: &MemoryServer, key: &SyncKey) -> Vec<Comparable> {
    let keys = key.derive();
    let mut out: Vec<Comparable> = server
        .rows()
        .values()
        .map(|(_, envelope)| {
            match talkloft_sync::envelope::open(&keys, ACCOUNT, envelope).unwrap() {
                talkloft_sync::envelope::Opened::Row(r) => Comparable {
                    table: r.table,
                    key: r.key,
                    updated_at: r.updated_at.0,
                    updated_by: r.updated_by,
                    deleted: r.deleted_at.is_some(),
                    position: r.position,
                    body: r.body.map(|b| b.into_inner()),
                },
                other => panic!("unexpected {other:?}"),
            }
        })
        .collect();
    out.sort_by(|a, b| (a.table, &a.key).cmp(&(b.table, &b.key)));
    out
}

pub fn sorted(mut rows: Vec<Comparable>) -> Vec<Comparable> {
    rows.sort_by(|a, b| (a.table, &a.key).cmp(&(b.table, &b.key)));
    rows
}
