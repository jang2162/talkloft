//! 설정 창 「동기화」 화면(D-71 「데스크톱에서 보이는 것」)과 언제 돌릴지(D-71 「언제 도는가」)의 앱 몫.
//!
//! 동기화 자체(검증·보류·변경 기록 `sync`, 키·토큰 읽기)는 host 의 [`SyncDriver`]가 하고, 여기는 그것을 화면 값으로 바꾸고
//! 타이머([`talkloft_runtime::sync_schedule`])를 돌린다. 연결 코드와 QR 에는 동기화 키가 들어 있어 로그에 남기지 않고,
//! 화면에 보일 때만 만든다.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use specta::Type;
use talkloft_runtime::sync::{
    FirstSync, FirstSyncCounts, FirstSyncPreview, HoldReason, LINK_CODE_SCHEME, Scope, SyncDriver,
    SyncOutcome, SyncProblem, SyncStatus,
};
use talkloft_runtime::sync_schedule::SyncTrigger;
use tauri::State;
use tauri_specta::Event;

use crate::commands::{CommandError, CommandResult as Result, blocking, services};
use crate::relay::{
    self, AppSettings, RelayConnected, SharedRelaysView, SyncDisconnectView, SyncRelayOfferView,
};
use crate::shell::{Services, Shell, lock};

// ---- 화면 값 ----

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct SyncView {
    /// 연결하지 않았으면 `None`(「서버에 연결」 카드).
    pub connection: Option<SyncConnectionView>,
    /// 마지막으로 서버에서 받은 때(유닉스 밀리초).
    pub last_synced_at: Option<f64>,
    /// 올리지 못한 변경 수.
    pub pending: u32,
    pub scopes: Vec<SyncScopeView>,
    /// 이번 실행의 마지막 동기화 오류. 이어지는 동안 `since` 는 처음 난 때다.
    pub last_error: Option<SyncErrorView>,
    /// 이 기기의 올리지 못한 변경이 다른 기기의 더 나중 값에 진 수(이번 실행, 몫마다).
    pub overwritten: Vec<SyncScopeCount>,
    pub running: bool,
    /// 홈·트레이 할 일로 보이는 오류다.
    pub needs_attention: bool,
    /// 이 기기의 동기화 키 판. 연결했는데 키가 없으면 `None`.
    pub key_version: Option<u32>,
    /// 연결했는데 동기화 키가 없다(복구 초대로 붙은 뒤 암호문구를 맞히지 못함). 「키 되찾기」 카드를 보인다.
    pub needs_key: bool,
    /// 이 기기가 바꾼 키의 교체가 아직 끝나지 않았다(다음 동기화가 이어 한다).
    pub rotating: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SyncConnectionView {
    pub server_url: String,
    pub device_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SyncScope {
    Profiles,
    Dictionary,
    Prompts,
    /// 받아쓰기 기록·수정 로그(D-71 작업 D). 처음에 꺼져 있다.
    History,
}

impl SyncScope {
    fn of(name: &str) -> Option<Self> {
        match Scope::from_name(name)? {
            Scope::Profiles => Some(Self::Profiles),
            Scope::Dictionary => Some(Self::Dictionary),
            Scope::Prompts => Some(Self::Prompts),
            Scope::History => Some(Self::History),
        }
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SyncScopeView {
    pub scope: SyncScope,
    pub enabled: bool,
    pub held: Option<HeldView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SyncScopeCount {
    pub scope: SyncScope,
    pub count: u32,
}

/// 보류 사유(sync.md 「보류」). `rejected` 의 `messages` 는 이 기기 검증의 진단 줄(몫·키 경로와 사유, 값은 없음)이고,
/// `missing_language_packs` 는 받은 값이 고른, 이 기기에 없는 언어 팩 `id` 다(D-76 작업 F, 팩 본문은 없음).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HeldView {
    NewerSchema {
        found: u32,
        supported: u32,
    },
    KeyVersion,
    Unreadable,
    Rejected {
        messages: Vec<String>,
        missing_language_packs: Vec<String>,
    },
}

impl From<&HoldReason> for HeldView {
    fn from(reason: &HoldReason) -> Self {
        match reason {
            HoldReason::NewerSchema { found, supported } => Self::NewerSchema {
                found: *found,
                supported: *supported,
            },
            HoldReason::KeyVersion { .. } => Self::KeyVersion,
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

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct SyncErrorView {
    /// [`SyncProblem::kind`]: 화면이 문구를 고른다.
    pub problem: String,
    pub since: f64,
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

pub fn view_of(status: &SyncStatus) -> SyncView {
    SyncView {
        connection: status.connection.as_ref().map(|c| SyncConnectionView {
            server_url: c.server_url.clone(),
            device_id: c.device_id.clone(),
        }),
        last_synced_at: status.last_synced_at.map(|t| t as f64),
        pending: count(status.pending),
        scopes: status
            .scopes
            .iter()
            .filter_map(|s| {
                Some(SyncScopeView {
                    scope: SyncScope::of(&s.scope)?,
                    enabled: s.enabled,
                    held: s.held.as_ref().map(HeldView::from),
                })
            })
            .collect(),
        last_error: status.last_error.as_ref().map(|e| SyncErrorView {
            problem: e.kind.clone(),
            since: e.since as f64,
        }),
        overwritten: scope_counts(status.overwritten.iter()),
        running: status.running,
        needs_attention: status.needs_attention,
        key_version: status.key_version,
        // 이번 실행에서 아직 키를 보지 않았으면(앱 시작 직후) 「아니다」로 보인다 — 곧 도는 동기화가 채운다.
        needs_key: status.needs_key.unwrap_or(false),
        rotating: status.rotating.unwrap_or(false),
    }
}

fn scope_counts<'a>(counts: impl Iterator<Item = (&'a String, &'a usize)>) -> Vec<SyncScopeCount> {
    counts
        .filter(|(_, n)| **n > 0)
        .filter_map(|(name, n)| {
            Some(SyncScopeCount {
                scope: SyncScope::of(name)?,
                count: count(*n),
            })
        })
        .collect()
}

/// 「지금 동기화」 한 번의 결과와 그 뒤 상태.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct SyncRunView {
    pub applied: Vec<SyncScopeCount>,
    pub overwritten: Vec<SyncScopeCount>,
    pub held: Vec<SyncScope>,
    pub rewound: bool,
    pub gave_up: bool,
    pub status: SyncView,
}

fn run_view(outcome: &SyncOutcome, status: SyncView) -> SyncRunView {
    SyncRunView {
        applied: scope_counts(outcome.applied.iter()),
        overwritten: scope_counts(outcome.overwritten.iter()),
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

/// 첫 동기화 고르기(연결 흐름 ④ 앞)의 수.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct FirstSyncView {
    /// 서버에 이미 있는 항목 수. 0 이면 고를 것이 없다(첫 기기) — 화면은 합치기로 바로 간다.
    pub server_rows: u32,
    pub merge: Vec<FirstSyncScopeView>,
    pub replace: Vec<FirstSyncScopeView>,
    /// 합치면 이 기기에서 먼저 고른 받아쓰기 언어가 서버의 판 올림 `hide` 를 이긴다(화면이 합치기 아래에 알린다).
    pub language_hide_at_risk: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct FirstSyncScopeView {
    pub scope: SyncScope,
    pub from_server: u32,
    pub kept_local: u32,
    pub removed_local: u32,
}

fn first_view(preview: &FirstSyncPreview) -> FirstSyncView {
    let scopes = |map: &std::collections::BTreeMap<Scope, FirstSyncCounts>| {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FirstSyncMode {
    Merge,
    Replace,
}

/// 「새 기기 연결」: 연결 코드 글자와 같은 내용의 QR. 이 창에만 보이고 로그·설정 DB 에 남지 않는다.
#[derive(Clone, PartialEq, Serialize, Type)]
pub struct LinkCodeView {
    pub text: String,
    /// QR 모듈 수(한 변). 화면은 `0 0 size size` 상자에 `path` 를 그린다.
    pub size: u32,
    /// 어두운 모듈 하나마다 `M x y h1v1h-1z` 인 SVG 경로.
    pub path: String,
    pub expires_at: f64,
}

impl std::fmt::Debug for LinkCodeView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkCodeView")
            .field("size", &self.size)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

/// QR 의 어두운 모듈을 SVG 경로 하나로. 오류 정정은 중간(M) — 화면에서 읽는 것이라 인쇄 손상은 없고, 키·주소가 길어
/// 높은 단계는 모듈만 늘린다.
pub fn qr_path(text: &str) -> Option<(u32, String)> {
    let qr = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium).ok()?;
    let size = qr.size();
    let mut path = String::new();
    for y in 0..size {
        for x in 0..size {
            if qr.get_module(x, y) {
                path.push_str(&format!("M{x} {y}h1v1h-1z"));
            }
        }
    }
    Some((u32::try_from(size).ok()?, path))
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct SyncDeviceView {
    pub device_id: String,
    pub name: String,
    pub connected_at: f64,
    pub last_seen_at: f64,
    pub this_device: bool,
}

/// 기기 목록과 「해제 뒤 키 교체」 권고(D-79).
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct SyncDevicesView {
    pub devices: Vec<SyncDeviceView>,
    /// 마지막 키 교체 뒤 해제한 기기 수. 0 보다 크면 화면이 키 교체를 권한다.
    pub revoked_since_key_change: u32,
}

/// 키 교체 결과.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct SyncRotateView {
    pub key_version: u32,
    /// 새 키를 감싼 복구본을 두었다. 아니면 서버의 옛 복구본이 지워졌다.
    pub recovery_set: bool,
    /// 교체 뒤 한 번의 동기화가 실패했으면 그 오류 종류(교체는 끝났고 다음 동기화가 이어 한다).
    pub sync_problem: Option<String>,
    pub status: SyncView,
}

/// 동기화 상태가 바뀌었다(한 번 돌았다, 연결했다·끊었다). 「동기화」 화면과 홈이 상태를 다시 읽는다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, Event)]
pub struct SyncChanged;

// ---- 앱 쪽 구동 ----

fn driver(services: &Services) -> Result<&SyncDriver> {
    services.runtime.host().sync().ok_or(CommandError::Internal)
}

pub(crate) fn problem(problem: SyncProblem) -> CommandError {
    tracing::warn!(kind = problem.kind(), "sync command failed");
    CommandError::Sync {
        problem: problem.kind().to_owned(),
    }
}

/// 타이머의 때에 서버에 물을지. 연결하지 않았거나, 연결 흐름 ④(첫 동기화 고르기)를 기다리거나, 바뀐 5초 뒤인데 올릴
/// 것이 없으면 묻지 않는다.
pub(crate) fn should_run(
    trigger: SyncTrigger,
    connected: bool,
    pending: bool,
    first_pending: bool,
) -> bool {
    connected && !first_pending && (trigger != SyncTrigger::Changed || pending)
}

impl Services {
    /// 타이머의 때마다 부른다(앱 시작, 설정 창 열기, 설정 바뀐 5초 뒤, 15분마다). 연결하지 않았으면 서버에 아무것도
    /// 보내지 않는다. 바뀐 5초 뒤에는 올릴 것이 없으면 묻지 않는다.
    pub async fn run_sync(self: &Arc<Self>, trigger: SyncTrigger) -> Option<SyncOutcome> {
        let this = Arc::clone(self);
        let (connected, pending) = blocking(move || {
            let driver = this.runtime.host().sync()?;
            Some((driver.connected(), driver.has_pending()))
        })
        .await
        .ok()
        .flatten()?;
        let first_pending = self.sync_first_pending.load(Ordering::SeqCst);
        if !should_run(trigger, connected, pending, first_pending) {
            return None;
        }
        let outcome = driver(self).ok()?.sync_now().await;
        self.after_sync(outcome.as_ref().ok()).await;
        outcome.ok()
    }

    /// 한 번 돈 뒤: 값이 바뀌었으면 실행 중 설정을 바로 바꾸고(감시 2초를 기다리지 않는다), 할 일을 새로 셈하고, 화면에
    /// 알린다.
    async fn after_sync(self: &Arc<Self>, outcome: Option<&SyncOutcome>) {
        let changed = outcome.is_some_and(SyncOutcome::changed_settings);
        let this = Arc::clone(self);
        let _ = blocking(move || {
            if changed {
                this.poll_settings();
            }
            this.refresh_sync_trouble();
        })
        .await;
        let _ = SyncChanged.emit(&self.app);
    }

    /// 홈·트레이의 동기화 할 일(오류가 이어질 때만, D-71)을 지금 상태로 다시 정한다.
    pub fn refresh_sync_trouble(&self) {
        let trouble = self
            .runtime
            .host()
            .sync()
            .and_then(|d| d.status().ok())
            .filter(|s| s.needs_attention)
            .and_then(|s| s.last_error.map(|e| e.kind));
        let changed = {
            let mut slot = lock(&self.sync_trouble);
            let changed = *slot != trouble;
            *slot = trouble;
            changed
        };
        if changed {
            self.refresh_readiness();
        }
    }
}

// ---- 명령 ----

/// 지금 상태. 설정 DB 만 읽고 서버에 묻지 않는다.
#[tauri::command]
#[specta::specta]
pub async fn sync_status(shell: State<'_, Shell>) -> Result<SyncView> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || Ok(view_of(&driver(&services)?.status().map_err(problem)?))).await?
}

/// 「지금 동기화」.
#[tauri::command]
#[specta::specta]
pub async fn sync_now(shell: State<'_, Shell>) -> Result<SyncRunView> {
    let services = Arc::clone(services(&shell)?);
    let outcome = driver(&services)?.sync_now().await;
    if outcome.is_ok() {
        // 「지금 동기화」는 합치기로 돈 첫 동기화다. 연결 흐름을 기다리던 타이머를 다시 켠다.
        services.sync_first_pending.store(false, Ordering::SeqCst);
    }
    services.after_sync(outcome.as_ref().ok()).await;
    let outcome = outcome.map_err(problem)?;
    let status = driver(&services)?.status().map_err(problem)?;
    Ok(run_view(&outcome, view_of(&status)))
}

/// 연결 흐름 ①: 초대 링크(`<서버 주소>/invite/<코드>`) 또는 다른 기기의 연결 코드(`talkloft-sync:…`)로 붙는다.
/// 첫 동기화는 하지 않는다 — 화면이 몫과 복구 암호문구를 고른 뒤 [`sync_first`] 를 부른다.
#[tauri::command]
#[specta::specta]
pub async fn sync_connect(shell: State<'_, Shell>, input: String) -> Result<SyncView> {
    let services = Arc::clone(services(&shell)?);
    let driver = driver(&services)?;
    let trimmed = input.trim();
    let connected = if trimmed.starts_with(&format!("{LINK_CODE_SCHEME}:")) {
        driver.connect_code(trimmed).await
    } else {
        driver.connect_invite(trimmed).await
    };
    connected.map_err(problem)?;
    services.sync_first_pending.store(true, Ordering::SeqCst);
    let _ = SyncChanged.emit(&services.app);
    Ok(view_of(&driver.status().map_err(problem)?))
}

/// 연결 흐름을 끝내지 않고 떠났다(화면을 옮김, 창을 닫음). 타이머를 다시 켜고 곧 한 번 돈다 — 기본(합치기)이다.
#[tauri::command]
#[specta::specta]
pub async fn sync_leave_flow(shell: State<'_, Shell>) -> Result<()> {
    let services = Arc::clone(services(&shell)?);
    if services.sync_first_pending.swap(false, Ordering::SeqCst) {
        services.request_sync();
    }
    Ok(())
}

/// 연결 흐름 ④ 앞: 서버의 지금 값과 이 기기의 값을 견준 수.
#[tauri::command]
#[specta::specta]
pub async fn sync_preview_first(shell: State<'_, Shell>) -> Result<FirstSyncView> {
    let services = Arc::clone(services(&shell)?);
    let preview = driver(&services)?.preview_first().await.map_err(problem)?;
    Ok(first_view(&preview))
}

/// 연결 흐름 ④: 첫 동기화(합치기·서버 값으로 바꾸기).
#[tauri::command]
#[specta::specta]
pub async fn sync_first(shell: State<'_, Shell>, mode: FirstSyncMode) -> Result<SyncRunView> {
    let services = Arc::clone(services(&shell)?);
    let mode = match mode {
        FirstSyncMode::Merge => FirstSync::Merge,
        FirstSyncMode::Replace => FirstSync::Replace,
    };
    let outcome = driver(&services)?.first_sync(mode).await;
    if outcome.is_ok() {
        services.sync_first_pending.store(false, Ordering::SeqCst);
    }
    services.after_sync(outcome.as_ref().ok()).await;
    let outcome = outcome.map_err(problem)?;
    let status = driver(&services)?.status().map_err(problem)?;
    Ok(run_view(&outcome, view_of(&status)))
}

/// 몫 하나를 켜고 끈다. 켜면 다음 동기화가 그 몫의 서버 값을 처음부터 받는다.
#[tauri::command]
#[specta::specta]
pub async fn sync_set_scope(
    shell: State<'_, Shell>,
    scope: SyncScope,
    enabled: bool,
) -> Result<SyncView> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let driver = driver(&services)?;
        driver.set_scope(scope.scope(), enabled).map_err(problem)?;
        services.request_sync();
        Ok(view_of(&driver.status().map_err(problem)?))
    })
    .await?
}

/// 연결 흐름 ③·복구 암호문구 바꾸기. 암호문구는 받자마자 감싸고 로그에 넣지 않는다.
#[tauri::command]
#[specta::specta]
pub async fn sync_set_recovery(shell: State<'_, Shell>, passphrase: String) -> Result<()> {
    let services = Arc::clone(services(&shell)?);
    let passphrase = SecretString::from(passphrase);
    driver(&services)?
        .set_recovery(&passphrase)
        .await
        .map_err(problem)
}

/// 「새 기기 연결」: 연결 토큰(10분, 한 번)을 받아 연결 코드와 QR 을 만든다.
#[tauri::command]
#[specta::specta]
pub async fn sync_link_code(shell: State<'_, Shell>) -> Result<LinkCodeView> {
    let services = Arc::clone(services(&shell)?);
    let code = driver(&services)?.link_code().await.map_err(problem)?;
    let (size, path) = qr_path(&code.text).ok_or(CommandError::Internal)?;
    Ok(LinkCodeView {
        text: code.text.to_string(),
        size,
        path,
        expires_at: code.expires_at as f64,
    })
}

/// 연결 코드를 클립보드에 두는 시간. 지나서도 클립보드가 그 코드면 지운다(동기화 키가 들어 있다).
pub const LINK_CODE_CLIPBOARD_SECS: u64 = 60;

/// 「복사」: 연결 코드를 기록 제외 표시와 함께 클립보드에 올리고, [`LINK_CODE_CLIPBOARD_SECS`] 뒤 그사이 아무것도
/// 복사되지 않았으면 지운다. 다른 것을 복사했으면 건드리지 않는다(붙여넣기 복원과 같은 규칙, 같은 거래 잠금).
#[tauri::command]
#[specta::specta]
pub async fn sync_copy_link_code(shell: State<'_, Shell>, text: String) -> Result<()> {
    if !text.starts_with(&format!("{LINK_CODE_SCHEME}:")) {
        return Err(CommandError::Internal);
    }
    let services = Arc::clone(services(&shell)?);
    let output = Arc::clone(&services.output);
    let mark = blocking(move || output.copy_secret(&text))
        .await?
        .map_err(|error| CommandError::Clipboard.logged(error))?;
    let output = Arc::clone(&services.output);
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(LINK_CODE_CLIPBOARD_SECS)).await;
        match blocking(move || output.clear_secret(mark)).await {
            Ok(Ok(cleared)) => tracing::info!(cleared, "sync link code clipboard check"),
            Ok(Err(error)) => {
                tracing::warn!(%error, "sync link code not cleared from the clipboard")
            }
            Err(_) => {}
        }
    });
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn sync_devices(shell: State<'_, Shell>) -> Result<SyncDevicesView> {
    let services = Arc::clone(services(&shell)?);
    let list = driver(&services)?.devices().await.map_err(problem)?;
    Ok(SyncDevicesView {
        devices: list
            .devices
            .into_iter()
            .map(|d| SyncDeviceView {
                device_id: d.device_id,
                name: d.name,
                connected_at: d.connected_at as f64,
                last_seen_at: d.last_seen_at as f64,
                this_device: d.this_device,
            })
            .collect(),
        revoked_since_key_change: list.revoked_since_key_change,
    })
}

/// 「동기화 키 바꾸기」(D-79): 새 키로 서버의 봉투를 모두 다시 봉한다. 다른 기기는 새 연결 코드로 다시 연결하거나
/// 복구 암호문구로 새 키를 되찾는다. `passphrase` 를 주면 새 키의 복구본을 함께 둔다(받자마자 감싸고 로그에 넣지 않는다).
#[tauri::command]
#[specta::specta]
pub async fn sync_rotate_key(
    shell: State<'_, Shell>,
    passphrase: Option<String>,
) -> Result<SyncRotateView> {
    let services = Arc::clone(services(&shell)?);
    let passphrase = passphrase.map(SecretString::from);
    let outcome = driver(&services)?
        .rotate_key(passphrase.as_ref())
        .await
        .map_err(problem)?;
    services.after_sync(outcome.sync.as_ref().ok()).await;
    let status = driver(&services)?.status().map_err(problem)?;
    Ok(SyncRotateView {
        key_version: outcome.key_version,
        recovery_set: outcome.recovery_set,
        sync_problem: outcome.sync.err().map(|e| e.kind),
        status: view_of(&status),
    })
}

/// 「키 되찾기」의 결과.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct SyncUnlockView {
    /// 이 기기에 키가 아예 없었다(복구 초대로 붙은 뒤 암호문구가 틀렸던 새 기기). 화면은 몫 고르기와 첫 동기화(④)로 간다.
    pub fresh: bool,
    pub status: SyncView,
}

/// 「키 되찾기」: 복구 암호문구로 서버의 복구본을 열어 동기화 키를 되찾는다(다른 기기가 키를 바꿨거나, 복구 초대로
/// 붙은 뒤 암호문구가 틀렸을 때). 키가 아예 없던 새 기기면 연결 코드로 붙을 때처럼 ④를 기다린다(타이머를 멈추고 바로
/// 돌지 않는다). 옛 키만 있던 기기는 곧 한 번 동기화한다(합치기).
#[tauri::command]
#[specta::specta]
pub async fn sync_recover_key(
    shell: State<'_, Shell>,
    passphrase: String,
) -> Result<SyncUnlockView> {
    let services = Arc::clone(services(&shell)?);
    let passphrase = SecretString::from(passphrase);
    let driver = driver(&services)?;
    let recovered = driver.recover_key(&passphrase).await.map_err(problem)?;
    if recovered.fresh {
        services.sync_first_pending.store(true, Ordering::SeqCst);
    } else {
        services.request_sync();
    }
    let _ = SyncChanged.emit(&services.app);
    Ok(SyncUnlockView {
        fresh: recovered.fresh,
        status: view_of(&driver.status().map_err(problem)?),
    })
}

/// 복구 초대(`<서버 주소>/recover/<코드>`)와 복구 암호문구로 기존 계정에 붙는다(모든 기기를 잃었을 때). 붙은 뒤 암호문구가
/// 틀리면 `wrong_passphrase` 이고 이 기기는 키 없이 연결된 채로 남는다 — 화면은 「키 되찾기」 카드로 다시 넣게 한다.
/// 되찾으면 연결 코드로 붙을 때처럼 몫 고르기와 첫 동기화(④)로 간다.
#[tauri::command]
#[specta::specta]
pub async fn sync_connect_recovery(
    shell: State<'_, Shell>,
    link: String,
    passphrase: String,
) -> Result<SyncView> {
    let services = Arc::clone(services(&shell)?);
    let passphrase = SecretString::from(passphrase);
    let driver = driver(&services)?;
    let result = driver.connect_recovery(link.trim(), &passphrase).await;
    let _ = SyncChanged.emit(&services.app);
    result.map_err(problem)?;
    services.sync_first_pending.store(true, Ordering::SeqCst);
    Ok(view_of(&driver.status().map_err(problem)?))
}

/// 기기 하나를 해제한다. 해제는 서버 접근만 끊는다(그 기기의 동기화 키와 로컬 값은 남는다) — 기기 목록이 키 교체를
/// 권한다(D-79).
#[tauri::command]
#[specta::specta]
pub async fn sync_revoke(shell: State<'_, Shell>, device_id: String) -> Result<()> {
    let services = Arc::clone(services(&shell)?);
    driver(&services)?.revoke(&device_id).await.map_err(problem)
}

/// 이 서버의 릴레이를 지금 쓰는 중인가. 「릴레이」 화면이 「동기화 서버의 릴레이 쓰기」를 숨길지 정한다. 네트워크를 쓰지 않는다.
#[tauri::command]
#[specta::specta]
pub async fn sync_relay_in_use(shell: State<'_, Shell>) -> Result<bool> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || Ok(driver(&services)?.relay_in_use())).await?
}

/// 동기화 서버에 릴레이가 있는지 한 번 묻는다. 화면은 연결 흐름과 사람이 누른 때에만 부른다(규칙 11).
#[tauri::command]
#[specta::specta]
pub async fn sync_relay_offer(shell: State<'_, Shell>) -> Result<SyncRelayOfferView> {
    let services = Arc::clone(services(&shell)?);
    let offer = driver(&services)?.relay_offer().await;
    blocking(move || {
        let loaded = services
            .runtime
            .stored_settings()
            .map_err(CommandError::of_settings_read)?;
        Ok(relay::offer_view(&loaded.set, offer))
    })
    .await?
}

/// 「이 서버의 릴레이도 쓰기」: 기기 토큰을 릴레이 토큰으로 복사해 잇는다. `pipeline.mode` 는 바꾸지 않는다(규칙 6).
#[tauri::command]
#[specta::specta]
pub async fn sync_use_relay(shell: State<'_, Shell>) -> Result<RelayConnected> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let (server_url, token) = driver(&services)?.relay_credentials().map_err(problem)?;
        let used = relay::use_sync_relay(&AppSettings(&services), &server_url, token)?;
        relay::finish_connect(&services, used.result, used.replaced_other)
    })
    .await?
}

/// 동기화를 끊으면 함께 끊기는 릴레이와 키를 잃는 제공자. 서버에 묻지 않는다.
#[tauri::command]
#[specta::specta]
pub async fn sync_shared_relays(shell: State<'_, Shell>) -> Result<SharedRelaysView> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || relay::shared_relays(&AppSettings(&services))).await?
}

/// 「연결 끊기」: 같은 기기 토큰을 쓰는 릴레이를 먼저 끊고, 이 기기의 동기화 상태와 키를 지운다(로컬 값은 남는다).
#[tauri::command]
#[specta::specta]
pub async fn sync_disconnect(shell: State<'_, Shell>, force: bool) -> Result<SyncDisconnectView> {
    let services = Arc::clone(services(&shell)?);
    let release = {
        let services = Arc::clone(&services);
        async move {
            blocking(move || {
                let released = relay::release_synced_relays(&AppSettings(&services));
                if relay::release_changed_keys(&released) {
                    services.reload_keys();
                }
                released
            })
            .await
        }
    };
    let disconnect = async {
        let revoked = driver(&services)?.disconnect().await.map_err(problem)?;
        services.sync_first_pending.store(false, Ordering::SeqCst);
        services.after_sync(None).await;
        Ok(revoked)
    };
    relay::disconnect_releasing_relays(force, release, disconnect).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_timer_waits_for_the_first_sync_choice_and_skips_empty_changes() {
        for trigger in [
            SyncTrigger::Now,
            SyncTrigger::Changed,
            SyncTrigger::Periodic,
        ] {
            assert!(
                !should_run(trigger, false, true, false),
                "not connected: {trigger:?}"
            );
            assert!(
                !should_run(trigger, true, true, true),
                "waiting for step 4: {trigger:?}"
            );
            assert!(should_run(trigger, true, true, false), "{trigger:?}");
        }
        assert!(!should_run(SyncTrigger::Changed, true, false, false));
        assert!(should_run(SyncTrigger::Periodic, true, false, false));
        assert!(should_run(SyncTrigger::Now, true, false, false));
    }

    #[test]
    fn qr_path_draws_one_square_per_dark_module() {
        let (size, path) =
            qr_path("talkloft-sync:1?server=https%3A%2F%2Fa&token=t&key=1.AAAA").unwrap();
        assert!(
            size >= 21 && (size - 17) % 4 == 0,
            "QR sizes are 17 + 4n: {size}"
        );
        let squares = path.matches('M').count();
        assert!(squares > 0 && squares < (size * size) as usize);
        assert!(
            path.starts_with("M0 0h1v1h-1z"),
            "finder pattern corner: {path:.40}"
        );
    }

    #[test]
    fn hold_reasons_become_screen_values_without_losing_the_messages() {
        let view = HeldView::from(&HoldReason::Rejected {
            message: "profiles.yaml: profiles[0].stt.remote: 없는 제공자\n두 번째 줄".into(),
            missing_language_packs: vec!["ja".into()],
        });
        assert_eq!(
            view,
            HeldView::Rejected {
                messages: vec![
                    "profiles.yaml: profiles[0].stt.remote: 없는 제공자".into(),
                    "두 번째 줄".into()
                ],
                missing_language_packs: vec!["ja".into()],
            }
        );
        // 없는 팩뿐이면 진단 줄은 비어 화면이 팩 문구만 보인다.
        assert_eq!(
            HeldView::from(&HoldReason::Rejected {
                message: String::new(),
                missing_language_packs: vec!["ja".into()],
            }),
            HeldView::Rejected {
                messages: vec![],
                missing_language_packs: vec!["ja".into()],
            }
        );
        assert_eq!(
            HeldView::from(&HoldReason::KeyVersion { found: 2, have: 1 }),
            HeldView::KeyVersion
        );
    }

    #[test]
    fn link_code_view_debug_hides_the_code() {
        let view = LinkCodeView {
            text: "talkloft-sync:1?key=SECRET".into(),
            size: 21,
            path: "M0 0h1v1h-1z".into(),
            expires_at: 0.0,
        };
        assert!(!format!("{view:?}").contains("SECRET"));
    }
}
