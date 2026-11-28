//! 메모리 서버: 시험과 흉내에서 쓰는 `talkloft-sync-server` 의 규칙(sync.md 「서버 규칙」) 한 벌. 계정 하나다.
//!
//! - 계정마다 순번 하나가 1부터 늘어난다.
//! - 행(`row_id`)마다 마지막으로 받은 봉투 하나만 둔다.
//! - 푸시는 행마다 따로, 그 행의 지금 순번이 `base_seq` 와 같을 때만 받는다(없는 행은 `None` 일 때만).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use talkloft_sync_proto::{
    Accepted, Envelope, MAX_ROWS_PER_REQUEST, PROTOCOL_VERSION, PullRequest, PullResponse,
    PulledRow, PushRequest, PushResponse, RecoveryKeyResponse, Rejected, RotateKey, Seq,
    WrappedKey,
};

use crate::transport::{Transport, TransportError};

#[derive(Clone, Debug, Default)]
pub struct MemoryServer {
    inner: Arc<Mutex<State>>,
}

#[derive(Clone, Debug)]
struct State {
    last_seq: Seq,
    rows: BTreeMap<String, (Seq, Envelope)>,
    /// 계정의 지금 키 판과 그 확인 값(D-79). 푸시는 이 판의 봉투만 받는다.
    key_version: u32,
    key_check: Option<String>,
    recovery: Option<WrappedKey>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            last_seq: 0,
            rows: BTreeMap::new(),
            key_version: 1,
            key_check: None,
            recovery: None,
        }
    }
}

impl MemoryServer {
    pub fn new() -> Self {
        Self::default()
    }

    /// 이 서버에 붙는 전송 하나(기기 하나에 하나).
    pub fn transport(&self) -> MemoryTransport {
        MemoryTransport {
            server: self.clone(),
            offline: false,
        }
    }

    /// 지금 서버가 가진 행: `row_id` → (순번, 봉투).
    pub fn rows(&self) -> BTreeMap<String, (Seq, Envelope)> {
        self.state().rows.clone()
    }

    pub fn last_seq(&self) -> Seq {
        self.state().last_seq
    }

    /// 계정의 지금 키 판.
    pub fn key_version(&self) -> u32 {
        self.state().key_version
    }

    /// 복구본을 둔다(서버의 `PutRecoveryKey` 와 같다 — 감싼 키 판이 지금 판이어야 한다).
    pub fn put_recovery_key(&self, wrapped: WrappedKey) -> Result<(), TransportError> {
        let mut state = self.state();
        if wrapped.key_version != state.key_version {
            return Err(TransportError::StaleKey);
        }
        state.recovery = Some(wrapped);
        Ok(())
    }

    pub fn recovery(&self) -> Option<WrappedKey> {
        self.state().recovery.clone()
    }

    /// 서버가 봉투를 바꿔치기하는 시험용(다른 행 자리로 옮기기 등).
    pub fn replace(&self, row_id: &str, envelope: Envelope) {
        let mut state = self.state();
        state.last_seq += 1;
        let seq = state.last_seq;
        state.rows.insert(row_id.to_owned(), (seq, envelope));
    }

    /// 지금 상태를 떠 둔다(시험이 서버의 백업을 흉내 낸다).
    pub fn snapshot(&self) -> MemorySnapshot {
        MemorySnapshot(self.state().clone())
    }

    /// 떠 둔 상태로 되돌린다: 백업·스냅숏에서 되돌린 서버(sync.md 「되감긴 서버」). 순번이 그때로 돌아간다.
    pub fn restore(&self, snapshot: &MemorySnapshot) {
        *self.state() = snapshot.0.clone();
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn push(&self, request: PushRequest) -> Result<PushResponse, TransportError> {
        check_protocol(request.protocol)?;
        if request.rows.len() > MAX_ROWS_PER_REQUEST as usize {
            return Err(TransportError::Server("too many rows".to_owned()));
        }
        let mut state = self.state();
        for row in &request.rows {
            match row.envelope.key_version.cmp(&state.key_version) {
                std::cmp::Ordering::Less => return Err(TransportError::StaleKey),
                std::cmp::Ordering::Greater => {
                    return Err(TransportError::Server("unknown key version".to_owned()));
                }
                std::cmp::Ordering::Equal => {}
            }
        }
        let mut response = PushResponse {
            protocol: PROTOCOL_VERSION,
            ..PushResponse::default()
        };
        for row in request.rows {
            let row_id = row.envelope.row_id.clone();
            let current = state.rows.get(&row_id).map(|(seq, _)| *seq);
            if current != row.base_seq {
                // 거절된 다시 봉하기: 새 판이 이미 있으면 옛 판 봉투는 대체됐다(서버와 같은 규칙).
                if current.is_some()
                    && let Some(old) = row.replaces.as_deref().filter(|old| *old != row_id)
                {
                    let key_version = state.key_version;
                    if state
                        .rows
                        .get(old)
                        .is_some_and(|(_, e)| e.key_version < key_version)
                    {
                        state.rows.remove(old);
                    }
                }
                response.rejected.push(Rejected {
                    row_id,
                    current_seq: current,
                });
                continue;
            }
            if let Some(old) = row.replaces.as_deref().filter(|old| *old != row_id) {
                let key_version = state.key_version;
                if state
                    .rows
                    .get(old)
                    .is_some_and(|(_, e)| e.key_version < key_version)
                {
                    state.rows.remove(old);
                }
            }
            state.last_seq += 1;
            let seq = state.last_seq;
            state.rows.insert(row_id.clone(), (seq, row.envelope));
            response.accepted.push(Accepted { row_id, seq });
        }
        Ok(response)
    }

    fn rotate_key(&self, request: RotateKey) -> Result<(), TransportError> {
        check_protocol(request.protocol)?;
        let mut state = self.state();
        if state.key_version == request.to_version
            && state.key_check.as_deref() == Some(request.check.as_str())
        {
            return Ok(());
        }
        if state.key_version != request.from_version
            || request.from_version.checked_add(1) != Some(request.to_version)
        {
            return Err(TransportError::KeyConflict);
        }
        if request
            .recovery
            .as_ref()
            .is_some_and(|w| w.key_version != request.to_version)
        {
            return Err(TransportError::Server("recovery key version".to_owned()));
        }
        state.key_version = request.to_version;
        state.key_check = Some(request.check);
        state.recovery = request.recovery;
        Ok(())
    }

    fn recovery_key(&self) -> RecoveryKeyResponse {
        let state = self.state();
        RecoveryKeyResponse {
            protocol: PROTOCOL_VERSION,
            key_version: state.key_version,
            wrapped: state.recovery.clone(),
        }
    }

    fn pull(&self, request: PullRequest) -> Result<PullResponse, TransportError> {
        check_protocol(request.protocol)?;
        let limit = request.limit.clamp(1, MAX_ROWS_PER_REQUEST) as usize;
        let state = self.state();
        let mut newer: Vec<PulledRow> = state
            .rows
            .values()
            .filter(|(seq, _)| *seq > request.since)
            .map(|(seq, envelope)| PulledRow {
                seq: *seq,
                envelope: envelope.clone(),
            })
            .collect();
        newer.sort_by_key(|r| r.seq);
        let has_more = newer.len() > limit;
        newer.truncate(limit);
        Ok(PullResponse {
            protocol: PROTOCOL_VERSION,
            rows: newer,
            has_more,
            last_seq: state.last_seq,
            key_version: state.key_version,
        })
    }
}

fn check_protocol(version: u32) -> Result<(), TransportError> {
    if version == PROTOCOL_VERSION {
        Ok(())
    } else {
        Err(TransportError::ProtocolMismatch {
            server: PROTOCOL_VERSION,
            client: version,
        })
    }
}

/// [`MemoryServer::snapshot`] 이 뜬 서버 상태.
#[derive(Clone, Debug)]
pub struct MemorySnapshot(State);

/// [`MemoryServer`] 에 붙는 전송. 오프라인을 흉내 낼 수 있다.
#[derive(Clone, Debug)]
pub struct MemoryTransport {
    server: MemoryServer,
    offline: bool,
}

impl MemoryTransport {
    pub fn set_offline(&mut self, offline: bool) {
        self.offline = offline;
    }

    fn reachable(&self) -> Result<(), TransportError> {
        if self.offline {
            Err(TransportError::Unreachable("offline".to_owned()))
        } else {
            Ok(())
        }
    }
}

impl Transport for MemoryTransport {
    async fn push(&mut self, request: PushRequest) -> Result<PushResponse, TransportError> {
        self.reachable()?;
        self.server.push(request)
    }

    async fn pull(&mut self, request: PullRequest) -> Result<PullResponse, TransportError> {
        self.reachable()?;
        self.server.pull(request)
    }

    async fn rotate_key(&mut self, request: RotateKey) -> Result<(), TransportError> {
        self.reachable()?;
        self.server.rotate_key(request)
    }

    async fn recovery_key(&mut self) -> Result<RecoveryKeyResponse, TransportError> {
        self.reachable()?;
        Ok(self.server.recovery_key())
    }
}
