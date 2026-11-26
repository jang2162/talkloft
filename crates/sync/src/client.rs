//! 한 기기의 동기화 한 번(D-71 「프로토콜」, sync.md 「한 번의 동기화」): 풀 → 합치기 → 푸시 → (거절이 있으면)
//! 풀 → 푸시. 타이머는 없다 — 언제 부를지는 호스트가 정한다.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use talkloft_store::{
    DeviceId, SETTINGS_SCHEMA_VERSION, SettingsRow, SettingsStore, SettingsTable, SettingsWrite,
    SyncRowState, SyncScopeState, UnixMillis,
};
use talkloft_sync_proto::{
    MAX_ROWS_PER_REQUEST, PROTOCOL_VERSION, PullRequest, PushRequest, PushRow, Seq,
};

use crate::envelope::{OpenError, Opened, open, seal};
use crate::key::SubKeys;
use crate::merge::{Merge, merge};
use crate::platform::{Clock, RandomSource, RandomUnavailable};
use crate::scope::Scope;
use crate::transport::{Transport, TransportError};

/// 한 번의 동기화에서 푸시 거절이 이만큼 이어지면 멈추고 다음 때를 기다린다.
pub const MAX_REJECTED_PUSHES: u32 = 3;

/// 받은 행을 얹은 뒤, 커밋하기 전에 그 몫을 이 기기에서 검증한다(runtime 이 설정 쓰기 경로의 검증을 넣는다).
/// `Err` 면 그 몫의 받은 행은 모두 되돌리고 보류로 둔다.
///
/// `change` 는 이 트랜잭션에서 실제로 바꾼 행과 그 바꾸기 전 행이다. 호스트는 이것으로 변경 기록(출처 `sync`,
/// 바꾸기 전 값)을 같은 트랜잭션에서 남긴다(`write.record_change`). 바꾸기 전 값은 트랜잭션 밖에서 미리 읽으면
/// 그사이 다른 연결(CLI)의 쓰기가 끼어 틀리므로 여기서만 얻는다. `change.rows` 가 비었으면 값이 바뀌지 않은
/// 풀이라 변경 기록을 남기지 않는다(D-71 「대가」).
///
/// `write` 로 설정 행을 쓰지 않는다(`put_*`·`delete_*`). 그렇게 쓴 행은 이 기기 시각으로 찍혀 받은 판을 이기고,
/// 사용자가 하지 않은 변경이 다른 기기로 퍼진다. 쓸 수 있는 것은 변경 기록뿐이다.
pub trait ApplyGate {
    fn check(&mut self, change: &ScopeChange, write: &SettingsWrite<'_>) -> Result<(), String>;
}

/// 한 몫에서 받은 판으로 바꾼 행들.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeChange {
    pub scope: Scope,
    pub rows: Vec<ChangedRow>,
}

/// 받은 판으로 바꾼 행 하나. `before` 는 같은 트랜잭션에서 바꾸기 직전에 읽은 행(없던 행이면 `None`)이다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedRow {
    pub before: Option<SettingsRow>,
    pub after: SettingsRow,
}

/// 검증 없이 모두 받는다(시험과 흉내).
#[derive(Clone, Copy, Debug, Default)]
pub struct AcceptAll;

impl ApplyGate for AcceptAll {
    fn check(&mut self, _change: &ScopeChange, _write: &SettingsWrite<'_>) -> Result<(), String> {
        Ok(())
    }
}

/// 몫을 보류한 까닭. `sync_scope.held_reason` 에 JSON 으로 둔다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HoldReason {
    /// 더 새 판 앱이 쓴 행이다. 앱을 올려야 한다(값을 옛 판으로 덮어 올리지 않는다).
    NewerSchema { found: u32, supported: u32 },
    /// 이 기기에 없는 키 판으로 잠긴 행이다(키 교체 뒤, 작업 F).
    KeyVersion { found: u32, have: u32 },
    /// 열 수 없거나 모양이 틀린 봉투다.
    Unreadable,
    /// 얹은 결과가 이 기기의 검증을 통과하지 못했다([`ApplyGate`]).
    Rejected { message: String },
}

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("this device is not connected to a sync server")]
    NotConnected,
    #[error(transparent)]
    Store(#[from] talkloft_store::Error),
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error(transparent)]
    Random(#[from] RandomUnavailable),
}

/// 풀 한 번의 결과.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PullReport {
    /// 받은 봉투 수.
    pub received: usize,
    /// 몫마다 받은 판으로 바꾼 행 수.
    pub applied: BTreeMap<Scope, usize>,
    /// 몫마다 이 기기에서 아직 올리지 못한 변경이 다른 기기의 더 나중 값에 진 수.
    pub overwritten: BTreeMap<Scope, usize>,
    /// 이번에 보류한 몫.
    pub held: BTreeMap<Scope, HoldReason>,
    /// 꺼진 몫·모르는 컬렉션·동기화하지 않는 문서라 건너뛴 봉투 수.
    pub skipped: usize,
}

/// 푸시 한 번의 결과.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PushReport {
    pub sent: usize,
    pub accepted: usize,
    pub rejected: usize,
}

/// [`SyncClient::sync_now`] 의 결과.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    pub pulls: Vec<PullReport>,
    pub pushes: Vec<PushReport>,
    /// 거절이 [`MAX_REJECTED_PUSHES`] 번 이어져 멈췄다.
    pub gave_up: bool,
}

/// 한 기기의 동기화 클라이언트. 동기화 키의 하위 키와 이 기기 ID 를 들고 있다. 계정·서버는 설정 DB 의
/// `sync_state` 에서 읽는다.
pub struct SyncClient<R, C> {
    keys: SubKeys,
    device_id: DeviceId,
    rng: R,
    clock: C,
}

impl<R: RandomSource, C: Clock> SyncClient<R, C> {
    pub fn new(keys: SubKeys, device_id: DeviceId, rng: R, clock: C) -> Self {
        Self {
            keys,
            device_id,
            rng,
            clock,
        }
    }

    /// 한 번의 동기화: 풀 → 푸시, 거절이 있으면 풀 → 푸시를 거절이 [`MAX_REJECTED_PUSHES`] 번 이어질 때까지.
    pub async fn sync_now<T: Transport>(
        &mut self,
        store: &mut SettingsStore,
        transport: &mut T,
        gate: &mut impl ApplyGate,
    ) -> Result<SyncReport, SyncError> {
        let mut report = SyncReport::default();
        report.pulls.push(self.pull(store, transport, gate).await?);
        let mut rejections = 0;
        loop {
            let push = self.push(store, transport).await?;
            report.pushes.push(push);
            if push.rejected == 0 {
                break;
            }
            rejections += 1;
            if rejections >= MAX_REJECTED_PUSHES {
                report.gave_up = true;
                break;
            }
            report.pulls.push(self.pull(store, transport, gate).await?);
        }
        Ok(report)
    }

    /// 마지막으로 받은 순번 뒤의 봉투를 모두 받아 합친다. 몫마다 한 트랜잭션이고, 검증에 실패한 몫은 되돌리고
    /// 보류한다. 받은 순번은 보류된 몫의 가장 이른 행 앞까지만 올린다 — 다음 풀이 그 행들을 다시 받아 얹어 본다.
    pub async fn pull<T: Transport>(
        &mut self,
        store: &mut SettingsStore,
        transport: &mut T,
        gate: &mut impl ApplyGate,
    ) -> Result<PullReport, SyncError> {
        let connection = store.sync_connection()?.ok_or(SyncError::NotConnected)?;
        let mut report = PullReport::default();

        let mut since = connection.pull_seq;
        let mut pulled = Vec::new();
        loop {
            let page = transport
                .pull(PullRequest {
                    protocol: PROTOCOL_VERSION,
                    since,
                    limit: MAX_ROWS_PER_REQUEST,
                })
                .await?;
            check_protocol(page.protocol)?;
            // 서버는 순번을 늘 늘려 준다. 늘지 않는 쪽을 받아들이면 쪽 나누기가 틀린 서버 하나로 풀이 끝나지 않고
            // 메모리를 먹는다(클라이언트에는 끊을 타이머가 없다).
            let mut previous = since;
            for row in &page.rows {
                if row.seq <= previous {
                    return Err(TransportError::Server(format!(
                        "pull page is not in increasing sequence order after {since}"
                    ))
                    .into());
                }
                previous = row.seq;
            }
            let Some(last) = page.rows.last().map(|r| r.seq) else {
                break;
            };
            since = last;
            pulled.extend(page.rows);
            if !page.has_more {
                break;
            }
        }
        let top = since;
        report.received = pulled.len();

        let states = scope_states(store)?;
        let mut rows: BTreeMap<Scope, Vec<(Seq, SettingsRow)>> = BTreeMap::new();
        let mut held: BTreeMap<Scope, (HoldReason, Seq)> = BTreeMap::new();
        // 몫마다 이번에 받은 가장 이른 순번. 보류하면 받은 순번을 그 앞으로 둔다.
        let mut first_seq: BTreeMap<Scope, Seq> = BTreeMap::new();
        for pulled in pulled {
            let seq = pulled.seq;
            let envelope = pulled.envelope;
            let reason = match open(&self.keys, &connection.account_id, &envelope) {
                Ok(Opened::Row(row)) => match Scope::of(row.table, &row.key) {
                    Some(scope) if states.enabled(scope) => {
                        first_seq.entry(scope).or_insert(seq);
                        rows.entry(scope).or_default().push((seq, row));
                        continue;
                    }
                    _ => {
                        report.skipped += 1;
                        continue;
                    }
                },
                Ok(Opened::UnknownCollection(_)) => {
                    report.skipped += 1;
                    continue;
                }
                Ok(Opened::NewerSchema { found }) => HoldReason::NewerSchema {
                    found,
                    supported: SETTINGS_SCHEMA_VERSION,
                },
                Err(OpenError::KeyVersion { found, have }) => {
                    HoldReason::KeyVersion { found, have }
                }
                Err(OpenError::Undecryptable | OpenError::Malformed(_)) => HoldReason::Unreadable,
            };
            // 읽지 못한 행은 키를 모르므로 컬렉션이 걸친 몫을 모두 보류한다(문서는 프로필·프롬프트 둘).
            let Some(table) = SettingsTable::from_name(&envelope.collection) else {
                report.skipped += 1;
                continue;
            };
            for scope in Scope::ALL {
                if scope.tables().contains(&table) && states.enabled(scope) {
                    first_seq.entry(scope).or_insert(seq);
                    held.entry(scope).or_insert((reason.clone(), seq));
                }
            }
        }

        let sync_rows = sync_row_map(store)?;
        let now = self.clock.now();
        for (scope, scope_rows) in &rows {
            if held.contains_key(scope) {
                continue;
            }
            match self.apply(store, *scope, scope_rows, &sync_rows, gate, now)? {
                Ok((applied, overwritten)) => {
                    if applied > 0 {
                        report.applied.insert(*scope, applied);
                    }
                    if overwritten > 0 {
                        report.overwritten.insert(*scope, overwritten);
                    }
                }
                Err(reason) => {
                    held.insert(*scope, (reason, first_seq[scope]));
                }
            }
        }

        let mut pull_seq = top;
        store.write_at(self.device_id, now, |w| -> Result<(), SyncError> {
            for scope in Scope::ALL {
                let was = states.held(scope);
                if let Some((reason, _)) = held.get(&scope) {
                    let from = first_seq[&scope];
                    pull_seq = pull_seq.min(from.saturating_sub(1));
                    w.set_sync_scope(
                        &SyncScopeState {
                            scope: scope.name().to_owned(),
                            enabled: true,
                            held_reason: Some(
                                serde_json::to_string(reason).expect("reason serializes"),
                            ),
                            held_from_seq: Some(from),
                        },
                        now,
                    )?;
                } else if was && rows.contains_key(&scope) {
                    w.set_sync_scope(
                        &SyncScopeState {
                            scope: scope.name().to_owned(),
                            enabled: true,
                            held_reason: None,
                            held_from_seq: None,
                        },
                        now,
                    )?;
                }
            }
            w.set_pull_seq(pull_seq, now)?;
            Ok(())
        })?;
        report.held = held.into_iter().map(|(s, (r, _))| (s, r)).collect();
        Ok(report)
    }

    /// 한 몫의 받은 행을 한 트랜잭션으로 얹는다. 바깥 `Err` 는 저장소 오류, 안쪽 `Err` 는 보류 사유다.
    fn apply(
        &self,
        store: &mut SettingsStore,
        scope: Scope,
        rows: &[(Seq, SettingsRow)],
        sync_rows: &HashMap<(SettingsTable, String), SyncRowState>,
        gate: &mut impl ApplyGate,
        now: UnixMillis,
    ) -> Result<Result<(usize, usize), HoldReason>, SyncError> {
        enum Fail {
            Store(talkloft_store::Error),
            Hold(HoldReason),
        }
        impl From<talkloft_store::Error> for Fail {
            fn from(e: talkloft_store::Error) -> Self {
                match e {
                    // 받은 `position` 이 꼴에 맞지 않으면 봉투가 틀린 것이다. 설정 DB 를 망가뜨리지 않고 보류한다.
                    talkloft_store::Error::InvalidPosition => Fail::Hold(HoldReason::Unreadable),
                    other => Fail::Store(other),
                }
            }
        }

        let result = store.write_at(self.device_id, now, |w| -> Result<(usize, usize), Fail> {
            let mut change = ScopeChange {
                scope,
                rows: Vec::new(),
            };
            let mut overwritten = 0;
            for (seq, row) in rows {
                let local = w.row(row.table, &row.key)?;
                let synced = sync_rows
                    .get(&(row.table, row.key.clone()))
                    .map(|s| s.synced);
                if let Merge::TakeRemote { overwrote_local } = merge(local.as_ref(), synced, row) {
                    w.put_received(row)?;
                    overwritten += usize::from(overwrote_local);
                    change.rows.push(ChangedRow {
                        before: local,
                        after: row.clone(),
                    });
                }
                w.set_sync_row(&SyncRowState {
                    table: row.table,
                    key: row.key.clone(),
                    server_seq: *seq,
                    synced: row.stamp(),
                })?;
            }
            gate.check(&change, w)
                .map_err(|message| Fail::Hold(HoldReason::Rejected { message }))?;
            Ok((change.rows.len(), overwritten))
        });
        match result {
            Ok(counts) => Ok(Ok(counts)),
            Err(Fail::Hold(reason)) => Ok(Err(reason)),
            Err(Fail::Store(e)) => Err(e.into()),
        }
    }

    /// 켜져 있고 보류가 아닌 몫의 올리지 못한 행을 올린다. 받은 행은 서버의 순번으로, 거절된 행은 그대로 둔다
    /// (다음 풀이 서버 판을 받아 합친 뒤 다시 올린다).
    pub async fn push<T: Transport>(
        &mut self,
        store: &mut SettingsStore,
        transport: &mut T,
    ) -> Result<PushReport, SyncError> {
        let connection = store.sync_connection()?.ok_or(SyncError::NotConnected)?;
        let dirty = pending(store)?;
        let mut report = PushReport::default();
        for chunk in dirty.chunks(MAX_ROWS_PER_REQUEST as usize) {
            let mut sent: HashMap<String, &SettingsRow> = HashMap::new();
            let mut request = PushRequest {
                protocol: PROTOCOL_VERSION,
                rows: Vec::with_capacity(chunk.len()),
            };
            for (row, state) in chunk {
                let envelope = seal(&self.keys, &connection.account_id, row, &mut self.rng)?;
                sent.insert(envelope.row_id.clone(), row);
                request.rows.push(PushRow {
                    base_seq: state.as_ref().map(|s| s.server_seq),
                    envelope,
                });
            }
            report.sent += request.rows.len();
            let response = transport.push(request).await?;
            check_protocol(response.protocol)?;
            report.accepted += response.accepted.len();
            report.rejected += response.rejected.len();
            store.write_at(
                self.device_id,
                self.clock.now(),
                |w| -> Result<(), SyncError> {
                    for accepted in &response.accepted {
                        // 보내지 않은 행 이름은 무시한다(서버 오류). 받은 것으로 적으면 그 행의 변경을 잃는다.
                        let Some(row) = sent.get(&accepted.row_id) else {
                            continue;
                        };
                        w.set_sync_row(&SyncRowState {
                            table: row.table,
                            key: row.key.clone(),
                            server_seq: accepted.seq,
                            synced: row.stamp(),
                        })?;
                    }
                    Ok(())
                },
            )?;
        }
        Ok(report)
    }
}

fn check_protocol(found: u32) -> Result<(), SyncError> {
    if found == PROTOCOL_VERSION {
        Ok(())
    } else {
        Err(TransportError::ProtocolMismatch {
            server: found,
            client: PROTOCOL_VERSION,
        }
        .into())
    }
}

/// 몫마다 켜짐·보류.
struct ScopeStates(BTreeMap<Scope, SyncScopeState>);

impl ScopeStates {
    fn enabled(&self, scope: Scope) -> bool {
        self.0
            .get(&scope)
            .map_or(scope.enabled_by_default(), |s| s.enabled)
    }

    fn held(&self, scope: Scope) -> bool {
        self.0.get(&scope).is_some_and(|s| s.held_reason.is_some())
    }
}

fn scope_states(store: &SettingsStore) -> Result<ScopeStates, SyncError> {
    Ok(ScopeStates(
        store
            .sync_scopes()?
            .into_iter()
            .filter_map(|s| Scope::from_name(&s.scope).map(|scope| (scope, s)))
            .collect(),
    ))
}

fn sync_row_map(
    store: &SettingsStore,
) -> Result<HashMap<(SettingsTable, String), SyncRowState>, SyncError> {
    Ok(store
        .sync_rows()?
        .into_iter()
        .map(|s| ((s.table, s.key.clone()), s))
        .collect())
}

/// 켜져 있고 보류가 아닌 몫에서 아직 올리지 못한 행: 서버와 맞춘 판이 없거나 지금 판과 다른 행. 톰스톤도 든다.
/// 「동기화」 화면의 「올리지 못한 변경 수」가 이것을 센다.
pub fn pending(
    store: &SettingsStore,
) -> Result<Vec<(SettingsRow, Option<SyncRowState>)>, SyncError> {
    let states = scope_states(store)?;
    let mut synced = sync_row_map(store)?;
    let mut out = Vec::new();
    for table in SettingsTable::ALL {
        for row in store.rows(table)? {
            let Some(scope) = Scope::of(table, &row.key) else {
                continue;
            };
            if !states.enabled(scope) || states.held(scope) {
                continue;
            }
            let state = synced.remove(&(table, row.key.clone()));
            if state.as_ref().map(|s| s.synced) != Some(row.stamp()) {
                out.push((row, state));
            }
        }
    }
    Ok(out)
}

/// 서버에 연결한 것으로 적는다(초대·연결 코드로 기기 토큰을 받은 뒤, 작업 C). 받은 순번은 0부터다.
pub fn connect(
    store: &mut SettingsStore,
    server_url: &str,
    account_id: &str,
    device_id: DeviceId,
    now: UnixMillis,
) -> Result<(), SyncError> {
    store.write_at(device_id, now, |w| {
        w.set_sync_connection(server_url, account_id, device_id, now)
    })?;
    Ok(())
}

/// 몫 하나를 켜거나 끈다. 꺼져 있던 몫을 켜면 받은 순번을 0으로 되돌려 그 몫의 서버 행을 처음부터 받는다 —
/// 꺼진 동안의 풀은 그 몫의 행을 건너뛰고 순번만 올렸다. 다른 몫의 행은 다시 받아도 같은 판이라 바뀌지 않는다.
pub fn set_scope_enabled(
    store: &mut SettingsStore,
    device_id: DeviceId,
    scope: Scope,
    enabled: bool,
    now: UnixMillis,
) -> Result<(), SyncError> {
    let was = scope_states(store)?.enabled(scope);
    store.write_at(device_id, now, |w| -> Result<(), talkloft_store::Error> {
        w.set_sync_scope(
            &SyncScopeState {
                scope: scope.name().to_owned(),
                enabled,
                held_reason: None,
                held_from_seq: None,
            },
            now,
        )?;
        if enabled && !was {
            w.set_pull_seq(0, now)?;
        }
        Ok(())
    })?;
    Ok(())
}

/// 「연결 끊기」: 이 기기의 동기화 상태 표를 지운다. 로컬 값은 남는다. 보안 저장소의 키·토큰은 호스트가 지운다.
pub fn disconnect(store: &mut SettingsStore, device_id: DeviceId) -> Result<(), SyncError> {
    store.write(device_id, |w| w.clear_sync_state())?;
    Ok(())
}
