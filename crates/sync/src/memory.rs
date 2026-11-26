//! 메모리 서버: 시험과 흉내에서 쓰는 `talkloft-sync-server` 의 규칙(sync.md 「서버 규칙」) 한 벌. 계정 하나다.
//!
//! - 계정마다 순번 하나가 1부터 늘어난다.
//! - 행(`row_id`)마다 마지막으로 받은 봉투 하나만 둔다.
//! - 푸시는 행마다 따로, 그 행의 지금 순번이 `base_seq` 와 같을 때만 받는다(없는 행은 `None` 일 때만).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use talkloft_sync_proto::{
    Accepted, Envelope, MAX_ROWS_PER_REQUEST, PROTOCOL_VERSION, PullRequest, PullResponse,
    PulledRow, PushRequest, PushResponse, Rejected, Seq,
};

use crate::transport::{Transport, TransportError};

#[derive(Clone, Debug, Default)]
pub struct MemoryServer {
    inner: Arc<Mutex<State>>,
}

#[derive(Clone, Debug, Default)]
struct State {
    last_seq: Seq,
    rows: BTreeMap<String, (Seq, Envelope)>,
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
        let mut response = PushResponse {
            protocol: PROTOCOL_VERSION,
            ..PushResponse::default()
        };
        for row in request.rows {
            let row_id = row.envelope.row_id.clone();
            let current = state.rows.get(&row_id).map(|(seq, _)| *seq);
            if current != row.base_seq {
                response.rejected.push(Rejected {
                    row_id,
                    current_seq: current,
                });
                continue;
            }
            state.last_seq += 1;
            let seq = state.last_seq;
            state.rows.insert(row_id.clone(), (seq, row.envelope));
            response.accepted.push(Accepted { row_id, seq });
        }
        Ok(response)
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
}
