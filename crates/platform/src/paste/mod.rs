// Copied from Handy (https://github.com/cjpais/Handy, MIT, Copyright (c) 2025 CJ Pais).
// Origin, commit and talkloft changes: crates/platform/UPSTREAM.md.
//! Receipt-sequenced clipboard paste (D-11, docs/guides/design/text-insertion.md).
//!
//! The legacy clipboard paste restores the
//! previous clipboard after a fixed delay. The paste keystroke is only
//! *enqueued* at that point — the target application reads the clipboard
//! whenever its event loop gets to it, so any fixed delay can lose the race
//! and the user gets their old clipboard pasted back (#502).
//!
//! This module instead publishes the transcript as a *lazy promise* and waits
//! for the operating system to tell us that a consumer actually read the
//! clipboard — a "receipt" — before restoring:
//!
//! - Windows: delayed rendering (`SetClipboardData(CF_UNICODETEXT, NULL)`),
//!   the owner window receives `WM_RENDERFORMAT` on read.
//! - macOS: `declareTypes:owner:` with an owner object, the pasteboard calls
//!   `pasteboard:provideDataForType:` on read.
//!
//! Two rules make the receipt trustworthy:
//!
//! 1. Only receipts observed *after* the paste chord was injected count. A
//!    read before that is an eager third party (clipboard manager, antivirus)
//!    reacting to the clipboard change itself.
//! 2. Restoration only happens while we still own the clipboard
//!    (sequence number / changeCount unchanged, no ownership-lost event). If
//!    the user copied something else in the meantime, their action wins.
//!
//! The restore is additionally gated on a short quiet period after the *last*
//! receipt, because some applications read the clipboard several times per
//! paste (Chromium probes, then reads). A bounded timeout caps how long the
//! transcript may occupy the clipboard; the failure mode is always "the
//! transcript stays on the clipboard a bit longer", never "stale content gets
//! pasted".
//!
//! talkloft: `restore: fixed_delay` (profile `output.restore`) publishes the text eagerly instead
//! of as a promise and restores after [`FIXED_RESTORE_DELAY`], for targets that mishandle
//! promised data. Nothing in this module logs the text or clipboard contents (logging.md).
//!
//! talkloft: transactions are serialized ([`TxGate`]). A paste waits until the previous one has
//! settled (receipt, Enter, guarded restore) before snapshotting, so a quick second dictation
//! never saves the first transcript as "the user's clipboard". Upstream settles the previous
//! transaction early instead (`flush_pending`), which restores before the first target has read;
//! that path now only runs if a settlement went missing. Inside the transaction a [`PasteGuard`]
//! is asked twice: before touching the clipboard (cancelled while waiting?) and right before the
//! chord (is the starting app still in front? rule 7).

// The shared transaction state is compiled on all platforms (for the unit
// tests), but only the macOS/Windows platform modules consume all of it.
#![cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use enigo::Enigo;
use talkloft_config::profiles::{Output, Restore};
use talkloft_config::Platform;

use crate::insert::ClipboardOnlyReason;
use crate::main_thread::MainThread;

pub mod chord;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(target_os = "windows")]
use windows as platform;

pub use chord::{ChordError, PasteChord};

/// How long after the *last* observed read the transcript stays on the
/// clipboard before restoring. Covers applications that read the clipboard
/// several times per paste (e.g. Chromium probe-then-read).
pub(crate) const QUIET_PERIOD: Duration = Duration::from_millis(200);

/// Upper bound on how long the transcript may occupy the clipboard before we
/// restore regardless of receipts. Long enough that a realistically loaded
/// target always gets to read first; short enough that a lost keystroke does
/// not strand the transcript on the clipboard for long.
pub(crate) const RESTORE_TIMEOUT: Duration = Duration::from_secs(8);

/// When the chord could not be injected at all, no legitimate receipt can
/// arrive, so restore quickly instead of waiting out the full timeout.
pub(crate) const FAILED_INJECTION_TIMEOUT: Duration = Duration::from_millis(500);

/// talkloft: `restore: fixed_delay` restores this long after publishing. The design leaves the
/// value open; Handy's legacy path waits 60ms, which is exactly the race receipts fix, so this
/// errs long — a slow target pasting stale content is worse than the text lingering.
pub const FIXED_RESTORE_DELAY: Duration = Duration::from_secs(1);

/// talkloft: how long [`PasteInFlight::wait`] waits for the settlement. The waiter decides within
/// [`RESTORE_TIMEOUT`] of publishing (receipts that keep coming do not extend it), a quiet period
/// covers the last read, and the margin covers handing the Enter and restore to the main thread.
/// Past this the settlement was lost and the paste is reported unconfirmed.
pub const SETTLE_WAIT_LIMIT: Duration = RESTORE_TIMEOUT
    .saturating_add(QUIET_PERIOD)
    .saturating_add(Duration::from_secs(2));

/// talkloft: how long a paste waits for the previous transaction to settle. A transaction settles
/// within [`RESTORE_TIMEOUT`] plus a quiet period; past this the settlement was lost (main thread
/// gone, a panic) and waiting longer would only strand the text, so the paste goes ahead and the
/// upstream `flush_pending` settles the stale one.
pub(crate) const GATE_WAIT_LIMIT: Duration = Duration::from_secs(10);

/// talkloft: while waiting for the gate, how often the waiter checks whether it was cancelled.
const CANCEL_POLL: Duration = Duration::from_millis(50);

/// talkloft: one paste transaction at a time, from taking the gate until the transaction settles.
/// The permit travels with the settlement report ([`Reporter`]), so it is released exactly when
/// the guarded restore has run (or the transaction is dropped), not when the caller stops waiting.
#[derive(Debug, Default)]
pub(crate) struct TxGate {
    /// The permit currently holding the gate.
    holder: Mutex<Option<u64>>,
    freed: Condvar,
    next: std::sync::atomic::AtomicU64,
}

#[derive(Debug)]
pub(crate) struct TxPermit {
    gate: Arc<TxGate>,
    id: u64,
}

impl TxGate {
    /// The gate every [`Paster`] shares: the clipboard is one per process.
    pub(crate) fn shared() -> Arc<Self> {
        static GATE: OnceLock<Arc<TxGate>> = OnceLock::new();
        Arc::clone(GATE.get_or_init(Default::default))
    }

    /// Waits until no transaction holds the gate, at most `limit`; past that it takes the gate
    /// over (see [`GATE_WAIT_LIMIT`]).
    #[cfg(test)]
    pub(crate) fn acquire(self: &Arc<Self>, limit: Duration) -> TxPermit {
        self.acquire_unless(limit, &|| false)
            .expect("never cancelled")
    }

    /// Like [`acquire`](Self::acquire), but gives up with `None` as soon as `cancelled` says so
    /// (checked every [`CANCEL_POLL`]), so a cancelled paste does not sit out the previous
    /// transaction's receipt wait.
    pub(crate) fn acquire_unless(
        self: &Arc<Self>,
        limit: Duration,
        cancelled: &dyn Fn() -> bool,
    ) -> Option<TxPermit> {
        let id = self.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let deadline = Instant::now() + limit;
        let mut holder = self.holder.lock().unwrap_or_else(PoisonError::into_inner);
        while holder.is_some() {
            if cancelled() {
                return None;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                tracing::warn!(
                    "[reliable-paste] previous transaction did not settle in {}s; going ahead",
                    limit.as_secs()
                );
                break;
            }
            holder = self
                .freed
                .wait_timeout(holder, left.min(CANCEL_POLL))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        *holder = Some(id);
        Some(TxPermit {
            gate: Arc::clone(self),
            id,
        })
    }
}

impl Drop for TxPermit {
    fn drop(&mut self) {
        let mut holder = self
            .gate
            .holder
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // A permit that was taken over must not free the gate under the newer holder.
        if *holder == Some(self.id) {
            *holder = None;
            self.gate.freed.notify_one();
        }
    }
}

/// talkloft: the settlement channel plus the gate permit. Sending the settlement (or dropping an
/// unsettled transaction) frees the gate for the next paste.
#[derive(Debug)]
pub(crate) struct Reporter {
    report: Sender<PasteSettlement>,
    _permit: TxPermit,
}

impl Reporter {
    pub(crate) fn new(report: Sender<PasteSettlement>, permit: TxPermit) -> Self {
        Self {
            report,
            _permit: permit,
        }
    }

    pub(crate) fn send(self, settlement: PasteSettlement) {
        let _ = self.report.send(settlement);
    }
}

/// talkloft: what the caller re-checks inside the transaction. Waiting for the previous paste can
/// take seconds, during which the user may cancel or switch apps.
pub trait PasteGuard: Send + Sync {
    /// Asked after taking the gate, before touching the clipboard. `true` ends the paste with
    /// [`PasteError::Cancelled`] and leaves the clipboard as it was.
    fn cancelled(&self) -> bool;
    /// Asked after the old clipboard was saved and the text published, right before the chord
    /// (rule 7). `Err` sends no chord, leaves the text on the clipboard and ends with
    /// [`PasteError::Withdrawn`].
    fn before_chord(&self) -> Result<(), ClipboardOnlyReason>;
}

/// No re-checks: never cancelled, always paste.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoGuard;

impl PasteGuard for NoGuard {
    fn cancelled(&self) -> bool {
        false
    }

    fn before_chord(&self) -> Result<(), ClipboardOnlyReason> {
        Ok(())
    }
}

/// talkloft: takes the gate, asks `guard` whether the paste was cancelled meanwhile, then runs
/// `start` holding the permit.
pub(crate) fn transact<T>(
    gate: &Arc<TxGate>,
    guard: &dyn PasteGuard,
    start: impl FnOnce(TxPermit) -> Result<T, PasteError>,
) -> Result<T, PasteError> {
    let permit = gate.acquire_unless(GATE_WAIT_LIMIT, &|| guard.cancelled());
    // Asked again after taking the gate: the cancel may have come just as the gate freed.
    let Some(permit) = permit.filter(|_| !guard.cancelled()) else {
        tracing::info!("[reliable-paste] cancelled before touching the clipboard");
        return Err(PasteError::Cancelled);
    };
    start(permit)
}

/// Shared, cross-thread record of one paste transaction.
#[derive(Debug)]
pub(crate) struct TxState {
    /// When the transcript was published to the clipboard.
    pub published_at: Instant,
    /// When the paste chord was injected. Only receipts *after* this count as
    /// evidence the target read the transcript — earlier reads are eager third
    /// parties reacting to the clipboard change itself.
    pub injected_at: Option<Instant>,
    /// The chord could not be sent; short-circuit the wait.
    pub injection_failed: bool,
    /// Times at which a consumer requested the clipboard data.
    pub receipts: Vec<Instant>,
    /// Someone else took clipboard ownership (user copied elsewhere, ...).
    pub ownership_lost: bool,
    /// A newer paste transaction settled this one early (see flush logic in
    /// the platform modules).
    pub cancelled: bool,
    /// The post-paste Enter (auto-submit) has been sent for this transaction.
    /// (Read on Windows; the macOS path settles via `MacPending::settled`.)
    #[allow(dead_code)]
    pub auto_submit_sent: bool,
    /// First post-injection receipt has been logged.
    pub logged_receipt: bool,
    /// talkloft: `Some` for `restore: fixed_delay` — the text was published eagerly, no
    /// receipts can arrive, restore after this delay.
    pub fixed_delay: Option<Duration>,
}

impl TxState {
    pub fn new(restore: Restore) -> Self {
        Self {
            published_at: Instant::now(),
            injected_at: None,
            injection_failed: false,
            receipts: Vec::new(),
            ownership_lost: false,
            cancelled: false,
            auto_submit_sent: false,
            logged_receipt: false,
            fixed_delay: match restore {
                Restore::Receipt => None,
                Restore::FixedDelay => Some(FIXED_RESTORE_DELAY),
            },
        }
    }

    /// Records a read receipt, logging the first one that counts as evidence.
    pub fn record_receipt(&mut self, at: Instant) {
        self.receipts.push(at);
        if !self.logged_receipt {
            if let Some(injected) = self.injected_at {
                if at >= injected {
                    self.logged_receipt = true;
                    tracing::info!(
                        "[reliable-paste] clipboard read {}ms after chord",
                        at.duration_since(injected).as_millis()
                    );
                }
            }
        }
    }

    pub fn last_receipt_after_injection(&self) -> Option<Instant> {
        let injected = self.injected_at?;
        self.receipts.iter().copied().rev().find(|t| *t >= injected)
    }

    pub fn any_receipt_after_injection(&self) -> bool {
        self.last_receipt_after_injection().is_some()
    }
}

pub(crate) enum WaitDecision {
    KeepWaiting,
    /// Stop waiting; settle the transaction (auto-submit + guarded restore).
    Finish,
}

/// Pure decision: given the current transaction state, keep waiting for the
/// target to read, or finish now. Both platform event loops call this.
pub(crate) fn evaluate(state: &TxState, now: Instant) -> WaitDecision {
    if state.ownership_lost || state.cancelled {
        return WaitDecision::Finish;
    }
    if let Some(last) = state.last_receipt_after_injection() {
        if state.fixed_delay.is_none() && now.duration_since(last) >= QUIET_PERIOD {
            return WaitDecision::Finish;
        }
    }
    let deadline = match (state.injection_failed, state.fixed_delay) {
        (true, _) => FAILED_INJECTION_TIMEOUT,
        (false, Some(delay)) => delay,
        (false, None) => RESTORE_TIMEOUT,
    };
    if now.duration_since(state.published_at) >= deadline {
        return WaitDecision::Finish;
    }
    WaitDecision::KeepWaiting
}

/// Whether the target app demonstrably read the pasted text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiptStatus {
    /// A read arrived after the paste chord.
    Received,
    /// No read after the chord before the timeout: the paste is unconfirmed and the text was
    /// taken back off the clipboard (history `status: insert_unconfirmed`, text-insertion.md
    /// 「붙여넣을 수 없는 경우」).
    NotReceived,
    /// `restore: fixed_delay` — eager publish, receipts are not observed.
    NotTracked,
}

/// What happened to the clipboard when the transaction settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardOutcome {
    /// The previous clipboard contents are back.
    Restored,
    /// Someone else (usually the user) changed the clipboard meanwhile; left untouched.
    KeptNewerCopy,
    /// We still owned the clipboard but writing the old contents back failed.
    RestoreFailed,
}

/// Final report of one paste, delivered once the transaction settles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasteSettlement {
    pub receipt: ReceiptStatus,
    pub enter_sent: bool,
    pub clipboard: ClipboardOutcome,
}

/// talkloft: what settling should do, decided from the transaction state alone so both
/// platforms share it and it can be tested without a clipboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SettlePlan {
    pub receipt: ReceiptStatus,
    /// Press Enter (profile `output.press_enter`) before restoring.
    pub send_enter: bool,
    /// Write the saved clipboard back. Only while we still own the clipboard.
    pub restore: bool,
}

/// `still_ours`: the clipboard sequence number / changeCount is the one we published with.
pub(crate) fn plan_settle(state: &TxState, still_ours: bool, press_enter: bool) -> SettlePlan {
    let receipt = if state.fixed_delay.is_some() {
        ReceiptStatus::NotTracked
    } else if state.any_receipt_after_injection() {
        ReceiptStatus::Received
    } else {
        ReceiptStatus::NotReceived
    };
    // Enter only once the target demonstrably read the text (text-insertion.md 「Enter
    // 누르기」); with a fixed delay there is no receipt, so the delay stands in for it.
    let send_enter = press_enter
        && !state.injection_failed
        && matches!(receipt, ReceiptStatus::Received | ReceiptStatus::NotTracked);
    SettlePlan {
        receipt,
        send_enter,
        restore: still_ours && !state.ownership_lost,
    }
}

impl SettlePlan {
    pub(crate) fn settlement(self, enter_sent: bool, restored: bool) -> PasteSettlement {
        PasteSettlement {
            receipt: self.receipt,
            enter_sent,
            clipboard: match (self.restore, restored) {
                (false, _) => ClipboardOutcome::KeptNewerCopy,
                (true, true) => ClipboardOutcome::Restored,
                (true, false) => ClipboardOutcome::RestoreFailed,
            },
        }
    }
}

/// How to paste, from the profile's `output` (text-insertion.md 「프로필별 출력 설정」).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PasteOptions {
    pub chord: PasteChord,
    /// Press Enter once the target read the text. Off unless the profile turns it on.
    pub press_enter: bool,
    pub restore: Restore,
    /// talkloft: collapse the target's selection to its end right before the chord, so the paste
    /// lands after the selected text instead of replacing it (D-20 「맥락 방식의 입력 위치」, rule
    /// 8, D-62). Off unless the app turns it on for a context dictation.
    pub keep_selection: KeepSelection,
    /// talkloft: paste one space before the text when the selection is kept, so it does not stick
    /// to the selected text (D-62). The app decides from the selection and the text, and only for
    /// [`KeepSelection::Collapse`]; it only applies while [`Self::keep_selection`] is on (the
    /// inserter turns both off in another app).
    pub space_before: bool,
}

/// talkloft: how to collapse the selection before the chord ([`PasteOptions::keep_selection`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeepSelection {
    /// Leave the selection alone.
    #[default]
    Off,
    /// The selection was read through accessibility in an editable field: move the caret with
    /// accessibility, or press Right Arrow if that fails.
    Collapse,
    /// The selection was read by the copy fallback, so accessibility knows nothing about it: one
    /// Right Arrow (D-62).
    ArrowKey,
}

impl KeepSelection {
    pub fn is_on(self) -> bool {
        self != Self::Off
    }
}

impl PasteOptions {
    pub fn from_output(output: &Output, platform: Platform) -> Result<Self, ChordError> {
        Ok(Self {
            chord: PasteChord::from_keys(output.paste_keys.as_deref(), platform)?,
            press_enter: output.press_enter,
            restore: output.restore,
            keep_selection: KeepSelection::Off,
            space_before: false,
        })
    }
}

/// talkloft: the collapse that runs inside the transaction, after the focus check and right
/// before the chord ([`PasteOptions::keep_selection`]). A short pause lets the target apply the
/// new caret before the paste arrives.
pub(crate) fn keep_selection(enigo: &mut Enigo, options: &PasteOptions) {
    let collapse = match options.keep_selection {
        KeepSelection::Off => return,
        KeepSelection::Collapse => crate::selection::collapse_selection(enigo),
        KeepSelection::ArrowKey => crate::selection::collapse_by_arrow(enigo),
    };
    tracing::info!(
        ?collapse,
        "[reliable-paste] selection kept before the chord"
    );
    if collapse != crate::selection::Collapse::NoSelection {
        std::thread::sleep(KEEP_SELECTION_SETTLE);
    }
}

/// talkloft: how long [`Paster::copy_selection`] watches the clipboard after the copy chord. The
/// design expects 50–150 ms; slow apps get some slack.
pub const COPY_WAIT: Duration = Duration::from_millis(300);

/// talkloft: pause after collapsing the selection, before the paste chord.
const KEEP_SELECTION_SETTLE: Duration = Duration::from_millis(30);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PasteError {
    #[error("이 OS에서는 붙여넣기를 지원하지 않습니다")]
    Unsupported,
    #[error(transparent)]
    MainThread(#[from] crate::main_thread::MainThreadError),
    /// The paste never started (e.g. main thread went away before running it, or did not start it
    /// within the limit), or a clipboard copy the main thread did not finish in time.
    #[error("붙여넣기 작업이 끝나기 전에 사라졌습니다")]
    Abandoned,
    #[error("키 입력을 준비하지 못했습니다: {0}")]
    Input(String),
    /// Nothing was published; the clipboard is as it was.
    #[error("클립보드에 복사하지 못했습니다: {0}")]
    Clipboard(String),
    /// talkloft: the paste chord could not be sent (e.g. Windows UIPI blocked `SendInput`).
    /// The text was left on the clipboard (concealed) instead of restoring the old contents,
    /// so the user can still paste it (rule 10).
    #[error("붙여넣기 키를 보내지 못해 텍스트를 클립보드에 남겼습니다: {0}")]
    ChordFailed(String),
    /// talkloft: cancelled while waiting for the previous paste. Nothing was published.
    #[error("붙여넣기 전에 취소됐습니다")]
    Cancelled,
    /// talkloft: [`PasteGuard::before_chord`] refused (the starting app is no longer in front).
    /// The chord was not sent and the text was left on the clipboard instead.
    #[error("붙여넣기 직전에 대상이 바뀌어 텍스트를 클립보드에 남겼습니다: {0:?}")]
    Withdrawn(Box<ClipboardOnlyReason>),
}

impl PasteError {
    /// The text is already on the clipboard; the caller must not copy it again.
    pub fn text_left_on_clipboard(&self) -> bool {
        matches!(self, Self::ChordFailed(_) | Self::Withdrawn(_))
    }
}

/// talkloft: the steps of one paste transaction, so the order and the chord-failure path can
/// be tested without a clipboard. Each platform implements it over its pasteboard.
pub(crate) trait PasteTx {
    /// Saves the old clipboard and publishes the text. `Err` leaves the clipboard as it was.
    fn publish(&mut self) -> Result<(), PasteError>;
    /// Sends the paste chord.
    fn send_chord(&mut self) -> Result<(), String>;
    /// Abandons the transaction without restoring and leaves the text on the clipboard.
    fn leave_text(&mut self) -> Result<(), String>;
    /// Hands the transaction to the background wait (receipts, Enter, guarded restore).
    fn wait_and_settle(self);
}

/// Runs one transaction. A failed chord never restores the old clipboard: the text would then
/// be neither in the target app nor on the clipboard. Neither does a refused `before_chord`.
pub(crate) fn drive(mut tx: impl PasteTx, guard: &dyn PasteGuard) -> Result<(), PasteError> {
    tx.publish()?;
    // talkloft: saving the old clipboard can make other apps render promised data, which widens
    // the gap since the focus check; look again right before the chord (rule 7).
    if let Err(reason) = guard.before_chord() {
        tracing::info!("[reliable-paste] target changed before the chord; leaving the text");
        return match tx.leave_text() {
            Ok(()) => Err(PasteError::Withdrawn(Box::new(reason))),
            Err(e) => Err(PasteError::Clipboard(format!(
                "target changed before the chord and leaving the text failed: {e}"
            ))),
        };
    }
    if let Err(chord) = tx.send_chord() {
        tracing::error!("[reliable-paste] failed to send paste chord: {chord}");
        return match tx.leave_text() {
            Ok(()) => Err(PasteError::ChordFailed(chord)),
            Err(e) => Err(PasteError::Clipboard(format!(
                "paste chord failed ({chord}) and leaving the text failed: {e}"
            ))),
        };
    }
    tx.wait_and_settle();
    Ok(())
}

/// A paste whose chord has been sent; the guarded restore finishes in the background.
#[derive(Debug)]
pub struct PasteInFlight {
    settled: Receiver<PasteSettlement>,
    limit: Duration,
}

impl PasteInFlight {
    pub(crate) fn new(settled: Receiver<PasteSettlement>) -> Self {
        Self {
            settled,
            limit: SETTLE_WAIT_LIMIT,
        }
    }

    /// A paste whose settlement arrives on `settled`, waited for at most `limit`. Only for tests
    /// that fake a transaction; other crates turn on the `test-support` feature in their
    /// dev-dependencies.
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_limit(settled: Receiver<PasteSettlement>, limit: Duration) -> Self {
        Self { settled, limit }
    }

    /// Blocks until the transaction settles, at most [`SETTLE_WAIT_LIMIT`]. `None` if the
    /// transaction was dropped without reporting or did not settle in time; the paste is then
    /// unconfirmed. A late settlement still runs and frees the gate; nobody reads its report.
    pub fn wait(self) -> Option<PasteSettlement> {
        match self.settled.recv_timeout(self.limit) {
            Ok(settlement) => Some(settlement),
            Err(RecvTimeoutError::Timeout) => {
                tracing::warn!(
                    "[reliable-paste] no settlement within {}ms; reporting the paste unconfirmed",
                    self.limit.as_millis()
                );
                None
            }
            Err(RecvTimeoutError::Disconnected) => None,
        }
    }

    pub fn wait_timeout(&self, timeout: Duration) -> Result<PasteSettlement, RecvTimeoutError> {
        self.settled.recv_timeout(timeout)
    }
}

/// Shared enigo instance. Created lazily on first use (on the macOS main thread).
pub(crate) type EnigoSlot = Arc<Mutex<Option<Enigo>>>;

pub(crate) fn with_enigo<T>(
    slot: &EnigoSlot,
    f: impl FnOnce(&mut Enigo) -> Result<T, PasteError>,
) -> Result<T, PasteError> {
    let mut guard = slot
        .lock()
        .map_err(|_| PasteError::Input("input state poisoned".into()))?;
    if guard.is_none() {
        let settings = enigo::Settings {
            // Permission prompts belong to onboarding; never pop one from the paste path.
            open_prompt_to_get_permissions: false,
            ..Default::default()
        };
        *guard = Some(Enigo::new(&settings).map_err(|e| PasteError::Input(e.to_string()))?);
    }
    f(guard.as_mut().expect("initialized above"))
}

/// Clipboard paste with receipt-guarded restore, and the clipboard-only fallback.
///
/// Call from a worker thread, not the main thread: on macOS the work is handed to
/// [`MainThread`] and this waits for the publish to finish.
/// talkloft: the clipboard's change counter right after a write (macOS `changeCount`, Windows
/// `GetClipboardSequenceNumber`). Only [`Paster::clear_if_unchanged`] reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipboardMark(i64);

pub struct Paster {
    main_thread: Arc<dyn MainThread>,
    enigo: EnigoSlot,
    gate: Arc<TxGate>,
}

impl Paster {
    pub fn new(main_thread: Arc<dyn MainThread>) -> Self {
        Self {
            main_thread,
            enigo: Arc::new(Mutex::new(None)),
            gate: TxGate::shared(),
        }
    }

    /// Waits for the previous paste to settle, then publishes `text`, sends the paste chord and
    /// returns; the restore (and Enter) settle later. `guard` is asked before touching the
    /// clipboard and right before the chord ([`PasteGuard`]).
    ///
    /// `Err` means no chord was sent. The clipboard is untouched, except for
    /// [`PasteError::text_left_on_clipboard`].
    pub fn paste(
        &self,
        text: &str,
        options: &PasteOptions,
        guard: Arc<dyn PasteGuard>,
    ) -> Result<PasteInFlight, PasteError> {
        transact(&self.gate, &*guard, |permit| {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            {
                platform::paste(
                    text,
                    options,
                    &self.main_thread,
                    &self.enigo,
                    Arc::clone(&guard),
                    permit,
                )
            }
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            {
                let _ = (text, options, &self.main_thread, &self.enigo, permit);
                Err(PasteError::Unsupported)
            }
        })
    }

    /// talkloft: reads the target's selection through the clipboard (selection-context.md
    /// 「선택 텍스트 읽기」 fallback, D-20): waits for the previous paste to settle (the same gate,
    /// so a paste never interleaves), saves the clipboard in all formats, sends the copy chord and
    /// watches the clipboard for up to [`COPY_WAIT`]. If it changed, reads the text and restores
    /// the saved clipboard unless something newer arrived after the copy (D-11's guarded restore).
    /// A copy a VS Code-family editor made without a selection (its current line) is `Ok(None)`
    /// ([`crate::selection::copied_without_selection`], D-62).
    /// If it did not change in time: `Ok(None)`, and a watcher keeps the gate a little longer to
    /// put the clipboard back if the app's copy lands late (the same on a stuck main thread).
    ///
    /// Blocks for up to a few hundred milliseconds; call it off the main thread, next to (not
    /// before) the recording start. Windows does not copy (Ctrl+C interrupts a terminal) and
    /// returns `Ok(None)`. The text is never logged.
    pub fn copy_selection(&self) -> Result<Option<String>, PasteError> {
        transact(&self.gate, &NoGuard, |permit| {
            #[cfg(target_os = "macos")]
            {
                platform::copy_selection(&self.main_thread, &self.enigo, permit)
            }
            #[cfg(not(target_os = "macos"))]
            {
                let _ = (&self.main_thread, &self.enigo, permit);
                Ok(None)
            }
        })
    }

    /// talkloft: like [`Self::copy_to_clipboard`], and returns the clipboard's change mark right
    /// after writing, for a later [`Self::clear_if_unchanged`]. For secrets the user copies on
    /// purpose (the sync link code, D-71): they should not stay on the clipboard.
    pub fn copy_to_clipboard_marked(
        &self,
        text: &str,
        guard: &dyn PasteGuard,
    ) -> Result<ClipboardMark, PasteError> {
        transact(&self.gate, guard, |_permit| {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            {
                platform::copy_concealed_marked(text, &self.main_thread).map(ClipboardMark)
            }
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            {
                let _ = (text, &self.main_thread);
                Err(PasteError::Unsupported)
            }
        })
    }

    /// talkloft: empties the clipboard only if nothing was written since `mark` — a newer copy by
    /// the user (or anything else) is never touched, the same rule as the paste restore. Takes the
    /// paste gate, so it waits for a paste in flight and its restore. `true` if it emptied it.
    pub fn clear_if_unchanged(&self, mark: ClipboardMark) -> Result<bool, PasteError> {
        transact(&self.gate, &NoGuard, |_permit| {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            {
                platform::clear_if_unchanged(mark.0, &self.main_thread)
            }
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            {
                let _ = (mark, &self.main_thread);
                Err(PasteError::Unsupported)
            }
        })
    }

    /// Leaves `text` on the clipboard (with the clipboard-history opt-out markers) without
    /// pasting: the focus changed, or pasting is impossible. Waits for the previous paste to
    /// settle first, so its restore cannot overwrite the text.
    pub fn copy_to_clipboard(&self, text: &str, guard: &dyn PasteGuard) -> Result<(), PasteError> {
        transact(&self.gate, guard, |_permit| {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            {
                platform::copy_concealed(text, &self.main_thread)
            }
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            {
                let _ = (text, &self.main_thread);
                Err(PasteError::Unsupported)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_after_publish(published_ago: Duration) -> TxState {
        let mut s = TxState::new(Restore::Receipt);
        s.published_at = Instant::now() - published_ago;
        s
    }

    #[test]
    fn keeps_waiting_without_receipt_within_timeout() {
        let s = state_after_publish(Duration::from_millis(100));
        assert!(matches!(
            evaluate(&s, Instant::now()),
            WaitDecision::KeepWaiting
        ));
    }

    #[test]
    fn finishes_after_quiet_period_once_read() {
        let mut s = state_after_publish(Duration::from_millis(300));
        s.injected_at = Some(Instant::now() - Duration::from_millis(250));
        s.receipts.push(Instant::now() - QUIET_PERIOD);
        assert!(matches!(evaluate(&s, Instant::now()), WaitDecision::Finish));
    }

    #[test]
    fn waits_through_quiet_period_after_recent_read() {
        let mut s = state_after_publish(Duration::from_millis(300));
        s.injected_at = Some(Instant::now() - Duration::from_millis(100));
        s.receipts.push(Instant::now() - Duration::from_millis(50));
        assert!(matches!(
            evaluate(&s, Instant::now()),
            WaitDecision::KeepWaiting
        ));
    }

    #[test]
    fn pre_injection_receipt_does_not_count() {
        let mut s = state_after_publish(Duration::from_millis(300));
        s.receipts.push(Instant::now() - Duration::from_millis(200));
        s.injected_at = Some(Instant::now() - Duration::from_millis(100));
        assert!(!s.any_receipt_after_injection());
        assert!(matches!(
            evaluate(&s, Instant::now()),
            WaitDecision::KeepWaiting
        ));
    }

    #[test]
    fn finishes_on_timeout_without_receipt() {
        let s = state_after_publish(RESTORE_TIMEOUT);
        assert!(matches!(evaluate(&s, Instant::now()), WaitDecision::Finish));
    }

    #[test]
    fn failed_injection_uses_short_timeout() {
        let mut s = state_after_publish(FAILED_INJECTION_TIMEOUT);
        s.injection_failed = true;
        assert!(matches!(evaluate(&s, Instant::now()), WaitDecision::Finish));
    }

    #[test]
    fn ownership_loss_finishes_immediately() {
        let mut s = state_after_publish(Duration::from_millis(10));
        s.ownership_lost = true;
        assert!(matches!(evaluate(&s, Instant::now()), WaitDecision::Finish));
    }

    // talkloft: settle decisions (rule 7 — restore only after the receipt and only while ours).

    fn read_after_chord() -> TxState {
        let now = Instant::now();
        let mut s = state_after_publish(Duration::from_millis(400));
        s.injected_at = Some(now - Duration::from_millis(350));
        s.receipts.push(now - Duration::from_millis(300));
        s
    }

    #[test]
    fn receipt_then_still_ours_restores() {
        let plan = plan_settle(&read_after_chord(), true, false);
        assert_eq!(plan.receipt, ReceiptStatus::Received);
        assert!(plan.restore);
        assert!(!plan.send_enter, "Enter는 설정이 시킬 때만");
    }

    #[test]
    fn user_copy_after_receipt_is_kept() {
        let plan = plan_settle(&read_after_chord(), false, false);
        assert_eq!(plan.receipt, ReceiptStatus::Received);
        assert!(!plan.restore, "그 사이 사용자가 복사한 것을 살린다");

        let mut lost = read_after_chord();
        lost.ownership_lost = true;
        assert!(!plan_settle(&lost, true, false).restore);
    }

    #[test]
    fn no_receipt_restores_on_timeout_but_marks_unconfirmed() {
        let mut s = state_after_publish(RESTORE_TIMEOUT);
        s.injected_at = Some(s.published_at);
        let plan = plan_settle(&s, true, true);
        assert_eq!(plan.receipt, ReceiptStatus::NotReceived);
        assert!(plan.restore);
        assert!(
            !plan.send_enter,
            "영수증이 오지 않으면 Enter를 보내지 않는다"
        );
    }

    #[test]
    fn third_party_read_before_chord_is_not_a_receipt() {
        let now = Instant::now();
        let mut s = state_after_publish(RESTORE_TIMEOUT);
        s.receipts.push(now - Duration::from_millis(7000));
        s.injected_at = Some(now - Duration::from_millis(6000));
        let plan = plan_settle(&s, true, true);
        assert_eq!(plan.receipt, ReceiptStatus::NotReceived);
        assert!(!plan.send_enter);
    }

    #[test]
    fn enter_follows_the_receipt_when_enabled() {
        let plan = plan_settle(&read_after_chord(), true, true);
        assert!(plan.send_enter);
        // 사용자가 그 사이 복사했어도 대상 앱은 이미 읽었으므로 Enter는 보낸다(Handy와 같음).
        assert!(plan_settle(&read_after_chord(), false, true).send_enter);
    }

    #[test]
    fn failed_chord_never_presses_enter() {
        let mut s = read_after_chord();
        s.injection_failed = true;
        assert!(!plan_settle(&s, true, true).send_enter);
    }

    #[test]
    fn fixed_delay_ignores_receipts_and_waits_the_delay() {
        let mut s = TxState::new(Restore::FixedDelay);
        let published = Instant::now();
        s.published_at = published;
        s.injected_at = Some(published);
        s.receipts.push(published + Duration::from_millis(10));
        assert!(matches!(
            evaluate(&s, published + QUIET_PERIOD + Duration::from_millis(10)),
            WaitDecision::KeepWaiting
        ));
        assert!(matches!(
            evaluate(&s, published + FIXED_RESTORE_DELAY),
            WaitDecision::Finish
        ));

        let plan = plan_settle(&s, true, true);
        assert_eq!(plan.receipt, ReceiptStatus::NotTracked);
        assert!(plan.restore);
        assert!(plan.send_enter, "고정 지연은 영수증 없이 지연 뒤 Enter");
        assert!(!plan_settle(&s, true, false).send_enter);
    }

    #[test]
    fn fixed_delay_still_respects_a_newer_copy() {
        let s = TxState::new(Restore::FixedDelay);
        assert!(!plan_settle(&s, false, false).restore);
    }

    #[test]
    fn settlement_reports_what_happened() {
        let s = read_after_chord();
        let plan = plan_settle(&s, true, true);
        assert_eq!(
            plan.settlement(true, true),
            PasteSettlement {
                receipt: ReceiptStatus::Received,
                enter_sent: true,
                clipboard: ClipboardOutcome::Restored,
            }
        );
        assert_eq!(
            plan_settle(&s, false, false)
                .settlement(false, false)
                .clipboard,
            ClipboardOutcome::KeptNewerCopy
        );
        assert_eq!(
            plan.settlement(true, false).clipboard,
            ClipboardOutcome::RestoreFailed
        );
    }

    // talkloft: transaction order and the chord-failure path (review F1, rule 10).

    #[derive(Default)]
    struct FakeTx {
        publish_fails: bool,
        chord_fails: bool,
        leave_fails: bool,
        steps: std::rc::Rc<std::cell::RefCell<Vec<&'static str>>>,
    }

    impl PasteTx for FakeTx {
        fn publish(&mut self) -> Result<(), PasteError> {
            self.steps.borrow_mut().push("publish");
            if self.publish_fails {
                return Err(PasteError::Clipboard("busy".into()));
            }
            Ok(())
        }
        fn send_chord(&mut self) -> Result<(), String> {
            self.steps.borrow_mut().push("chord");
            if self.chord_fails {
                return Err("blocked by UIPI".into());
            }
            Ok(())
        }
        fn leave_text(&mut self) -> Result<(), String> {
            self.steps.borrow_mut().push("leave_text");
            if self.leave_fails {
                return Err("locked".into());
            }
            Ok(())
        }
        fn wait_and_settle(self) {
            self.steps.borrow_mut().push("wait_and_settle");
        }
    }

    fn steps_of(tx: FakeTx) -> (Result<(), PasteError>, Vec<&'static str>) {
        let steps = tx.steps.clone();
        let result = drive(tx, &NoGuard);
        let steps = steps.borrow().clone();
        (result, steps)
    }

    #[test]
    fn sent_chord_waits_for_the_receipt() {
        let (result, steps) = steps_of(FakeTx::default());
        assert_eq!(result, Ok(()));
        assert_eq!(steps, ["publish", "chord", "wait_and_settle"]);
    }

    #[test]
    fn failed_chord_leaves_the_text_instead_of_restoring() {
        let (result, steps) = steps_of(FakeTx {
            chord_fails: true,
            ..FakeTx::default()
        });
        // 복원(wait_and_settle)으로 가면 텍스트가 대상 앱에도 클립보드에도 없게 된다.
        assert_eq!(steps, ["publish", "chord", "leave_text"]);
        let err = result.unwrap_err();
        assert!(matches!(err, PasteError::ChordFailed(_)), "{err:?}");
        assert!(err.text_left_on_clipboard());
    }

    #[test]
    fn failed_chord_and_failed_leave_is_a_clipboard_error() {
        let (result, steps) = steps_of(FakeTx {
            chord_fails: true,
            leave_fails: true,
            ..FakeTx::default()
        });
        assert_eq!(steps, ["publish", "chord", "leave_text"]);
        let err = result.unwrap_err();
        assert!(matches!(err, PasteError::Clipboard(_)), "{err:?}");
        assert!(
            !err.text_left_on_clipboard(),
            "호출자가 다시 클립보드에 쓰게 한다"
        );
    }

    #[test]
    fn failed_publish_sends_nothing() {
        let (result, steps) = steps_of(FakeTx {
            publish_fails: true,
            ..FakeTx::default()
        });
        assert!(matches!(result, Err(PasteError::Clipboard(_))));
        assert_eq!(steps, ["publish"]);
    }

    #[test]
    fn options_follow_the_profile_output() {
        let output = Output {
            press_enter: true,
            paste_keys: Some("ctrl+shift+v".into()),
            restore: Restore::FixedDelay,
            ..Output::default()
        };
        let options = PasteOptions::from_output(&output, Platform::Windows).unwrap();
        assert!(options.press_enter);
        assert_eq!(options.restore, Restore::FixedDelay);
        assert!(matches!(options.chord, PasteChord::Custom(_)));

        let defaults = PasteOptions::from_output(&Output::default(), Platform::MacOs).unwrap();
        assert_eq!(defaults, PasteOptions::default());
        assert!(!defaults.press_enter, "기본값은 Enter 안 누름");
    }

    // talkloft: re-checks inside the transaction and the gate (rule 7, review: overlapping pastes).

    /// `before_chord` refuses with `refuse`; records when it is asked.
    struct StepGuard {
        cancelled: bool,
        refuse: Option<ClipboardOnlyReason>,
        steps: std::rc::Rc<std::cell::RefCell<Vec<&'static str>>>,
    }

    // The guard only runs on the test thread.
    unsafe impl Send for StepGuard {}
    unsafe impl Sync for StepGuard {}

    impl PasteGuard for StepGuard {
        fn cancelled(&self) -> bool {
            self.cancelled
        }
        fn before_chord(&self) -> Result<(), ClipboardOnlyReason> {
            self.steps.borrow_mut().push("check_focus");
            self.refuse.clone().map_or(Ok(()), Err)
        }
    }

    fn guarded_steps(
        refuse: Option<ClipboardOnlyReason>,
    ) -> (Result<(), PasteError>, Vec<&'static str>) {
        let tx = FakeTx::default();
        let steps = tx.steps.clone();
        let guard = StepGuard {
            cancelled: false,
            refuse,
            steps: steps.clone(),
        };
        let result = drive(tx, &guard);
        let steps = steps.borrow().clone();
        (result, steps)
    }

    #[test]
    fn focus_is_checked_after_publishing_and_before_the_chord() {
        let (result, steps) = guarded_steps(None);
        assert_eq!(result, Ok(()));
        assert_eq!(
            steps,
            ["publish", "check_focus", "chord", "wait_and_settle"]
        );
    }

    #[test]
    fn changed_focus_before_the_chord_leaves_the_text_without_pasting() {
        let (result, steps) = guarded_steps(Some(ClipboardOnlyReason::FocusChanged));
        // 키를 보내지 않는다. 복원하면 텍스트가 어디에도 없으니 클립보드에 남긴다.
        assert_eq!(steps, ["publish", "check_focus", "leave_text"]);
        let err = result.unwrap_err();
        assert_eq!(
            err,
            PasteError::Withdrawn(Box::new(ClipboardOnlyReason::FocusChanged))
        );
        assert!(err.text_left_on_clipboard());
    }

    #[test]
    fn cancelled_while_waiting_touches_nothing() {
        let gate = Arc::new(TxGate::default());
        let steps = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let guard = StepGuard {
            cancelled: true,
            refuse: None,
            steps: steps.clone(),
        };
        let result = transact(&gate, &guard, |_permit| {
            steps.borrow_mut().push("publish");
            Ok(())
        });
        assert_eq!(result, Err(PasteError::Cancelled));
        assert!(steps.borrow().is_empty());
        // 취소돼도 잠금은 풀린다.
        assert!(gate.holder.lock().unwrap().is_none());
    }

    /// A clipboard shared by two transactions: each saves what is there, publishes its text, and
    /// restores the saved value when its settlement runs.
    #[test]
    fn a_second_paste_waits_for_the_first_restore_before_saving_the_clipboard() {
        use std::sync::mpsc;

        let gate = Arc::new(TxGate::default());
        let clipboard = Arc::new(Mutex::new("user copy".to_owned()));

        // 첫 거래: 저장·게시하고, 영수증 대기 중(정산 전)인 채로 잠금 허가를 쥐고 있다.
        let first = transact(&gate, &NoGuard, |permit| {
            let saved = std::mem::replace(&mut *clipboard.lock().unwrap(), "first text".into());
            Ok((saved, permit))
        })
        .unwrap();

        // 둘째 거래는 다른 스레드에서 시작한다.
        let (saved_tx, saved_rx) = mpsc::channel();
        let second = {
            let gate = Arc::clone(&gate);
            let clipboard = Arc::clone(&clipboard);
            std::thread::spawn(move || {
                transact(&gate, &NoGuard, |_permit| {
                    let saved =
                        std::mem::replace(&mut *clipboard.lock().unwrap(), "second text".into());
                    saved_tx.send(saved).unwrap();
                    Ok(())
                })
            })
        };
        assert!(
            saved_rx.recv_timeout(Duration::from_millis(200)).is_err(),
            "앞 거래가 정산되기 전에 클립보드를 저장하면 앞 발화 텍스트를 「원래 클립보드」로 잡는다"
        );

        // 첫 거래 정산: 원래 클립보드를 되돌리고 허가를 놓는다.
        let (saved, permit) = first;
        *clipboard.lock().unwrap() = saved;
        drop(permit);

        assert_eq!(
            saved_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            "user copy"
        );
        second.join().unwrap().unwrap();
    }

    #[test]
    fn the_permit_is_released_when_the_settlement_is_reported() {
        use std::sync::mpsc;

        let gate = Arc::new(TxGate::default());
        let (report, settled) = mpsc::channel();
        let reporter = Reporter::new(report, gate.acquire(GATE_WAIT_LIMIT));
        assert!(gate.holder.lock().unwrap().is_some());
        reporter.send(PasteSettlement {
            receipt: ReceiptStatus::Received,
            enter_sent: false,
            clipboard: ClipboardOutcome::Restored,
        });
        assert!(gate.holder.lock().unwrap().is_none());
        assert!(settled.recv().is_ok());
    }

    #[test]
    fn a_lost_settlement_does_not_block_forever_and_the_old_permit_cannot_free_the_new() {
        let gate = Arc::new(TxGate::default());
        let stale = gate.acquire(GATE_WAIT_LIMIT);
        let newer = gate.acquire(Duration::from_millis(20));
        drop(stale);
        assert_eq!(*gate.holder.lock().unwrap(), Some(newer.id));
        drop(newer);
        assert!(gate.holder.lock().unwrap().is_none());
    }

    // talkloft: a settlement that never comes (2026-10-18: the main thread never finished settling).

    #[test]
    fn a_settlement_that_never_comes_ends_the_wait_within_the_limit() {
        use std::sync::mpsc;

        // 거래는 살아 있지만(보내는 쪽을 쥠) 정산을 보내지 않는다.
        let (report, settled) = mpsc::channel::<PasteSettlement>();
        let in_flight = PasteInFlight::with_limit(settled, Duration::from_millis(50));
        let (done_tx, done_rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = done_tx.send(in_flight.wait());
        });
        assert_eq!(
            done_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("정산이 오지 않으면 기다리기가 끝나지 않는다"),
            None,
            "정산 안 됨"
        );
        drop(report);
    }

    #[test]
    fn the_settle_wait_covers_the_restore_timeout_and_a_quiet_period() {
        assert!(SETTLE_WAIT_LIMIT > RESTORE_TIMEOUT + QUIET_PERIOD);
        assert_eq!(
            PasteInFlight::new(std::sync::mpsc::channel().1).limit,
            SETTLE_WAIT_LIMIT
        );
    }

    #[test]
    fn after_an_unsettled_paste_the_next_one_takes_the_gate() {
        use std::sync::mpsc;

        let gate = Arc::new(TxGate::default());
        // 정산이 영영 돌지 않은 거래: 보고자(와 허가)를 쥔 채 남아 있다.
        let (report, settled) = mpsc::channel();
        let stuck = Reporter::new(report, gate.acquire(GATE_WAIT_LIMIT));
        // 기다리기에 시간 제한이 빠지면 영영 끝나지 않는다. 시험이 멈추지 않고 실패하게 다른 스레드에서 기다린다.
        let (done_tx, done_rx) = mpsc::channel();
        {
            let gate = Arc::clone(&gate);
            std::thread::spawn(move || {
                let unsettled =
                    PasteInFlight::with_limit(settled, Duration::from_millis(20)).wait();
                let next = gate.acquire_unless(Duration::from_millis(50), &|| false);
                let _ = done_tx.send((unsettled, next));
            });
        }
        let (unsettled, next) = done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("정산되지 않은 거래 뒤 다음 붙여넣기가 기다리기를 끝내지 못했다");
        assert_eq!(unsettled, None);
        let next = next.expect("취소하지 않았다");
        assert_eq!(*gate.holder.lock().unwrap(), Some(next.id));
        // 다음 붙여넣기의 `flush_pending` 이 늦게 정산해도 새 허가를 풀지 않는다.
        stuck.send(PasteSettlement {
            receipt: ReceiptStatus::NotReceived,
            enter_sent: false,
            clipboard: ClipboardOutcome::Restored,
        });
        assert_eq!(*gate.holder.lock().unwrap(), Some(next.id));
    }

    struct FlagGuard(Arc<std::sync::atomic::AtomicBool>);

    impl PasteGuard for FlagGuard {
        fn cancelled(&self) -> bool {
            self.0.load(std::sync::atomic::Ordering::SeqCst)
        }
        fn before_chord(&self) -> Result<(), ClipboardOnlyReason> {
            Ok(())
        }
    }

    #[test]
    fn a_cancel_while_waiting_for_the_gate_returns_without_waiting_for_the_settlement() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::mpsc;

        let gate = Arc::new(TxGate::default());
        // 앞 거래가 영수증을 기다리는 중이다(정산 전).
        let previous = gate.acquire(GATE_WAIT_LIMIT);

        let flag = Arc::new(AtomicBool::new(false));
        let (done_tx, done_rx) = mpsc::channel();
        let waiter = {
            let gate = Arc::clone(&gate);
            let guard = FlagGuard(Arc::clone(&flag));
            std::thread::spawn(move || {
                let result = transact(&gate, &guard, |_permit| Ok(()));
                done_tx.send(result).unwrap();
            })
        };
        assert!(done_rx.recv_timeout(Duration::from_millis(100)).is_err());
        flag.store(true, Ordering::SeqCst);
        // 앞 거래는 그대로 잠금을 쥐고 있다. 취소는 정산(최대 10초)을 기다리지 않고 끝난다.
        assert_eq!(
            done_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            Err(PasteError::Cancelled)
        );
        waiter.join().unwrap();
        assert_eq!(*gate.holder.lock().unwrap(), Some(previous.id));
    }
}
