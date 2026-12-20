//! 동기화 겉면(D-72 작업 D, D-75 작업 E, docs/guides/design/ffi.md 「동기화」). 동기화 자체(받은 값 검증·보류·변경 기록,
//! 키·토큰 읽기, 연결·기기 관리)는 host 의 [`SyncDriver`] 가 하고 — 데스크톱 설정 창과 같은 진입점이다 — 여기는 그것을
//! 화면 레코드로 옮기고, Android 가 부르는 때(D-72 「동기화를 Android 에서 돌리는 때」)의 판정([`SyncTrigger`])을 둔다.
//!
//! 동기화 키가 든 글자(연결 코드·초대 링크·복구 초대)와 복구 암호문구는 [`SensitiveText`] 로만 건너고, 받자마자
//! `SecretString` 으로 감싸 로그·오류·레코드 어디에도 싣지 않는다. 오류는 `Sync { code }`(host `SyncProblem::kind`)뿐이다.
//!
//! 타이머는 없다(D-71 「모바일 경계」): 언제 부를지는 Kotlin(IME·설정 화면·WorkManager)이 정하고, 부른 때 서버에 물을지만
//! [`TalkloftCore::sync_on`] 이 정한다.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use talkloft_host::relay::{RelayLinkError, SyncReleased};

use secrecy::SecretString;
use talkloft_host::Host;
use talkloft_host::relay as host_relay;
use talkloft_host::sync::{
    FirstSync, FirstSyncCounts, FirstSyncPreview, HoldReason, LINK_CODE_SCHEME, RelayOfferFailure,
    Scope, SyncDriver, SyncOutcome, SyncProblem, SyncStatus,
};

use crate::core::TalkloftCore;
use crate::error::TalkloftError;
use crate::relay::{self, RelayUseView, SyncRelayOfferView};
use crate::sensitive::SensitiveText;

/// IME 가 뜰 때·설정 화면을 열 때의 동기화는 마지막으로 서버에 물은 때에서 이만큼 지났을 때만 한다(D-72 「동기화를 Android
/// 에서 돌리는 때」의 IME 1분. 설정 화면은 Android 에서 앞에 올 때마다(앱 전환·권한 창·QR 에서 돌아올 때) 열리므로 같은
/// 간격을 둔다 — D-75 작업 E 판단 기록).
pub(crate) const KEYBOARD_INTERVAL: Duration = Duration::from_secs(60);

// ---- 화면 레코드 ----

/// 동기화 몫(D-71 「무엇을 동기화하는가」). 기록 몫은 처음에 꺼져 있다(D-71 작업 D).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum SyncScope {
    Profiles,
    Dictionary,
    Prompts,
    History,
}

impl SyncScope {
    fn of(name: &str) -> Option<Self> {
        Some(match Scope::from_name(name)? {
            Scope::Profiles => Self::Profiles,
            Scope::Dictionary => Self::Dictionary,
            Scope::Prompts => Self::Prompts,
            Scope::History => Self::History,
        })
    }

    fn scope(self) -> Scope {
        match self {
            Self::Profiles => Scope::Profiles,
            Self::Dictionary => Scope::Dictionary,
            Self::Prompts => Scope::Prompts,
            Self::History => Scope::History,
        }
    }
}

/// 보류 사유(sync.md 「보류」). `Rejected` 의 `messages` 는 이 기기 검증의 진단 줄(몫·키 경로와 사유, 값은 없음)이고,
/// `missing_language_packs` 는 받은 값이 고른, 이 기기에 없는 언어 팩 `id` 다(D-76 작업 F).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SyncHoldView {
    /// 더 새 판 앱이 쓴 값이다. 앱을 올리면 받는다.
    NewerSchema { found: u32, supported: u32 },
    /// 다른 기기가 동기화 키를 바꿨다(D-79). 새 연결 코드로 다시 연결하거나 복구 암호문구로 새 키를 되찾는다.
    KeyVersion { found: u32, have: u32 },
    /// 열 수 없거나 모양이 틀린 봉투.
    Unreadable,
    Rejected {
        messages: Vec<String>,
        missing_language_packs: Vec<String>,
    },
}

impl From<&HoldReason> for SyncHoldView {
    fn from(reason: &HoldReason) -> Self {
        match reason {
            HoldReason::NewerSchema { found, supported } => Self::NewerSchema {
                found: *found,
                supported: *supported,
            },
            HoldReason::KeyVersion { found, have } => Self::KeyVersion {
                found: *found,
                have: *have,
            },
            HoldReason::Unreadable => Self::Unreadable,
            HoldReason::Rejected {
                message,
                missing_language_packs,
            } => Self::Rejected {
                messages: message.lines().map(str::to_owned).collect(),
                missing_language_packs: missing_language_packs.clone(),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncScopeView {
    pub scope: SyncScope,
    pub enabled: bool,
    pub held: Option<SyncHoldView>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncScopeCount {
    pub scope: SyncScope,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncConnectionView {
    pub server_url: String,
    pub device_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncErrorView {
    /// host `SyncProblem::kind`(`unreachable`·`unauthorized`·`stale_key` 등). 화면이 문구를 고른다.
    pub problem: String,
    /// 이 오류가 처음 난 때(유닉스 밀리초). 이어지는 동안 그대로다.
    pub since_ms: i64,
}

/// 「동기화」 화면·홈 준비 상태가 보이는 상태. 설정 DB 와 이번 프로세스에서 기억한 것만 읽고 서버에 묻지 않는다.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncStatusView {
    /// 연결하지 않았으면 없다.
    pub connection: Option<SyncConnectionView>,
    pub last_synced_at_ms: Option<i64>,
    /// 올리지 못한 변경 수(켜져 있고 보류가 아닌 몫).
    pub pending: u32,
    pub scopes: Vec<SyncScopeView>,
    /// 이 프로세스의 마지막 동기화 오류.
    pub last_error: Option<SyncErrorView>,
    /// 이 기기의 올리지 못한 변경이 다른 기기의 더 나중 값에 진 수(이 프로세스, 몫마다).
    pub overwritten: Vec<SyncScopeCount>,
    pub running: bool,
    /// 홈 할 일로 보일 오류다(해제된 기기, 판이 다름, 키가 없거나 바뀜, 하루 넘게 실패).
    pub needs_attention: bool,
    pub key_version: Option<u32>,
    /// 연결했는데 동기화 키가 없다(복구 초대로 붙은 뒤 암호문구를 맞히지 못함). 「동기화 키 되찾기」를 보인다.
    pub needs_key: bool,
    /// 이 기기가 바꾼 키의 교체가 아직 끝나지 않았다(다음 동기화가 이어 한다).
    pub rotating: bool,
    /// 연결한 뒤 첫 동기화 고르기(합치기·바꾸기)를 기다린다. 이때 [`TalkloftCore::sync_on`] 은 서버에 묻지 않는다.
    pub first_pending: bool,
}

/// 한 번의 동기화 결과와 그 뒤 상태.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncRunView {
    pub applied: Vec<SyncScopeCount>,
    pub overwritten: Vec<SyncScopeCount>,
    pub held: Vec<SyncScope>,
    pub rewound: bool,
    pub gave_up: bool,
    pub status: SyncStatusView,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FirstSyncMode {
    /// 합친다(같은 항목은 나중 값). 기본이다.
    Merge,
    /// 서버 값으로 바꾼다. 서버에 없는 이 기기의 항목은 지운다(바꾸기 전 값은 변경 기록 `sync` 에 남는다).
    Replace,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FirstSyncScopeView {
    pub scope: SyncScope,
    pub from_server: u32,
    pub kept_local: u32,
    pub removed_local: u32,
}

/// 첫 동기화 고르기(연결 흐름 ④ 앞)의 수. 서버 행을 받아 세기만 하고 아무것도 쓰지 않는다.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FirstSyncView {
    /// 서버에 이미 있는 항목 수. 0 이면 고를 것이 없다(첫 기기) — 화면은 합치기로 바로 간다.
    pub server_rows: u32,
    pub merge: Vec<FirstSyncScopeView>,
    pub replace: Vec<FirstSyncScopeView>,
    /// 합치면 이 기기에서 먼저 고른 받아쓰기 언어가 서버의 판 올림 `hide` 를 이긴다(D-76 작업 C).
    pub language_hide_at_risk: bool,
}

/// 「새 기기 연결」의 연결 코드(QR 과 같은 글자). 동기화 키가 들어 있어 [`SensitiveText`] 로만 건넌다 — 화면에 보이는
/// 자리(QR 그리기)와 「복사」에서만 꺼낸다.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SyncLinkCodeView {
    pub link_code: Arc<SensitiveText>,
    /// 이 시각(유닉스 밀리초)이 지나면 쓰지 못한다(10분, 한 번).
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncDeviceView {
    pub device_id: String,
    pub name: String,
    pub connected_at_ms: i64,
    pub last_seen_at_ms: i64,
    pub this_device: bool,
}

/// 릴레이를 끊지 못한 자리.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SyncRelayBlock {
    /// 보안 저장소.
    Secret,
    /// 설정 읽기·쓰기.
    Settings,
}

/// 동기화를 끊으면 함께 끊기는 릴레이와 키를 잃는 제공자.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncSharedRelays {
    pub relays: Vec<String>,
    pub keyless_providers: Vec<String>,
}

/// 「연결 끊기」의 결과.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SyncDisconnectView {
    Disconnected {
        /// 서버에서 이 기기를 해제했다.
        revoked: bool,
        /// 함께 끊은 릴레이의 토큰(이나 그 사본)을 키로 쓰던 제공자.
        keyless_providers: Vec<String>,
    },
    /// 함께 끊을 릴레이를 끊지 못해 동기화를 두었다. `force` 로 다시 부르면 끊는다.
    RelayBlocked {
        cause: SyncRelayBlock,
        /// 막히기 전에 끊은 릴레이의 토큰을 키로 쓰던 제공자.
        keyless_providers: Vec<String>,
    },
    /// 릴레이를 끊은 뒤 동기화를 끊지 못했다. `code` 는 동기화 오류의 종류, `relays` 는 이미 끊은 릴레이다.
    SyncFailed {
        code: String,
        relays: Vec<String>,
        /// 함께 끊은 릴레이의 토큰(이나 그 사본)을 키로 쓰던 제공자.
        keyless_providers: Vec<String>,
    },
}

/// 기기 목록과 「해제 뒤 키 교체」 권고(D-79).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncDevicesView {
    pub devices: Vec<SyncDeviceView>,
    /// 마지막 키 교체 뒤 해제한 기기 수. 0 보다 크면 화면이 키 교체를 권한다.
    pub revoked_since_key_change: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncRotateView {
    pub key_version: u32,
    /// 새 키를 감싼 복구본을 두었다. 아니면 서버의 옛 복구본이 지워졌다.
    pub recovery_set: bool,
    /// 교체 뒤 한 번의 동기화가 실패했으면 그 종류(교체는 끝났고 다음 동기화가 이어 한다).
    pub sync_problem: Option<String>,
    pub status: SyncStatusView,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncUnlockView {
    /// 이 기기에 키가 아예 없었다(복구 초대로 붙은 새 기기). 화면은 몫 고르기와 첫 동기화(④)로 간다.
    pub fresh: bool,
    pub status: SyncStatusView,
}

/// Android 호스트가 동기화를 부르는 때(D-72 사용자 결정 4). 「지금 동기화」는 [`TalkloftCore::sync_now`] 다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SyncTrigger {
    /// 키보드(IME)가 뜰 때. 마지막으로 물은 때에서 1분이 지났을 때만 묻는다.
    Keyboard,
    /// 앱의 설정 화면을 열 때(앞에 올 때). IME 와 같이 마지막으로 물은 지 1분이 지났을 때만 묻는다.
    SettingsOpened,
    /// 설정이 바뀐 5초 뒤. 올릴 것이 없으면 묻지 않는다.
    Changed,
    /// WorkManager 의 15분 주기 작업, 그리고 연결 흐름을 떠난 뒤의 한 번(간격 없음).
    Periodic,
}

// ---- 이 프로세스의 동기화 상태 ----

/// [`TalkloftCore`] 하나에 하나. 설정 DB 에 두지 않는다 — 프로세스가 죽으면 잊는다(데스크톱 앱을 다시 켤 때와 같다).
#[derive(Debug, Default)]
pub(crate) struct SyncState {
    /// 연결한 뒤 첫 동기화 고르기를 기다린다(데스크톱 `sync_first_pending`).
    first_pending: AtomicBool,
    /// [`TalkloftCore::sync_on`] 이 도는 중이다. 겹친 때는 서버에 묻지 않고 넘긴다.
    triggered: AtomicBool,
    /// 마지막으로 [`TalkloftCore::sync_on`] 이 서버에 물은 때(IME 의 1분 간격).
    last_attempt: Mutex<Option<Instant>>,
}

/// `sync_on` 이 서버에 물을지. 연결하지 않았거나, 첫 동기화 고르기를 기다리거나, 다른 동기화가 도는 중이면 묻지 않는다.
/// 바뀐 5초 뒤에는 올릴 것이 있을 때만, IME 가 뜰 때는 마지막으로 물은 때에서 1분이 지났을 때만 묻는다.
pub(crate) fn should_run(
    trigger: SyncTrigger,
    connected: bool,
    first_pending: bool,
    running: bool,
    pending: bool,
    since_last_attempt: Option<Duration>,
) -> bool {
    if !connected || first_pending || running {
        return false;
    }
    match trigger {
        SyncTrigger::Changed => pending,
        SyncTrigger::Keyboard | SyncTrigger::SettingsOpened => {
            since_last_attempt.is_none_or(|d| d >= KEYBOARD_INTERVAL)
        }
        SyncTrigger::Periodic => true,
    }
}

/// `triggered` 를 쥐고 있다가 놓는다.
struct Triggered<'a>(&'a AtomicBool);

impl Drop for Triggered<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

// ---- 값 옮기기 ----

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn scope_counts(counts: &BTreeMap<String, usize>) -> Vec<SyncScopeCount> {
    counts
        .iter()
        .filter(|(_, n)| **n > 0)
        .filter_map(|(name, n)| {
            Some(SyncScopeCount {
                scope: SyncScope::of(name)?,
                count: count(*n),
            })
        })
        .collect()
}

fn status_view(status: &SyncStatus, first_pending: bool) -> SyncStatusView {
    SyncStatusView {
        connection: status.connection.as_ref().map(|c| SyncConnectionView {
            server_url: c.server_url.clone(),
            device_id: c.device_id.clone(),
        }),
        last_synced_at_ms: status.last_synced_at,
        pending: count(status.pending),
        scopes: status
            .scopes
            .iter()
            .filter_map(|s| {
                Some(SyncScopeView {
                    scope: SyncScope::of(&s.scope)?,
                    enabled: s.enabled,
                    held: s.held.as_ref().map(SyncHoldView::from),
                })
            })
            .collect(),
        last_error: status.last_error.as_ref().map(|e| SyncErrorView {
            problem: e.kind.clone(),
            since_ms: e.since,
        }),
        overwritten: scope_counts(&status.overwritten),
        running: status.running,
        needs_attention: status.needs_attention,
        key_version: status.key_version,
        // 이 프로세스에서 아직 키를 보지 않았으면(앱 시작 직후) 「아니다」로 보인다 — 곧 도는 동기화가 채운다.
        needs_key: status.needs_key.unwrap_or(false),
        rotating: status.rotating.unwrap_or(false),
        first_pending: status.connection.is_some() && first_pending,
    }
}

fn run_view(outcome: &SyncOutcome, status: SyncStatusView) -> SyncRunView {
    SyncRunView {
        applied: scope_counts(&outcome.applied),
        overwritten: scope_counts(&outcome.overwritten),
        held: outcome
            .held
            .keys()
            .filter_map(|s| SyncScope::of(s))
            .collect(),
        rewound: outcome.rewound,
        gave_up: outcome.gave_up,
        status,
    }
}

fn first_view(preview: &FirstSyncPreview) -> FirstSyncView {
    let scopes = |map: &BTreeMap<Scope, FirstSyncCounts>| {
        map.iter()
            .filter_map(|(scope, c)| {
                Some(FirstSyncScopeView {
                    scope: SyncScope::of(scope.name())?,
                    from_server: count(c.from_server),
                    kept_local: count(c.kept_local),
                    removed_local: count(c.removed_local),
                })
            })
            .collect()
    };
    FirstSyncView {
        server_rows: count(preview.server_rows),
        merge: scopes(&preview.merge),
        replace: scopes(&preview.replace),
        language_hide_at_risk: preview.language_hide_at_risk,
    }
}

/// 동기화 오류 → `Sync { code }`. 로그에는 종류만 남긴다(문장에 서버 주소가 들 수 있다).
pub(crate) fn problem(problem: SyncProblem) -> TalkloftError {
    tracing::warn!(kind = problem.kind(), "sync call failed");
    TalkloftError::Sync {
        code: problem.kind().to_owned(),
    }
}

fn driver(host: &Host) -> Result<&SyncDriver, TalkloftError> {
    host.sync()
        .ok_or_else(|| TalkloftError::internal("no_settings_db"))
}

/// 받은 값으로 설정이 바뀌었으면 실행 중 구성을 바로 바꾼다. 동기화는 설정 DB 에 따로 연 연결로 쓰므로 host 가
/// 다른 연결의 커밋으로 알아보게 한다(Android 에는 데스크톱의 2초 감시가 없다).
fn after_sync(host: &Host, outcome: &SyncOutcome) {
    if outcome.changed_settings() {
        host.poll_settings();
    }
}

/// 연결 입력(붙여 넣은 글자, 읽은 QR)을 감싼다. 앞뒤 공백을 뗀다.
fn secret_of(text: &SensitiveText) -> SecretString {
    SecretString::from(text.expose_ref().trim().to_owned())
}

// ---- 겉면 ----

/// 동기화(D-72 작업 D, D-75 작업 E).
#[uniffi::export(async_runtime = "tokio")]
impl TalkloftCore {
    /// 지금 상태. 설정 DB 와 이 프로세스의 기억만 읽고 서버에 묻지 않는다(홈 준비 상태가 연 때마다 부른다).
    pub fn sync_status(&self) -> Result<SyncStatusView, TalkloftError> {
        let status = driver(self.host())?.status().map_err(problem)?;
        Ok(status_view(
            &status,
            self.sync_state().first_pending.load(Ordering::SeqCst),
        ))
    }

    /// 연결 흐름 ①: 초대 링크(`<서버 주소>/invite/<코드>`) 또는 다른 기기의 연결 코드(`talkloft-sync:…`, QR 과 같은 글자)로
    /// 붙는다. 동기화 키·기기 토큰은 `SecretStore` 에만 둔다. 첫 동기화는 하지 않는다 — 화면이 몫(과 첫 기기면 복구
    /// 암호문구)을 고른 뒤 [`TalkloftCore::sync_first`] 를 부른다. 그때까지 [`TalkloftCore::sync_on`] 은 서버에 묻지 않는다.
    pub async fn sync_connect(
        &self,
        input: Arc<SensitiveText>,
    ) -> Result<SyncStatusView, TalkloftError> {
        let input = secret_of(&input);
        self.on_sync(move |host| async move {
            use secrecy::ExposeSecret;
            let driver = driver(&host)?;
            let text = input.expose_secret();
            let connected = if text.starts_with(&format!("{LINK_CODE_SCHEME}:")) {
                driver.connect_code(text).await
            } else {
                driver.connect_invite(text).await
            };
            connected.map_err(problem)?;
            Ok(())
        })
        .await?;
        self.sync_state()
            .first_pending
            .store(true, Ordering::SeqCst);
        self.sync_status()
    }

    /// 복구 초대(`<서버 주소>/recover/<코드>`)와 복구 암호문구로 기존 계정에 붙는다(모든 기기를 잃었을 때, D-79). 붙은 뒤
    /// 암호문구가 틀리면 `Sync { wrong_passphrase }` 이고 이 기기는 키 없이 연결된 채로 남는다 — [`TalkloftCore::sync_recover_key`]
    /// 로 다시 넣는다. 되찾으면 연결 코드로 붙을 때처럼 첫 동기화 고르기를 기다린다.
    pub async fn sync_connect_recovery(
        &self,
        link: Arc<SensitiveText>,
        passphrase: Arc<SensitiveText>,
    ) -> Result<SyncStatusView, TalkloftError> {
        let link = secret_of(&link);
        let passphrase = SecretString::from(passphrase.expose_ref().to_owned());
        let result = self
            .on_sync(move |host| async move {
                use secrecy::ExposeSecret;
                driver(&host)?
                    .connect_recovery(link.expose_secret(), &passphrase)
                    .await
                    .map(|_| ())
                    .map_err(problem)
            })
            .await;
        if result.is_ok() {
            self.sync_state()
                .first_pending
                .store(true, Ordering::SeqCst);
        }
        result?;
        self.sync_status()
    }

    /// 연결 흐름을 끝내지 않고 떠났다(화면을 옮김). 첫 동기화 고르기를 그만 기다린다 — 다음 [`TalkloftCore::sync_on`] 이
    /// 기본(합치기)으로 돈다. 기다리던 중이었으면 `true`(부르는 쪽이 곧 한 번 부른다).
    pub fn sync_leave_flow(&self) -> bool {
        self.sync_state()
            .first_pending
            .swap(false, Ordering::SeqCst)
    }

    /// 연결 흐름 ④ 앞: 서버의 지금 값과 이 기기의 값을 견준 수. 서버 행을 받기만 하고 쓰지 않는다.
    pub async fn sync_preview_first(&self) -> Result<FirstSyncView, TalkloftError> {
        let preview = self
            .on_sync(|host| async move { driver(&host)?.preview_first().await.map_err(problem) })
            .await?;
        Ok(first_view(&preview))
    }

    /// 연결 흐름 ④: 첫 동기화(합치기·서버 값으로 바꾸기). 끝나면 첫 동기화 고르기를 그만 기다린다.
    pub async fn sync_first(&self, mode: FirstSyncMode) -> Result<SyncRunView, TalkloftError> {
        let mode = match mode {
            FirstSyncMode::Merge => FirstSync::Merge,
            FirstSyncMode::Replace => FirstSync::Replace,
        };
        let outcome = self
            .on_sync(move |host| async move {
                let outcome = driver(&host)?.first_sync(mode).await.map_err(problem)?;
                after_sync(&host, &outcome);
                Ok(outcome)
            })
            .await?;
        self.sync_state()
            .first_pending
            .store(false, Ordering::SeqCst);
        Ok(run_view(&outcome, self.sync_status()?))
    }

    /// 「지금 동기화」. 연결 흐름 중이면 그것을 합치기로 마친 것과 같다(데스크톱과 같다). 다른 동기화가 도는 중이면 그것이
    /// 끝나기를 기다렸다가 한 번 더 돈다.
    pub async fn sync_now(&self) -> Result<SyncRunView, TalkloftError> {
        let outcome = self
            .on_sync(|host| async move {
                let outcome = driver(&host)?.sync_now().await.map_err(problem)?;
                after_sync(&host, &outcome);
                Ok(outcome)
            })
            .await?;
        self.sync_state()
            .first_pending
            .store(false, Ordering::SeqCst);
        Ok(run_view(&outcome, self.sync_status()?))
    }

    /// Android 가 부르는 때(`trigger`)의 동기화. 서버에 묻지 않았으면 `None` 이다: 연결하지 않음, 첫 동기화 고르기를
    /// 기다림, 다른 동기화가 도는 중(겹쳐 돌지 않는다), 바뀐 5초 뒤인데 올릴 것이 없음, IME 가 떴는데 마지막으로 물은 지
    /// 1분이 안 됨. 받아쓰기는 이것을 기다리지 않는다 — Kotlin 은 백그라운드에서 부른다.
    pub async fn sync_on(
        &self,
        trigger: SyncTrigger,
    ) -> Result<Option<SyncRunView>, TalkloftError> {
        let state = self.sync_state();
        if state.triggered.swap(true, Ordering::SeqCst) {
            return Ok(None);
        }
        let _triggered = Triggered(&state.triggered);
        let first_pending = state.first_pending.load(Ordering::SeqCst);
        let since = state
            .last_attempt
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .map(|t| t.elapsed());
        let (connected, running, pending) = self
            .blocking(|host| {
                let driver = driver(host)?;
                let connected = driver.connected();
                let running = connected && driver.status().map(|s| s.running).unwrap_or(false);
                Ok((connected, running, connected && driver.has_pending()))
            })
            .await?;
        if !should_run(trigger, connected, first_pending, running, pending, since) {
            return Ok(None);
        }
        *state
            .last_attempt
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        let outcome = self
            .on_sync(|host| async move {
                let outcome = driver(&host)?.sync_now().await.map_err(problem)?;
                after_sync(&host, &outcome);
                Ok(outcome)
            })
            .await?;
        Ok(Some(run_view(&outcome, self.sync_status()?)))
    }

    /// 몫 하나를 켜고 끈다(설정 DB 만 쓴다). 켜면 다음 동기화가 그 몫의 서버 값을 처음부터 받는다. 기록 몫은 처음에 꺼져
    /// 있고, 켜는 화면이 대가 문장(D-71 「대가」)을 보인다.
    pub async fn sync_set_scope(
        &self,
        scope: SyncScope,
        enabled: bool,
    ) -> Result<SyncStatusView, TalkloftError> {
        self.blocking(move |host| {
            driver(host)?
                .set_scope(scope.scope(), enabled)
                .map_err(problem)
        })
        .await?;
        self.sync_status()
    }

    /// 연결 흐름 ③·「복구 암호문구 바꾸기」: 동기화 키를 이 암호문구로 감싼 사본을 서버에 둔다. 12자보다 짧으면
    /// `Sync { recovery }`.
    pub async fn sync_set_recovery(
        &self,
        passphrase: Arc<SensitiveText>,
    ) -> Result<(), TalkloftError> {
        let passphrase = SecretString::from(passphrase.expose_ref().to_owned());
        self.on_sync(move |host| async move {
            driver(&host)?
                .set_recovery(&passphrase)
                .await
                .map_err(problem)
        })
        .await
    }

    /// 「새 기기 연결」: 연결 토큰(10분, 한 번)을 받아 연결 코드를 만든다. 코드에는 동기화 키가 들어 있다.
    pub async fn sync_link_code(&self) -> Result<SyncLinkCodeView, TalkloftError> {
        self.on_sync(|host| async move {
            let code = driver(&host)?.link_code().await.map_err(problem)?;
            Ok(SyncLinkCodeView {
                link_code: SensitiveText::wrap(talkloft_core::Sensitive::new(
                    code.text.as_str().to_owned(),
                )),
                expires_at_ms: code.expires_at,
            })
        })
        .await
    }

    /// 기기 목록(서버에 묻는다 — 누를 때만).
    pub async fn sync_devices(&self) -> Result<SyncDevicesView, TalkloftError> {
        let list = self
            .on_sync(|host| async move { driver(&host)?.devices().await.map_err(problem) })
            .await?;
        Ok(SyncDevicesView {
            devices: list
                .devices
                .into_iter()
                .map(|d| SyncDeviceView {
                    device_id: d.device_id,
                    name: d.name,
                    connected_at_ms: d.connected_at,
                    last_seen_at_ms: d.last_seen_at,
                    this_device: d.this_device,
                })
                .collect(),
            revoked_since_key_change: list.revoked_since_key_change,
        })
    }

    /// 기기 하나를 해제한다. 해제는 서버 접근만 끊는다(그 기기의 동기화 키와 로컬 값은 남는다) — 기기 목록이 키 교체를
    /// 권한다(D-79).
    pub async fn sync_revoke(&self, device_id: String) -> Result<(), TalkloftError> {
        self.on_sync(
            move |host| async move { driver(&host)?.revoke(&device_id).await.map_err(problem) },
        )
        .await
    }

    /// 「동기화 키 바꾸기」(D-79). `passphrase` 를 주면 새 키의 복구본을 함께 둔다. 주지 않으면 서버의 옛 복구본이 지워진다.
    pub async fn sync_rotate_key(
        &self,
        passphrase: Option<Arc<SensitiveText>>,
    ) -> Result<SyncRotateView, TalkloftError> {
        let passphrase = passphrase.map(|p| SecretString::from(p.expose_ref().to_owned()));
        let outcome = self
            .on_sync(move |host| async move {
                let outcome = driver(&host)?
                    .rotate_key(passphrase.as_ref())
                    .await
                    .map_err(problem)?;
                if let Ok(sync) = &outcome.sync {
                    after_sync(&host, sync);
                }
                Ok(outcome)
            })
            .await?;
        Ok(SyncRotateView {
            key_version: outcome.key_version,
            recovery_set: outcome.recovery_set,
            sync_problem: outcome.sync.err().map(|e| e.kind),
            status: self.sync_status()?,
        })
    }

    /// 「동기화 키 되찾기」: 복구 암호문구로 서버의 복구본을 열어 동기화 키를 되찾는다(다른 기기가 키를 바꿨거나, 복구
    /// 초대로 붙은 뒤 암호문구가 틀렸을 때). 키가 아예 없던 새 기기(`fresh`)는 첫 동기화 고르기를 기다린다.
    pub async fn sync_recover_key(
        &self,
        passphrase: Arc<SensitiveText>,
    ) -> Result<SyncUnlockView, TalkloftError> {
        let passphrase = SecretString::from(passphrase.expose_ref().to_owned());
        let recovered = self
            .on_sync(move |host| async move {
                driver(&host)?
                    .recover_key(&passphrase)
                    .await
                    .map_err(problem)
            })
            .await?;
        if recovered.fresh {
            self.sync_state()
                .first_pending
                .store(true, Ordering::SeqCst);
        }
        Ok(SyncUnlockView {
            fresh: recovered.fresh,
            status: self.sync_status()?,
        })
    }

    /// 동기화 서버에 릴레이가 있는지 기기 토큰으로 한 번 묻는다(D-91 「앱의 연결」). 쓸 릴레이가 없으면 `None`. 연결 흐름과
    /// 사람이 누른 때에만 부른다(규칙 11). 설정은 쓰지 않는다.
    pub async fn sync_relay_offer(&self) -> Result<Option<SyncRelayOfferView>, TalkloftError> {
        self.on_sync(|host| async move {
            match driver(&host)?.relay_offer().await {
                Ok(offer) => Ok(relay::offer_view(&host.stored_settings()?.set, offer)),
                Err(RelayOfferFailure::NoRelay) => Ok(None),
                Err(RelayOfferFailure::NotConnected) => Err(problem(SyncProblem::NotConnected)),
                Err(RelayOfferFailure::Problem(error)) => Err(problem(error)),
                Err(RelayOfferFailure::Check(error)) => {
                    tracing::warn!(code = error.code(), "relay offer failed");
                    Err(TalkloftError::Network {
                        kind: error.code().to_owned(),
                    })
                }
            }
        })
        .await
    }

    /// 동기화 서버의 릴레이를 쓴다: 기기 토큰을 `relay-<relay_id>` 에 복사하고 `pipeline.relays.<relay_id>` 와
    /// `pipeline.relay` 를 쓴다. `relay_id` 는 쓰는 릴레이, 없으면 `home` 이다. `pipeline.mode` 는 바꾸지 않는다(규칙 6).
    /// 실패해도 동기화 연결은 남는다. 거절은 [`TalkloftCore::connect_relay`] 와 같다.
    pub async fn sync_use_relay(&self, relay_id: String) -> Result<RelayUseView, TalkloftError> {
        self.blocking(move |host| {
            let (server_url, token) = driver(host)?.relay_credentials().map_err(problem)?;
            relay::use_sync_relay(host, &relay_id, &server_url, token)
        })
        .await
    }

    /// 이 기기의 동기화 토큰을 쓰는 릴레이와, 동기화를 끊으면 키를 잃는 제공자.
    pub async fn sync_shared_relays(&self) -> Result<SyncSharedRelays, TalkloftError> {
        self.blocking(|host| {
            host_relay::release_preview(host)
                .map(|preview| SyncSharedRelays {
                    relays: preview.relays,
                    keyless_providers: preview.keyless_providers,
                })
                .map_err(relay::link_error)
        })
        .await
    }

    /// 이 서버의 릴레이를 지금 쓰는 중인가. 네트워크를 쓰지 않는다.
    pub async fn sync_relay_in_use(&self) -> Result<bool, TalkloftError> {
        self.blocking(|host| Ok(driver(host)?.relay_in_use())).await
    }

    /// 「연결 끊기」: 같은 기기 토큰을 쓰는 릴레이를 먼저 끊고(끊고 나면 견줄 토큰이 없다), 서버에 이 기기의 해제를 한 번
    /// 청하고(닿지 않아도 이어 간다), 이 기기의 동기화 상태와 키·토큰을 지운다. 로컬 값은 남는다. 릴레이를 끊지 못하면
    /// `RelayBlocked` 로 동기화를 두고, `force` 면 이어 간다(릴레이 토큰이 남을 수 있다). Kotlin 은 끊은 뒤 주기 작업을 지운다.
    pub async fn sync_disconnect(&self, force: bool) -> Result<SyncDisconnectView, TalkloftError> {
        // 두 단계를 이 코어의 런타임에 띄운 한 작업으로 돌린다. 부른 쪽이 사라져도(화면 회전) 릴레이만 끊기고 동기화가
        // 남지 않는다.
        let done = self
            .on_sync(move |host| async move {
                let blocking_host = Arc::clone(&host);
                let (released, failed) = tokio::task::spawn_blocking(move || {
                    match host_relay::release_synced(&*blocking_host) {
                        Ok(released) => {
                            // 설정을 쓰지 않고 토큰만 지웠으면 구성이 앞 토큰을 쥐고 있다.
                            if released.removed_copies {
                                blocking_host.reload();
                            }
                            (released, None)
                        }
                        Err(failed) => {
                            let cause = match failed.error {
                                RelayLinkError::Secret(_) | RelayLinkError::Restore(_) => {
                                    SyncRelayBlock::Secret
                                }
                                _ => SyncRelayBlock::Settings,
                            };
                            let released = SyncReleased {
                                relays: failed.released,
                                keyless_providers: failed.keyless_providers,
                                ..SyncReleased::default()
                            };
                            (released, Some((cause, relay::link_error(failed.error))))
                        }
                    }
                })
                .await?;
                if let Some((cause, _)) = failed {
                    if !force {
                        return Ok(Err(SyncDisconnectView::RelayBlocked {
                            cause,
                            keyless_providers: released.keyless_providers,
                        }));
                    }
                    tracing::warn!("sync disconnect goes on with a relay token left");
                }
                let SyncReleased {
                    relays,
                    keyless_providers,
                    ..
                } = released;
                match driver(&host)?.disconnect().await.map_err(problem) {
                    Ok(revoked) => Ok(Ok((revoked, keyless_providers))),
                    Err(TalkloftError::Sync { code })
                        if !relays.is_empty() || !keyless_providers.is_empty() =>
                    {
                        Ok(Err(SyncDisconnectView::SyncFailed {
                            code,
                            relays,
                            keyless_providers,
                        }))
                    }
                    Err(error) => Err(error),
                }
            })
            .await?;
        let (revoked, keyless_providers) = match done {
            Ok(done) => done,
            Err(view) => return Ok(view),
        };
        self.sync_state()
            .first_pending
            .store(false, Ordering::SeqCst);
        Ok(SyncDisconnectView::Disconnected {
            revoked,
            keyless_providers,
        })
    }
}

impl TalkloftCore {
    /// 동기화 진입점의 비동기 일을 이 코어의 런타임에서 돌린다(reqwest·보안 저장소 콜백이 그 위에서 돈다).
    async fn on_sync<T, F, Fut>(&self, work: F) -> Result<T, TalkloftError>
    where
        T: Send + 'static,
        F: FnOnce(Arc<Host>) -> Fut,
        Fut: Future<Output = Result<T, TalkloftError>> + Send + 'static,
    {
        let future = work(self.host_arc());
        self.runtime_handle().spawn(future).await?
    }
}
