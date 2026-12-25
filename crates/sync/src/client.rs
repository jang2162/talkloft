//! 한 기기의 동기화 한 번(D-71 「프로토콜」, sync.md 「한 번의 동기화」): 풀 → 합치기 → 푸시 → (거절이 있으면)
//! 풀 → 푸시. 타이머는 없다 — 언제 부를지는 호스트가 정한다.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use talkloft_store::{
    DeviceId, HistoryRow, HistorySyncRow, HistoryTable, SETTINGS_SCHEMA_VERSION, SettingsRow,
    SettingsStore, SettingsTable, SettingsWrite, Store, SyncRowState, SyncScopeState, UnixMillis,
};
use talkloft_sync_proto::{
    MAX_ROWS_PER_REQUEST, PROTOCOL_VERSION, PullRequest, PulledRow, PushRequest, PushRow,
    RotateKey, Seq, WrappedKey,
};

use crate::envelope::{
    OpenError, Opened, ResealError, history_without_content, key_check, open, peek_stamp, reseal,
    seal, seal_history, without_content,
};
use crate::key::SubKeys;
use crate::merge::{Merge, merge, merge_stamps, same_content};
use crate::platform::{Clock, RandomSource, RandomUnavailable};
use crate::scope::Scope;
use crate::transport::{AccountLimit, Transport, TransportError};

/// 한 번의 동기화에서 푸시 거절이 이만큼 이어지면 멈추고 다음 때를 기다린다.
pub const MAX_REJECTED_PUSHES: u32 = 3;

/// 받은 기록 행을 한 트랜잭션에 이만큼씩 얹는다. 기록 DB 는 받아쓰기가 같은 파일에 쓰므로(따로 연 연결) 첫 동기화의
/// 수만 행을 한 트랜잭션으로 얹으면 그동안 받아쓰기의 기록 쓰기가 잠금을 기다린다(`busy_timeout` 5초). 기록 행끼리는
/// 몫 안의 참조 검증(설정 몫의 gate)이 없어 나눠 커밋해도 반쯤 들어온 상태가 틀리지 않다.
pub const HISTORY_APPLY_CHUNK: usize = 500;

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
    fn check(&mut self, change: &ScopeChange, write: &SettingsWrite<'_>) -> Result<(), Refusal>;
}

/// [`ApplyGate`] 의 거절. [`HoldReason::Rejected`] 가 된다.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Refusal {
    /// 이 기기 검증의 진단 줄(몫·키 경로와 사유, 값은 없음).
    pub message: String,
    /// 받은 값이 고른, 이 기기에 없는 언어 팩 `id`(D-76 「동기화」: 가져온 팩 본문은 동기화하지 않는다). 그 팩을
    /// 이 기기에서 가져오면 다음 동기화가 얹는다. 팩 본문은 없고 `id` 만 있다.
    pub missing_language_packs: Vec<String>,
}

impl From<String> for Refusal {
    fn from(message: String) -> Self {
        Self {
            message,
            missing_language_packs: Vec::new(),
        }
    }
}

impl From<&str> for Refusal {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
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
    fn check(&mut self, _change: &ScopeChange, _write: &SettingsWrite<'_>) -> Result<(), Refusal> {
        Ok(())
    }
}

/// 몫을 보류한 까닭. `sync_scope.held_reason` 에 JSON 으로 둔다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HoldReason {
    /// 더 새 판 앱이 쓴 행이다. 앱을 올려야 한다(값을 옛 판으로 덮어 올리지 않는다).
    NewerSchema { found: u32, supported: u32 },
    /// 다른 기기가 동기화 키를 바꿔(D-79) 계정의 키 판이 이 기기의 것보다 높다. 이 기기는 받지도 올리지도 않는다 —
    /// 새 연결 코드로 다시 연결하거나 복구 암호문구로 새 키를 되찾아야 풀린다.
    KeyVersion { found: u32, have: u32 },
    /// 열 수 없거나 모양이 틀린 봉투다.
    Unreadable,
    /// 얹은 결과가 이 기기의 검증을 통과하지 못했다([`ApplyGate`]). `missing_language_packs` 는 그중 이 기기에 없는
    /// 언어 팩을 고른 값의 팩 `id` 다(없으면 저장하지 않아, 이 칸이 생기기 전에 적은 사유도 그대로 읽힌다).
    Rejected {
        message: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        missing_language_packs: Vec<String>,
    },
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
    /// 기록 몫이 켜져 있는데 기록 DB 를 넘기지 않았다([`SyncClient::sync_now_with_history`]).
    #[error("the history scope is on but the history database was not given")]
    HistoryUnavailable,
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
    /// 키 교체 뒤 옛 키 판의 봉투를 다시 봉했다(이 기기가 옛 키를 아직 들고 있을 때만, D-79).
    pub resealed: Option<ResealReport>,
}

/// 옛 키 판 봉투의 다시 봉하기 결과.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResealReport {
    /// 새 키로 다시 봉해 서버가 받은 봉투 수.
    pub resealed: usize,
    /// 새 키의 같은 행이 이미 서버에 있어(교체 도중 새 키로 붙은 기기가 먼저 올림) 다시 올리지 않고 옛 판 봉투만 지운 수.
    /// 서버의 새 판이 더 나중이거나, 다시 봉하는 사이에 그 행이 또 바뀌었다.
    pub superseded: usize,
    /// 아직 옛 판으로 남은 봉투 수(열리지 않거나 서버가 거절한 것). 0 이면 옛 키가 더 필요 없다.
    pub left: usize,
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
    /// 합치면 이 기기의 문서 `language` 가 서버의 것을 이기는데 서버의 것에는 다른 `hide`(판 올림이 끈 팩 항목)가 있다
    /// (D-76 작업 C 가 넘긴 몫). 동기화를 켜기 전에 이 기기에서 받아쓰기 언어를 골라 그 행이 더 나중이 된 경우다. 합치면
    /// 다른 기기에서 지운 1단계 처음 사전 항목이 팩 항목으로 다시 켜질 수 있어 화면이 알린다. 바꾸기는 서버 값을 얹으므로
    /// 해당 없다.
    pub language_hide_at_risk: bool,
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
    /// 키 교체 뒤 아직 다시 봉하지 못한 봉투를 여는 옛 키(교체한 기기만, D-79).
    previous: Option<SubKeys>,
    device_id: DeviceId,
    /// 서버의 이 순번까지는 지운 행의 내용을 이미 뺐다([`Self::drop_deleted_content`]).
    swept: Seq,
    rng: R,
    clock: C,
}

impl<R: RandomSource, C: Clock> SyncClient<R, C> {
    pub fn new(keys: SubKeys, device_id: DeviceId, rng: R, clock: C) -> Self {
        Self {
            keys,
            previous: None,
            device_id,
            swept: 0,
            rng,
            clock,
        }
    }

    /// 저장 한도를 넘었을 때 지운 행을 다시 훑지 않아도 되는 순번. 부르는 쪽이 [`Self::swept`] 로 받아 두었다가 다음
    /// 동기화에 넘긴다. 넘기지 않으면 처음부터 훑을 뿐이다.
    pub fn with_swept(mut self, swept: Seq) -> Self {
        self.swept = swept;
        self
    }

    pub fn swept(&self) -> Seq {
        self.swept
    }

    /// 키를 바꾼 기기: 옛 키 판의 봉투를 이 키로 열어 지금 키로 다시 봉한다(한 번의 동기화 맨 앞).
    pub fn with_previous(mut self, previous: SubKeys) -> Self {
        self.previous = Some(previous);
        self
    }

    /// 계정의 키 판을 지금 키에서 `next` 로 올린다(D-79 「키 교체」). 서버가 받은 뒤에만 부르는 쪽이 `next` 를 지금 키로
    /// 삼는다. `recovery` 는 `next` 를 감싼 복구본이고, 없으면 서버의 옛 복구본이 지워진다. 같은 `next` 로 다시 부르면
    /// (교체 도중 끊긴 뒤) 서버가 이미 된 것으로 답한다. 다른 기기가 먼저 바꿨으면 `TransportError::KeyConflict`.
    pub async fn announce_rotation<T: Transport>(
        &self,
        transport: &mut T,
        next: &SubKeys,
        recovery: Option<WrappedKey>,
    ) -> Result<(), SyncError> {
        transport
            .rotate_key(RotateKey {
                protocol: PROTOCOL_VERSION,
                from_version: self.keys.version(),
                to_version: next.version(),
                check: key_check(next),
                recovery,
            })
            .await?;
        Ok(())
    }

    /// 옛 키 판의 봉투를 지금 키로 다시 봉해 올린다(옛 행 이름은 `replaces` 로 서버가 지운다). 서버의 행 전부를 받는다.
    /// 다시 봉한 봉투는 새 행 이름이라 `base_seq` 가 없다. 이 기기의 `sync_row` 는 건드리지 않는다 — 다음 풀이 새
    /// 순번을 받아 적는다.
    async fn reseal_previous<T: Transport>(
        &mut self,
        // `&mut` 은 퓨처가 스레드를 건너 갈 수 있게다(`SettingsStore` 는 `Sync` 가 아니다). 쓰지는 않는다.
        store: &mut SettingsStore,
        transport: &mut T,
    ) -> Result<Option<ResealReport>, SyncError> {
        let Some(previous) = self.previous.clone() else {
            return Ok(None);
        };
        let connection = store.sync_connection()?.ok_or(SyncError::NotConnected)?;
        let pulled = fetch_since(transport, 0).await?.0;
        let mut report = ResealReport::default();
        // 이미 지금 키 판으로 서버에 있는 행: 새 행 이름 → (순번, 판). 교체 도중 새 연결 코드로 붙은 기기가 먼저 올린
        // 행이다. 그 행 이름으로 다시 봉한 봉투를 `base_seq: None` 으로 올리면 거절만 이어진다.
        let mut current: HashMap<String, (Seq, crate::envelope::PlainStamp)> = HashMap::new();
        for pulled in &pulled {
            if pulled.envelope.key_version == self.keys.version()
                && let Ok(stamp) = peek_stamp(&self.keys, &connection.account_id, &pulled.envelope)
            {
                current.insert(pulled.envelope.row_id.clone(), (pulled.seq, stamp));
            }
        }
        let mut rows = Vec::new();
        for pulled in pulled {
            let old = pulled.envelope;
            if old.key_version >= self.keys.version() {
                continue;
            }
            match reseal(
                &previous,
                &self.keys,
                &connection.account_id,
                &old,
                &mut self.rng,
            ) {
                Ok(resealed) => {
                    // 새 판이 이미 있으면 둘 가운데 나중 판이 남게 한다(충돌 규칙과 같은 순서). 옛 판이 나중이면 새 판을
                    // 그 순번으로 바꾸고, 새 판이 나중이면 일부러 거절될 `base_seq: None` 으로 보내 서버가 옛 판만 지우게
                    // 한다(아래 「거절된 다시 봉하기」, sync.md 「키 교체」).
                    let base_seq = current
                        .get(&resealed.envelope.row_id)
                        .filter(|(_, stamp)| resealed.stamp > *stamp)
                        .map(|(seq, _)| *seq);
                    rows.push(PushRow {
                        base_seq,
                        envelope: resealed.envelope,
                        replaces: Some(old.row_id),
                    });
                }
                Err(ResealError::Random(e)) => return Err(e.into()),
                // 이 기기도 열지 못하는 봉투(더 옛 판, 바꿔치기)는 누구도 열지 못한다. 남은 수로만 센다.
                Err(ResealError::Open(_)) => report.left += 1,
            }
        }
        for chunk in rows.chunks(MAX_ROWS_PER_REQUEST as usize) {
            let response = transport
                .push(PushRequest {
                    protocol: PROTOCOL_VERSION,
                    rows: chunk.to_vec(),
                })
                .await?;
            check_protocol(response.protocol)?;
            report.resealed += response.accepted.len();
            // 거절된 다시 봉하기: 새 행 이름에 지금 판의 봉투가 있으면(`current_seq` 가 있음) 서버가 `replaces` 의 옛 판
            // 봉투를 그래도 지웠다 — 새 판으로 대체된 것이다. 없는데 거절된 것은 남은 수다.
            for rejected in &response.rejected {
                if rejected.current_seq.is_some() {
                    report.superseded += 1;
                } else {
                    report.left += 1;
                }
            }
        }
        Ok(Some(report))
    }

    /// 한 번의 동기화: 풀 → 푸시, 거절이 있으면 풀 → 푸시를 거절이 [`MAX_REJECTED_PUSHES`] 번 이어질 때까지.
    pub async fn sync_now<T: Transport>(
        &mut self,
        store: &mut SettingsStore,
        transport: &mut T,
        gate: &mut impl ApplyGate,
    ) -> Result<SyncReport, SyncError> {
        self.sync_with(store, None, transport, gate, FirstSync::Merge)
            .await
    }

    /// 기록 몫(작업 D)까지 도는 한 번의 동기화. `history` 는 이 기기의 기록 DB 다. 기록 몫이 꺼져 있으면
    /// [`sync_now`](Self::sync_now) 와 같다.
    pub async fn sync_now_with_history<T: Transport>(
        &mut self,
        store: &mut SettingsStore,
        history: &mut Store,
        transport: &mut T,
        gate: &mut impl ApplyGate,
    ) -> Result<SyncReport, SyncError> {
        self.sync_with(store, Some(history), transport, gate, FirstSync::Merge)
            .await
    }

    /// [`sync_first`](Self::sync_first) 의 기록 몫까지 도는 꼴. 기록 몫은 바꾸기에서도 합친다 — 기록 행은 기기마다 다른
    /// ID 라 같은 키의 「이 기기 값」이 없고, 서버에 없는 이 기기의 기록을 지우면 받아쓴 글을 잃는다.
    pub async fn sync_first_with_history<T: Transport>(
        &mut self,
        store: &mut SettingsStore,
        history: &mut Store,
        transport: &mut T,
        gate: &mut impl ApplyGate,
        mode: FirstSync,
    ) -> Result<SyncReport, SyncError> {
        self.sync_with(store, Some(history), transport, gate, mode)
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
        self.sync_with(store, None, transport, gate, mode).await
    }

    async fn sync_with<T: Transport>(
        &mut self,
        store: &mut SettingsStore,
        mut history: Option<&mut Store>,
        transport: &mut T,
        gate: &mut impl ApplyGate,
        mode: FirstSync,
    ) -> Result<SyncReport, SyncError> {
        let mut report = SyncReport {
            resealed: self.reseal_previous(store, transport).await?,
            ..SyncReport::default()
        };
        let first = self
            .pull_with(store, history.as_deref_mut(), transport, gate, mode)
            .await?;
        // 되감긴 서버를 알아보고 처음부터 다시 받는 것은 한 번의 동기화에 한 번이다. 두 번째는 보통 거절로 센다 —
        // 되감김을 알리는 서버가 거짓을 이어 가도 끝난다.
        let mut rewound = first.rewound;
        report.pulls.push(first);
        let mut rejections = 0;
        loop {
            let push = self
                .push_with(store, history.as_deref_mut(), transport)
                .await?;
            report.pushes.push(push);
            if push.rewound && !rewound {
                rewound = true;
                report.pulls.push(
                    self.pull_with(
                        store,
                        history.as_deref_mut(),
                        transport,
                        gate,
                        FirstSync::Merge,
                    )
                    .await?,
                );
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
            report.pulls.push(
                self.pull_with(
                    store,
                    history.as_deref_mut(),
                    transport,
                    gate,
                    FirstSync::Merge,
                )
                .await?,
            );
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
        let (pulled, _, _) = fetch_since(transport, 0).await?;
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
        // 기록 몫은 첫 동기화에서도 합치기만 한다(`sync_first_with_history`). 미리보기는 설정 몫만 센다.
        for scope in Scope::SETTINGS.into_iter().filter(|s| states.enabled(*s)) {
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
                                if kept_by_replace(*table, &local.key) {
                                    replace_counts.kept_local += 1;
                                } else {
                                    replace_counts.removed_local += 1;
                                }
                            }
                        }
                        Some(r) => {
                            let differs = !same_content(&local, r);
                            if differs {
                                replace_counts.from_server += 1;
                                match merge(Some(&local), None, r) {
                                    Merge::TakeRemote { .. } => merge_counts.from_server += 1,
                                    Merge::KeepLocal => {
                                        merge_counts.kept_local += 1;
                                        if *table == SettingsTable::Document
                                            && local.key == "language"
                                            && hide_differs(&local, r)
                                        {
                                            preview.language_hide_at_risk = true;
                                        }
                                    }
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
        self.pull_with(store, None, transport, gate, FirstSync::Merge)
            .await
    }

    async fn pull_with<T: Transport>(
        &mut self,
        store: &mut SettingsStore,
        history: Option<&mut Store>,
        transport: &mut T,
        gate: &mut impl ApplyGate,
        mode: FirstSync,
    ) -> Result<PullReport, SyncError> {
        let connection = store.sync_connection()?.ok_or(SyncError::NotConnected)?;
        // 기록 몫이 켜져 있는데 기록 DB 가 없으면 받지 않는다 — 받아서 건너뛰면 순번이 그 행들을 지나가 다시 오지 않는다.
        if scope_states(store)?.enabled(Scope::History) && history.is_none() {
            return Err(SyncError::HistoryUnavailable);
        }
        let mut report = PullReport::default();

        let (mut pulled, last_seq, key_version) =
            fetch_since(transport, connection.pull_seq).await?;
        if key_version > self.keys.version() {
            // 다른 기기가 키를 바꿨다(D-79). 새 키의 봉투는 열 수 없고, 이 기기의 변경을 옛 키로 올리면 서버가 거절한다.
            // 켜진 몫을 모두 보류하고 받은 순번도 올리지 않는다 — 새 키를 되찾으면 처음부터 받는다.
            let states = scope_states(store)?;
            let reason = HoldReason::KeyVersion {
                found: key_version,
                have: self.keys.version(),
            };
            let now = self.clock.now();
            store.write_at(self.device_id, now, |w| -> Result<(), SyncError> {
                for scope in Scope::ALL.into_iter().filter(|s| states.enabled(*s)) {
                    w.set_sync_scope(
                        &SyncScopeState {
                            scope: scope.name().to_owned(),
                            enabled: true,
                            held_reason: Some(
                                serde_json::to_string(&reason).expect("reason serializes"),
                            ),
                            held_from_seq: Some(connection.pull_seq.saturating_add(1)),
                        },
                        now,
                    )?;
                    report.held.insert(scope, reason.clone());
                }
                Ok(())
            })?;
            report.received = pulled.len();
            return Ok(report);
        }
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
        let mut history_rows: Vec<(Seq, HistoryRow)> = Vec::new();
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
                Ok(Opened::History(row)) => {
                    if states.enabled(Scope::History) {
                        first_seq.entry(Scope::History).or_insert(seq);
                        history_rows.push((seq, row));
                    } else {
                        report.skipped += 1;
                    }
                    continue;
                }
                Ok(Opened::UnknownCollection(_)) => {
                    report.skipped += 1;
                    continue;
                }
                Ok(Opened::NewerSchema { found }) => HoldReason::NewerSchema {
                    found,
                    supported: if HistoryTable::from_name(&envelope.collection).is_some() {
                        talkloft_store::HISTORY_SYNC_SCHEMA_VERSION
                    } else {
                        SETTINGS_SCHEMA_VERSION
                    },
                },
                Err(OpenError::KeyVersion { found, have }) if found < have => {
                    // 키 교체 뒤 아직 다시 봉하지 않은 옛 판의 봉투다. 바꾼 기기가 새 키로 다시 올리면 새 순번으로 온다.
                    report.skipped += 1;
                    continue;
                }
                Err(OpenError::KeyVersion { found, have }) => {
                    HoldReason::KeyVersion { found, have }
                }
                Err(OpenError::Undecryptable | OpenError::Malformed(_)) => HoldReason::Unreadable,
            };
            // 기록 몫의 읽지 못한 행(더 새 값 판, 모르는 `status` 등)은 기록 몫만 보류한다. 설정 몫은 그대로 얹는다.
            if HistoryTable::from_name(&envelope.collection).is_some() {
                if states.enabled(Scope::History) {
                    first_seq.entry(Scope::History).or_insert(seq);
                    held.entry(Scope::History).or_insert((reason, seq));
                } else {
                    report.skipped += 1;
                }
                continue;
            }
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
            // 바꾸기는 서버에 행이 하나도 없는 몫도 본다 — 서버에 없는 이 기기의 항목을 지운다. 기록 몫은 합친다.
            for scope in Scope::SETTINGS {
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

        let mut history_synced = Vec::new();
        if !history_rows.is_empty() && !held.contains_key(&Scope::History) {
            let history = history.ok_or(SyncError::HistoryUnavailable)?;
            let applied = apply_history(history, &mut history_rows, &history_sync_row_map(store)?)?;
            if applied.applied > 0 {
                report.applied.insert(Scope::History, applied.applied);
            }
            if applied.overwritten > 0 {
                report
                    .overwritten
                    .insert(Scope::History, applied.overwritten);
            }
            history_synced = applied.synced;
            if let Some(reason) = applied.hold {
                held.insert(Scope::History, (reason, first_seq[&Scope::History]));
            }
        }

        let mut pull_seq = top;
        store.write_at(self.device_id, now, |w| -> Result<(), SyncError> {
            // 얹은 기록 행의 맞춘 판. 기록 DB 의 커밋 뒤라 한 트랜잭션이 아니다 — 여기서 실패하면 순번도 오르지 않아 다음
            // 풀이 같은 행을 다시 받아(같은 판이라 바뀌지 않는다) 다시 적는다.
            for state in &history_synced {
                w.set_history_sync_row(state)?;
            }
            for scope in Scope::ALL {
                let was = states.held(scope);
                let received = rows.contains_key(&scope)
                    || (scope == Scope::History && !history_rows.is_empty());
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
                } else if was && received {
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
                            || kept_by_replace(*table, &local.key)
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
            gate.check(&change, w).map_err(|refusal| {
                Fail::Hold(HoldReason::Rejected {
                    message: refusal.message,
                    missing_language_packs: refusal.missing_language_packs,
                })
            })?;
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
        self.push_with(store, None, transport).await
    }

    async fn push_with<T: Transport>(
        &mut self,
        store: &mut SettingsStore,
        mut history: Option<&mut Store>,
        transport: &mut T,
    ) -> Result<PushReport, SyncError> {
        let connection = store.sync_connection()?.ok_or(SyncError::NotConnected)?;
        let account_id = connection.account_id;
        let rows = outgoing(store, history.as_deref_mut())?;
        let mut report = PushReport::default();
        let pushed = self
            .push_rows(store, &rows, &account_id, transport, &mut report)
            .await;
        match pushed {
            Err(error) if is_storage_limit(&error) => {
                self.push_over_limit(store, history, &account_id, transport)
                    .await
            }
            other => other.map(|()| report),
        }
    }

    /// 저장 한도에 막힌 푸시를 나눠서 다시 한다. 서버는 늘어나는 행이 하나라도 있으면 그 푸시를 통째로 거절하므로, 지우기를
    /// 먼저 올리고, 지운 행의 내용을 빼 자리를 비운 뒤, 설정과 기록을 따로 올린다. 한쪽이 막혀도 다른 쪽은 올린다.
    ///
    /// 서버에 없는 행의 지운 표시([`Outgoing::is_unsent_deletion`])는 맨 끝에 올리고, 자리가 없으면 오류 없이 이 기기에
    /// 둔다. 이미 화면에서 사라져 사람이 할 수 있는 일이 없다.
    /// 한도가 없는 계정은 여기에 오지 않는다.
    async fn push_over_limit<T: Transport>(
        &mut self,
        store: &mut SettingsStore,
        history: Option<&mut Store>,
        account_id: &str,
        transport: &mut T,
    ) -> Result<PushReport, SyncError> {
        let mut report = PushReport::default();
        // 앞의 푸시가 여러 요청이었으면 일부는 이미 받아들여졌다. 남은 것을 다시 읽는다.
        let (deletions, rest): (Vec<_>, Vec<_>) = outgoing(store, history)?
            .into_iter()
            .partition(Outgoing::deletes_a_stored_row);
        let (unsent, rest): (Vec<_>, Vec<_>) =
            rest.into_iter().partition(Outgoing::is_unsent_deletion);
        let deletions: Vec<_> = deletions.into_iter().map(Outgoing::bare).collect();
        self.push_rows(store, &deletions, account_id, transport, &mut report)
            .await?;
        self.drop_deleted_content(account_id, transport).await?;
        let (settings, history): (Vec<_>, Vec<_>) = rest
            .into_iter()
            .partition(|row| matches!(row, Outgoing::Settings(..)));
        let mut full = None;
        for rows in [settings, history] {
            if report.rewound {
                break;
            }
            match self
                .push_rows(store, &rows, account_id, transport, &mut report)
                .await
            {
                Err(error) if is_storage_limit(&error) => full = Some(error),
                other => other?,
            }
        }
        if let Some(error) = full {
            return Err(error);
        }
        if !report.rewound {
            let unsent: Vec<_> = unsent.into_iter().map(Outgoing::bare).collect();
            match self
                .push_rows(store, &unsent, account_id, transport, &mut report)
                .await
            {
                Err(error) if is_storage_limit(&error) => {}
                other => other?,
            }
        }
        Ok(report)
    }

    /// 서버에 내용을 품은 채 남은 지운 행을 내용 없이 다시 올린다. 봉투가 작아지는 것만 올린다. 앱은 지운 항목도 본문째 올려 두므로 이것 없이는 지워도
    /// 저장량이 줄지 않는다. 판은 그대로라 어느 기기의 값도 바뀌지 않는다. 열지 못하는 행은 그대로 둔다.
    async fn drop_deleted_content<T: Transport>(
        &mut self,
        account_id: &str,
        transport: &mut T,
    ) -> Result<(), SyncError> {
        let (mut pulled, last_seq, _) = fetch_since(transport, self.swept).await?;
        let mut seen = last_seq;
        if last_seq < self.swept {
            // 되감긴 서버다. 처음부터 훑는다.
            (pulled, seen, _) = fetch_since(transport, 0).await?;
        }
        let mut rows = Vec::new();
        for PulledRow { seq, envelope } in pulled {
            let bare = match open(&self.keys, account_id, &envelope) {
                Ok(Opened::Row(row)) => match without_content(&row) {
                    Some(row) => seal(&self.keys, account_id, &row, &mut self.rng)?,
                    None => continue,
                },
                Ok(Opened::History(row)) => match history_without_content(&row) {
                    Some(row) => seal_history(&self.keys, account_id, &row, &mut self.rng)?,
                    None => continue,
                },
                _ => continue,
            };
            if bare.ciphertext.len() >= envelope.ciphertext.len() {
                continue;
            }
            rows.push(PushRow {
                base_seq: Some(seq),
                envelope: bare,
                replaces: None,
            });
        }
        for chunk in rows.chunks(MAX_ROWS_PER_REQUEST as usize) {
            // 그 사이 바뀐 행은 거절된다. 그 행은 새 순번이라 다음에 다시 본다.
            let response = transport
                .push(PushRequest {
                    protocol: PROTOCOL_VERSION,
                    rows: chunk.to_vec(),
                })
                .await?;
            check_protocol(response.protocol)?;
        }
        self.swept = seen;
        Ok(())
    }

    /// 행들을 요청 크기로 나눠 올리고 받아들여진 것을 적는다. 되감긴 서버를 알아보면 멈춘다.
    async fn push_rows<T: Transport>(
        &mut self,
        store: &mut SettingsStore,
        rows: &[Outgoing],
        account_id: &str,
        transport: &mut T,
        report: &mut PushReport,
    ) -> Result<(), SyncError> {
        for chunk in rows.chunks(MAX_ROWS_PER_REQUEST as usize) {
            // 행 이름 → (보낸 행, 보낼 때의 `base_seq`).
            let mut sent: HashMap<String, (&Outgoing, Option<Seq>)> = HashMap::new();
            let mut request = PushRequest {
                protocol: PROTOCOL_VERSION,
                rows: Vec::with_capacity(chunk.len()),
            };
            for row in chunk {
                let envelope = row.seal(&self.keys, account_id, &mut self.rng)?;
                let base_seq = row.base_seq();
                sent.insert(envelope.row_id.clone(), (row, base_seq));
                request.rows.push(PushRow {
                    base_seq,
                    envelope,
                    replaces: None,
                });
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
                        match row {
                            Outgoing::Settings(row, _) => w.set_sync_row(&SyncRowState {
                                table: row.table,
                                key: row.key.clone(),
                                server_seq: accepted.seq,
                                synced: row.stamp(),
                            })?,
                            Outgoing::History { row, .. } => {
                                w.set_history_sync_row(&HistorySyncRow {
                                    table: row.table(),
                                    key: row.id.clone(),
                                    server_seq: accepted.seq,
                                    synced: row.stamp(),
                                })?
                            }
                        }
                    }
                    Ok(())
                },
            )?;
            if rewound {
                report.rewound = true;
                break;
            }
        }
        Ok(())
    }
}

/// 첫 동기화의 「서버 값으로 바꾸기」가 서버에 없어도 지우지 않는 이 기기의 행: 문서 `language`(D-76). 2판 앱은 이
/// 문서를 모르므로 서버에 없는 것은 「다른 기기가 언어를 고르지 않았다」가 아니라 「고를 수 없었다」일 수 있다. 지우면
/// 판 올림이 적은 `hide`(1단계 처음 사전에서 지운 항목 끄기)가 사람 뜻 없이 사라지고, 그 톰스톤이 나중 시각이라 다른
/// 기기가 판을 올리며 적을 `hide` 도 이긴다(D-76 B 의 이월, sync.md 「첫 동기화」). 서버에 `language` 행이 있으면 평소처럼
/// 서버 값으로 바뀐다.
fn kept_by_replace(table: SettingsTable, key: &str) -> bool {
    table == SettingsTable::Document && key == "language"
}

/// 두 `language` 문서의 `hide` 칸이 다른가(서버 쪽에 `hide` 가 있을 때만). 문서 모양은 config 의 것이지만 이 크레이트는
/// config 를 모르므로 칸 이름 하나만 JSON 으로 본다. 읽지 못하면 다르지 않다고 본다(알림을 띄울 근거가 없다).
fn hide_differs(local: &SettingsRow, remote: &SettingsRow) -> bool {
    let hide = |row: &SettingsRow| {
        row.body
            .as_ref()
            .and_then(|b| serde_json::from_str::<serde_json::Value>(b.expose()).ok())
            .and_then(|v| v.get("hide").cloned())
            .filter(|h| !h.is_null())
    };
    match hide(remote) {
        Some(remote_hide) => hide(local) != Some(remote_hide),
        None => false,
    }
}

/// `since` 뒤의 봉투를 쪽마다 모두 받는다. 둘째 값은 첫 쪽이 알린 서버의 `last_seq`, 셋째는 계정의 키 판이다.
async fn fetch_since<T: Transport>(
    transport: &mut T,
    since: Seq,
) -> Result<(Vec<PulledRow>, Seq, u32), SyncError> {
    let start = since;
    let mut since = since;
    let mut pulled = Vec::new();
    let mut last_seq = None;
    let mut key_version = 1;
    loop {
        let page = transport
            .pull(PullRequest {
                protocol: PROTOCOL_VERSION,
                since,
                limit: MAX_ROWS_PER_REQUEST,
            })
            .await?;
        check_protocol(page.protocol)?;
        if last_seq.is_none() {
            key_version = page.key_version;
        }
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
    Ok((pulled, last_seq.unwrap_or(0), key_version))
}

fn is_storage_limit(error: &SyncError) -> bool {
    matches!(
        error,
        SyncError::Transport(TransportError::LimitExceeded(AccountLimit::Storage))
    )
}

/// 켜져 있고 보류가 아닌 몫의 올리지 못한 행.
fn outgoing(
    store: &mut SettingsStore,
    history: Option<&mut Store>,
) -> Result<Vec<Outgoing>, SyncError> {
    let mut rows: Vec<Outgoing> = pending(store)?
        .into_iter()
        .map(|(row, state)| Outgoing::Settings(row, state))
        .collect();
    match history {
        Some(history) => {
            let gone = history.deleted_history_ids()?;
            for (table, id, state) in pending_history(store, history)? {
                // 목록을 만든 뒤 사라진 행은 올릴 것이 없다.
                if let Some(row) = history.history_row(table, &id)? {
                    let gone = gone.contains(&id);
                    rows.push(Outgoing::History { row, state, gone });
                }
            }
        }
        None if scope_states(store)?.enabled(Scope::History) => {
            return Err(SyncError::HistoryUnavailable);
        }
        None => {}
    }
    Ok(rows)
}

/// 올릴 행 하나.
enum Outgoing {
    Settings(SettingsRow, Option<SyncRowState>),
    History {
        row: HistoryRow,
        state: Option<HistorySyncRow>,
        /// 지운 행이거나, 지운 발화의 수정이다([`Store::deleted_history_ids`]).
        gone: bool,
    },
}

impl Outgoing {
    /// 서버에 있는 행을 지우는 것인가. 서버에 없던 행이면 지운 것이라도 행이 하나 늘어난다.
    fn deletes_a_stored_row(&self) -> bool {
        let deleted = match self {
            Self::Settings(row, _) => row.deleted_at.is_some(),
            Self::History { row, .. } => row.deleted_at.is_some(),
        };
        deleted && self.base_seq().is_some()
    }

    /// 서버에 없는 행을 지운 것인가(풀이 먼저라 서버에 있으면 순번을 안다). 지운 발화의 수정도 같다 — 수정만 올라가면 다른
    /// 기기가 가리키는 발화가 없어 기록 몫을 보류한다.
    ///
    /// 이 행도 버리지는 않는다. 되감긴 서버에서는 전에 올렸던 행도 이 꼴이고, 다른 기기가 옛 값을 다시 올릴 수 있다. 이
    /// 기기에 남아 있으면 그때 판을 견줘 이긴다.
    fn is_unsent_deletion(&self) -> bool {
        let gone = match self {
            Self::Settings(row, _) => row.deleted_at.is_some(),
            Self::History { gone, .. } => *gone,
        };
        gone && self.base_seq().is_none()
    }

    /// 지운 행이면 내용을 뺀다.
    fn bare(self) -> Self {
        match self {
            Self::Settings(row, state) => {
                Self::Settings(without_content(&row).unwrap_or(row), state)
            }
            Self::History { row, state, gone } => Self::History {
                row: history_without_content(&row).unwrap_or(row),
                state,
                gone,
            },
        }
    }

    fn base_seq(&self) -> Option<Seq> {
        match self {
            Self::Settings(_, state) => state.as_ref().map(|s| s.server_seq),
            Self::History { state, .. } => state.as_ref().map(|s| s.server_seq),
        }
    }

    fn seal(
        &self,
        keys: &SubKeys,
        account_id: &str,
        rng: &mut impl RandomSource,
    ) -> Result<talkloft_sync_proto::Envelope, RandomUnavailable> {
        match self {
            Self::Settings(row, _) => seal(keys, account_id, row, rng),
            Self::History { row, .. } => seal_history(keys, account_id, row, rng),
        }
    }
}

/// 얹다가 멈춘 까닭: 저장소 오류이거나 그 몫을 보류할 사유.
enum Fail {
    Store(talkloft_store::Error),
    Hold(HoldReason),
}

impl From<talkloft_store::Error> for Fail {
    fn from(e: talkloft_store::Error) -> Self {
        match e {
            // 받은 `position`·기록 행 ID 가 꼴에 맞지 않으면 봉투가 틀린 것이다. DB 를 망가뜨리지 않고 보류한다.
            talkloft_store::Error::InvalidPosition
            | talkloft_store::Error::InvalidHistoryRow(_) => Fail::Hold(HoldReason::Unreadable),
            other => Fail::Store(other),
        }
    }
}

/// 받은 기록 행을 얹은 결과.
#[derive(Default)]
struct HistoryApplied {
    applied: usize,
    overwritten: usize,
    /// 이번에 본 행의 맞춘 판(얹었든 이 기기 판이 이겼든). 설정 DB `sync_row` 에 적는다.
    synced: Vec<HistorySyncRow>,
    /// 얹다가 보류할 사유가 생겼다. 그 앞 쪽은 이미 커밋했다.
    hold: Option<HoldReason>,
}

/// 받은 기록 행을 기기 → 발화 → 수정 순서로 [`HISTORY_APPLY_CHUNK`] 행씩 얹는다. 충돌 규칙은 설정 몫과 같다(판 순서,
/// 같은 판이면 그대로). 기록 행은 설정 값이 아니라 검증(`ApplyGate`)·변경 기록을 지나지 않는다 — 값 목록은 봉투를 열 때
/// 이미 보았다.
fn apply_history(
    history: &mut Store,
    rows: &mut [(Seq, HistoryRow)],
    synced: &HashMap<(HistoryTable, String), HistorySyncRow>,
) -> Result<HistoryApplied, SyncError> {
    rows.sort_by_key(|(seq, row)| (row.table(), *seq));
    let mut out = HistoryApplied::default();
    for chunk in rows.chunks(HISTORY_APPLY_CHUNK) {
        let result =
            history.write_history(|w| -> Result<(usize, usize, Vec<HistorySyncRow>), Fail> {
                let (mut applied, mut overwritten, mut done) = (0, 0, Vec::new());
                for (seq, row) in chunk {
                    let table = row.table();
                    let local = w.row(table, &row.id)?;
                    let merged = merge_stamps(
                        local.as_ref().map(HistoryRow::stamp),
                        synced.get(&(table, row.id.clone())).map(|s| s.synced),
                        row.stamp(),
                        || local.as_ref().is_some_and(|l| same_history_content(l, row)),
                    );
                    if let Merge::TakeRemote { overwrote_local } = merged {
                        check_references(w, row)?;
                        w.put_received(row)?;
                        applied += 1;
                        overwritten += usize::from(overwrote_local);
                    }
                    done.push(HistorySyncRow {
                        table,
                        key: row.id.clone(),
                        server_seq: *seq,
                        synced: row.stamp(),
                    });
                }
                Ok((applied, overwritten, done))
            });
        match result {
            Ok((applied, overwritten, done)) => {
                out.applied += applied;
                out.overwritten += overwritten;
                out.synced.extend(done);
            }
            Err(Fail::Hold(reason)) => {
                out.hold = Some(reason);
                break;
            }
            Err(Fail::Store(e)) => return Err(e.into()),
        }
    }
    Ok(out)
}

/// 받은 발화·수정이 가리키는 기기·발화가 이 기기에 있는가. 기기 행은 발화보다, 발화는 수정보다 먼저 올라가고 먼저 얹으므로
/// 정직한 서버에서는 늘 있다. 없으면(서버가 행을 잃었다) 외래 키 오류로 동기화 전체를 멈추는 대신 기록 몫을 보류한다.
fn check_references(w: &talkloft_store::HistoryWrite<'_>, row: &HistoryRow) -> Result<(), Fail> {
    let missing =
        |table: HistoryTable, id: &str| -> Result<bool, Fail> { Ok(!w.exists(table, id)?) };
    let device_missing = || missing(HistoryTable::Device, &row.device_id.to_string());
    let gone = match &row.values {
        talkloft_store::HistoryValues::Device { .. } => false,
        talkloft_store::HistoryValues::Utterance(_) => device_missing()?,
        talkloft_store::HistoryValues::Correction(c) => {
            device_missing()? || missing(HistoryTable::Utterance, &c.utterance_id.to_string())?
        }
    };
    if gone {
        return Err(Fail::Hold(HoldReason::Rejected {
            message: "받은 기록이 가리키는 기기나 발화가 서버에 없습니다".to_owned(),
            missing_language_packs: Vec::new(),
        }));
    }
    Ok(())
}

/// 사람이 보기에 같은 기록 값인가(지워짐 여부와 동기화하는 열).
fn same_history_content(a: &HistoryRow, b: &HistoryRow) -> bool {
    a.deleted_at.is_some() == b.deleted_at.is_some() && a.values == b.values
}

fn history_sync_row_map(
    store: &SettingsStore,
) -> Result<HashMap<(HistoryTable, String), HistorySyncRow>, SyncError> {
    Ok(store
        .history_sync_rows()?
        .into_iter()
        .map(|s| ((s.table, s.key.clone()), s))
        .collect())
}

/// 기록 몫(켜져 있고 보류가 아닐 때)에서 아직 올리지 못한 행: 서버와 맞춘 판이 없거나 지금 판과 다른 행. 톰스톤도 든다.
/// 기기 → 발화 → 수정 순서라 다른 행이 가리키는 행(기기·발화)이 서버에서 먼저 순번을 받는다. 판만 읽고 내용은 읽지 않는다.
pub fn pending_history(
    store: &SettingsStore,
    history: &Store,
) -> Result<Vec<(HistoryTable, String, Option<HistorySyncRow>)>, SyncError> {
    let states = scope_states(store)?;
    if !states.enabled(Scope::History) || states.held(Scope::History) {
        return Ok(Vec::new());
    }
    let mut synced = history_sync_row_map(store)?;
    let mut out = Vec::new();
    for table in HistoryTable::ALL {
        for (id, stamp) in history.history_stamps(table)? {
            let state = synced.remove(&(table, id.clone()));
            if state.as_ref().map(|s| s.synced) != Some(stamp) {
                out.push((table, id, state));
            }
        }
    }
    Ok(out)
}

/// 「동기화」 화면의 「업로드 대기」: 설정 몫과 기록 몫(기록 DB 를 넘겼을 때)을 합친 수. 서버에 없는 행을 지운 것은 세지
/// 않는다 — 화면에서 이미 사라졌고, 저장 한도에 막힌 계정에서는 자리가 날 때까지 남는다.
pub fn pending_count(store: &SettingsStore, history: Option<&Store>) -> Result<usize, SyncError> {
    let settings = pending(store)?;
    let mut count = settings
        .iter()
        .filter(|(row, state)| row.deleted_at.is_none() || state.is_some())
        .count();
    if let Some(history) = history {
        let gone = history.deleted_history_ids()?;
        count += pending_history(store, history)?
            .iter()
            .filter(|(_, id, state)| state.is_some() || !gone.contains(id))
            .count();
    }
    Ok(count)
}

/// 올릴 행이 하나라도 있는가. [`pending_count`] 가 세지 않는 것도 든다.
pub fn has_pending(store: &SettingsStore, history: Option<&Store>) -> Result<bool, SyncError> {
    Ok(!pending(store)?.is_empty()
        || match history {
            Some(history) => !pending_history(store, history)?.is_empty(),
            None => false,
        })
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

/// 새 동기화 키를 지금 키로 삼은 뒤(키를 바꾼 기기, 복구 암호문구로 되찾은 기기): 받은 순번 0, `sync_row` 비움, 보류를
/// 모두 푼다. `sync_row` 의 순번은 옛 키의 행 이름에 매긴 것이라 새 행 이름의 `base_seq` 로 쓰면 거절만 이어진다. 연결과
/// 몫 켜짐은 그대로다 — 다음 동기화가 처음부터 받아 합치고 올린다.
pub fn reset_for_new_key(
    store: &mut SettingsStore,
    device_id: DeviceId,
    now: UnixMillis,
) -> Result<(), SyncError> {
    let states = scope_states(store)?;
    store.write_at(device_id, now, |w| -> Result<(), talkloft_store::Error> {
        w.reset_sync_progress(now)?;
        for scope in Scope::ALL {
            if states.held(scope) {
                w.set_sync_scope(
                    &SyncScopeState {
                        scope: scope.name().to_owned(),
                        enabled: states.enabled(scope),
                        held_reason: None,
                        held_from_seq: None,
                    },
                    now,
                )?;
            }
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
