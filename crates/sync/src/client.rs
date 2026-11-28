//! 한 기기의 동기화 한 번(D-71 「프로토콜」, sync.md 「한 번의 동기화」): 풀 → 합치기 → 푸시 → (거절이 있으면)
//! 풀 → 푸시. 타이머는 없다 — 언제 부를지는 호스트가 정한다.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use talkloft_store::{
    DeviceId, SETTINGS_SCHEMA_VERSION, SettingsRow, SettingsStore, SettingsTable, SettingsWrite,
    SyncRowState, SyncScopeState, UnixMillis,
};
use talkloft_sync_proto::{
    MAX_ROWS_PER_REQUEST, PROTOCOL_VERSION, PullRequest, PulledRow, PushRequest, PushRow, Seq,
};

use crate::envelope::{OpenError, Opened, open, seal};
use crate::key::SubKeys;
use crate::merge::{Merge, merge, same_content};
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
    /// 서버의 `last_seq` 가 이 기기가 받은 순번보다 작았다(되감긴 서버). 이 기기의 동기화 상태를 비우고 처음부터 받았다.
    pub rewound: bool,
}

/// 푸시 한 번의 결과.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PushReport {
    pub sent: usize,
    pub accepted: usize,
    pub rejected: usize,
    /// 거절된 행의 서버 순번이 이 기기가 기억하는 것보다 작거나 없었다(되감긴 서버). 이 기기의 동기화 상태를 비웠다 —
    /// 다음 풀이 처음부터 받고 다음 푸시가 모두 다시 올린다.
    pub rewound: bool,
}

/// [`SyncClient::sync_now`] 의 결과.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    pub pulls: Vec<PullReport>,
    pub pushes: Vec<PushReport>,
    /// 거절이 [`MAX_REJECTED_PUSHES`] 번 이어져 멈췄다.
    pub gave_up: bool,
}

impl SyncReport {
    /// 이번 동기화에서 되감긴 서버를 알아보고 처음부터 다시 받았다.
    pub fn rewound(&self) -> bool {
        self.pulls.iter().any(|p| p.rewound) || self.pushes.iter().any(|p| p.rewound)
    }
}

/// 첫 동기화(연결 흐름 ④)에서 이 기기의 값과 서버의 값을 어떻게 만나게 하는가(D-71 「첫 동기화가 기기의 기존 값과
/// 만날 때」).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirstSync {
    /// 합친다(같은 키는 나중 값). 평소의 동기화와 같다. 기본이다.
    #[default]
    Merge,
    /// 서버 값으로 바꾼다. 서버에 없는 이 기기의 항목은 지운다(바꾸기 전 값은 변경 기록 `sync` 에 남는다).
    Replace,
}

/// 첫 동기화를 고르기 전에 보이는 수(몫마다). 서버의 지금 행을 받아 이 기기의 행과 견줘 센다 — 아무것도 쓰지 않는다.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FirstSyncPreview {
    /// 서버에 있는 행 수(톰스톤 빼고, 켜진 몫).
    pub server_rows: usize,
    pub merge: BTreeMap<Scope, FirstSyncCounts>,
    pub replace: BTreeMap<Scope, FirstSyncCounts>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FirstSyncCounts {
    /// 이 기기의 값이 서버 값으로 바뀌거나 서버에서 새로 들어오는 항목.
    pub from_server: usize,
    /// 이 기기의 값이 남아 서버로 올라가는 항목.
    pub kept_local: usize,
    /// 이 기기에서 지워지는 항목(바꾸기만).
    pub removed_local: usize,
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
        self.sync_with(store, transport, gate, FirstSync::Merge)
            .await
    }

    /// 첫 동기화(연결 흐름 ④). [`FirstSync::Merge`] 면 [`sync_now`](Self::sync_now) 와 같다. [`FirstSync::Replace`]
    /// 면 첫 풀이 서버 판을 비교 없이 얹고 서버에 없는 이 기기의 항목을 지운다.
    pub async fn sync_first<T: Transport>(
        &mut self,
        store: &mut SettingsStore,
        transport: &mut T,
        gate: &mut impl ApplyGate,
        mode: FirstSync,
    ) -> Result<SyncReport, SyncError> {
        self.sync_with(store, transport, gate, mode).await
    }

    async fn sync_with<T: Transport>(
        &mut self,
        store: &mut SettingsStore,
        transport: &mut T,
        gate: &mut impl ApplyGate,
        mode: FirstSync,
    ) -> Result<SyncReport, SyncError> {
        let mut report = SyncReport::default();
        let first = self.pull_with(store, transport, gate, mode).await?;
        // 되감긴 서버를 알아보고 처음부터 다시 받는 것은 한 번의 동기화에 한 번이다. 두 번째는 보통 거절로 센다 —
        // 되감김을 알리는 서버가 거짓을 이어 가도 끝난다.
        let mut rewound = first.rewound;
        report.pulls.push(first);
        let mut rejections = 0;
        loop {
            let push = self.push(store, transport).await?;
            report.pushes.push(push);
            if push.rewound && !rewound {
                rewound = true;
                report.pulls.push(self.pull(store, transport, gate).await?);
                continue;
            }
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

    /// 서버의 지금 행을 받아 첫 동기화의 두 방식이 이 기기에서 무엇을 바꾸는지 센다. 아무것도 쓰지 않는다.
    pub async fn preview_first<T: Transport>(
        &mut self,
        // `&mut` 인 것은 퓨처가 스레드를 건너 갈 수 있게다(`SettingsStore` 는 `Sync` 가 아니다). 쓰지는 않는다.
        store: &mut SettingsStore,
        transport: &mut T,
    ) -> Result<FirstSyncPreview, SyncError> {
        let connection = store.sync_connection()?.ok_or(SyncError::NotConnected)?;
        let (pulled, _) = fetch_since(transport, 0).await?;
        let states = scope_states(store)?;
        let mut preview = FirstSyncPreview::default();
        let mut remote: HashMap<(SettingsTable, String), SettingsRow> = HashMap::new();
        for pulled in pulled {
            if let Ok(Opened::Row(row)) = open(&self.keys, &connection.account_id, &pulled.envelope)
                && Scope::of(row.table, &row.key).is_some_and(|scope| states.enabled(scope))
            {
                remote.insert((row.table, row.key.clone()), row);
            }
        }
        preview.server_rows = remote.values().filter(|r| r.deleted_at.is_none()).count();
        for scope in Scope::ALL.into_iter().filter(|s| states.enabled(*s)) {
            let merge_counts = preview.merge.entry(scope).or_default();
            let replace_counts = preview.replace.entry(scope).or_default();
            let mut seen = Vec::new();
            for table in scope.tables() {
                for local in store.rows(*table)? {
                    if Scope::of(*table, &local.key) != Some(scope) {
                        continue;
                    }
                    let key = (*table, local.key.clone());
                    let live = local.deleted_at.is_none();
                    match remote.get(&key) {
                        None => {
                            if live {
                                merge_counts.kept_local += 1;
                                replace_counts.removed_local += 1;
                            }
                        }
                        Some(r) => {
                            let differs = !same_content(&local, r);
                            if differs {
                                replace_counts.from_server += 1;
                                match merge(Some(&local), None, r) {
                                    Merge::TakeRemote { .. } => merge_counts.from_server += 1,
                                    Merge::KeepLocal => merge_counts.kept_local += 1,
                                    Merge::Same => {}
                                }
                            }
                        }
                    }
                    seen.push(key);
                }
            }
            for (key, row) in &remote {
                if Scope::of(key.0, &key.1) == Some(scope)
                    && row.deleted_at.is_none()
                    && !seen.contains(key)
                {
                    merge_counts.from_server += 1;
                    replace_counts.from_server += 1;
                }
            }
        }
        Ok(preview)
    }

    /// 마지막으로 받은 순번 뒤의 봉투를 모두 받아 합친다. 몫마다 한 트랜잭션이고, 검증에 실패한 몫은 되돌리고
    /// 보류한다. 받은 순번은 보류된 몫의 가장 이른 행 앞까지만 올린다 — 다음 풀이 그 행들을 다시 받아 얹어 본다.
    ///
    /// 서버의 `last_seq` 가 이 기기가 받은 순번보다 작으면(되감긴 서버) 이 기기의 동기화 상태를 비우고 처음부터 받는다.
    pub async fn pull<T: Transport>(
        &mut self,
        store: &mut SettingsStore,
        transport: &mut T,
        gate: &mut impl ApplyGate,
    ) -> Result<PullReport, SyncError> {
        self.pull_with(store, transport, gate, FirstSync::Merge)
            .await
    }

    async fn pull_with<T: Transport>(
        &mut self,
        store: &mut SettingsStore,
        transport: &mut T,
        gate: &mut impl ApplyGate,
        mode: FirstSync,
    ) -> Result<PullReport, SyncError> {
        let connection = store.sync_connection()?.ok_or(SyncError::NotConnected)?;
        let mut report = PullReport::default();

        let (mut pulled, last_seq) = fetch_since(transport, connection.pull_seq).await?;
        if last_seq < connection.pull_seq {
            // 서버가 옛 사본으로 돌아갔다. 이 기기가 기억하는 순번이 서버에 없거나 다른 행의 것이다.
            store.write_at(self.device_id, self.clock.now(), |w| {
                w.reset_sync_progress(self.clock.now())
            })?;
            report.rewound = true;
            pulled = fetch_since(transport, 0).await?.0;
        }
        let top = pulled.last().map_or(
            if report.rewound {
                0
            } else {
                connection.pull_seq
            },
            |r| r.seq,
        );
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
            // 읽지 못한 행은 키를 모르므로 컬렉션이 걸친 몫을 모두 보류한다(문서는 프로필·사전·프롬프트 셋).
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
        if mode == FirstSync::Replace {
            // 바꾸기는 서버에 행이 하나도 없는 몫도 본다 — 서버에 없는 이 기기의 항목을 지운다.
            for scope in Scope::ALL {
                if states.enabled(scope) {
                    rows.entry(scope).or_default();
                    first_seq.entry(scope).or_insert(1);
                }
            }
        }
        for (scope, scope_rows) in &rows {
            if held.contains_key(scope) {
                continue;
            }
            match self.apply(store, *scope, scope_rows, &sync_rows, gate, now, mode)? {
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
    #[allow(clippy::too_many_arguments)]
    fn apply(
        &self,
        store: &mut SettingsStore,
        scope: Scope,
        rows: &[(Seq, SettingsRow)],
        sync_rows: &HashMap<(SettingsTable, String), SyncRowState>,
        gate: &mut impl ApplyGate,
        now: UnixMillis,
        mode: FirstSync,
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
                let take = match mode {
                    FirstSync::Merge => match merge(local.as_ref(), synced, row) {
                        Merge::TakeRemote { overwrote_local } => Some(overwrote_local),
                        Merge::KeepLocal | Merge::Same => None,
                    },
                    // 서버 값으로 바꾼다: 판을 견주지 않고 서버 판을 얹는다. 이 기기의 값은 변경 기록에 남는다.
                    FirstSync::Replace => (local.as_ref().map(SettingsRow::stamp)
                        != Some(row.stamp()))
                    .then_some(false),
                };
                if let Some(overwrote_local) = take {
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
            if mode == FirstSync::Replace {
                // 서버에 없는 이 기기의 항목을 지운다. 이 기기의 쓰기라 이 기기 시각의 톰스톤이 되고 다음 푸시가 올린다.
                for table in scope.tables() {
                    for local in w.rows(*table)? {
                        let on_server = rows
                            .iter()
                            .any(|(_, r)| r.table == *table && r.key == local.key);
                        if on_server
                            || local.deleted_at.is_some()
                            || Scope::of(*table, &local.key) != Some(scope)
                        {
                            continue;
                        }
                        delete_local(w, *table, &local.key)?;
                        let after = w
                            .row(*table, &local.key)?
                            .expect("a deleted row stays as a tombstone");
                        change.rows.push(ChangedRow {
                            before: Some(local),
                            after,
                        });
                    }
                }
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
            // 행 이름 → (보낸 행, 보낼 때의 `base_seq`).
            let mut sent: HashMap<String, (&SettingsRow, Option<Seq>)> = HashMap::new();
            let mut request = PushRequest {
                protocol: PROTOCOL_VERSION,
                rows: Vec::with_capacity(chunk.len()),
            };
            for (row, state) in chunk {
                let envelope = seal(&self.keys, &connection.account_id, row, &mut self.rng)?;
                let base_seq = state.as_ref().map(|s| s.server_seq);
                sent.insert(envelope.row_id.clone(), (row, base_seq));
                request.rows.push(PushRow { base_seq, envelope });
            }
            report.sent += request.rows.len();
            let response = transport.push(request).await?;
            check_protocol(response.protocol)?;
            report.accepted += response.accepted.len();
            report.rejected += response.rejected.len();
            // 거절된 행의 서버 순번이 이 기기가 그 행에 기억하는 순번보다 작거나 없으면 서버가 되감긴 것이다. 정직한
            // 서버의 순번은 늘기만 한다.
            let rewound = response.rejected.iter().any(|rejected| {
                let Some(&(_, Some(base))) = sent.get(&rejected.row_id) else {
                    return false;
                };
                rejected.current_seq.is_none_or(|current| current < base)
            });
            store.write_at(
                self.device_id,
                self.clock.now(),
                |w| -> Result<(), SyncError> {
                    if rewound {
                        // 받은 행의 순번도 되감기 뒤의 것이라 그대로 적지 않는다. 처음부터 다시 받고 올린다.
                        w.reset_sync_progress(self.clock.now())?;
                        return Ok(());
                    }
                    for accepted in &response.accepted {
                        // 보내지 않은 행 이름은 무시한다(서버 오류). 받은 것으로 적으면 그 행의 변경을 잃는다.
                        let Some(&(row, _)) = sent.get(&accepted.row_id) else {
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
            if rewound {
                report.rewound = true;
                break;
            }
        }
        Ok(report)
    }
}

/// `since` 뒤의 봉투를 쪽마다 모두 받는다. 둘째 값은 첫 쪽이 알린 서버의 `last_seq` 다.
async fn fetch_since<T: Transport>(
    transport: &mut T,
    since: Seq,
) -> Result<(Vec<PulledRow>, Seq), SyncError> {
    let start = since;
    let mut since = since;
    let mut pulled = Vec::new();
    let mut last_seq = None;
    loop {
        let page = transport
            .pull(PullRequest {
                protocol: PROTOCOL_VERSION,
                since,
                limit: MAX_ROWS_PER_REQUEST,
            })
            .await?;
        check_protocol(page.protocol)?;
        last_seq.get_or_insert(page.last_seq);
        // 서버는 순번을 늘 늘려 준다. 늘지 않는 쪽을 받아들이면 쪽 나누기가 틀린 서버 하나로 풀이 끝나지 않고
        // 메모리를 먹는다(클라이언트에는 끊을 타이머가 없다).
        let mut previous = since;
        for row in &page.rows {
            if row.seq <= previous {
                return Err(TransportError::Server(format!(
                    "pull page is not in increasing sequence order after {start}"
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
    Ok((pulled, last_seq.unwrap_or(0)))
}

/// 이 기기의 항목·문서 하나를 지운다(톰스톤, 첫 동기화의 바꾸기).
fn delete_local(
    w: &SettingsWrite<'_>,
    table: SettingsTable,
    key: &str,
) -> Result<bool, talkloft_store::Error> {
    match table {
        SettingsTable::Document => w.delete_document(key),
        SettingsTable::Profile => w.delete_profile(key),
        SettingsTable::VocabularyTerm => w.delete_vocabulary_term(key),
        SettingsTable::Replacement => w.delete_replacement(key),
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
