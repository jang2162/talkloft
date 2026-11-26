// Copied from Handy (https://github.com/cjpais/Handy, MIT, Copyright (c) 2025 CJ Pais).
// Origin, commit and talkloft changes: crates/platform/UPSTREAM.md.
//! Windows reliable paste.
//!
//! Publishes the transcript as a *delayed-render* clipboard format
//! (`SetClipboardData(CF_UNICODETEXT, NULL)`) owned by a hidden message-only
//! window. Windows sends the owner `WM_RENDERFORMAT` when a consumer actually
//! requests the data — that message is the read receipt. The previous
//! clipboard contents (snapshotted with full format fidelity) are restored
//! once receipts go quiet (see `paste_tx::evaluate`), guarded by the clipboard
//! sequence number so we never clobber a newer user copy.
//!
//! Threading: clipboard ownership and delayed rendering are per-thread and
//! need a message pump, so the whole transaction lives on a dedicated worker
//! thread. The calling thread only sends the paste chord once the worker
//! signals the transcript is published, then returns; the wait, guarded
//! restore and auto-submit all finish on the worker.

use std::sync::{
    mpsc::{self, Sender},
    Arc, Mutex, Once,
};
use std::thread;
use std::time::Instant;

use tracing::{info, warn};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    SetLastError, ERROR_SUCCESS, HANDLE, HGLOBAL, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM,
};

use super::chord::{send_chord, send_enter};
use super::{
    drive, evaluate, plan_settle, with_enigo, EnigoSlot, PasteError, PasteGuard, PasteInFlight,
    PasteOptions, PasteTx, Reporter, TxPermit, TxState, WaitDecision,
};
use crate::main_thread::MainThread;
use windows::Win32::Foundation::GlobalFree;
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardOwner,
    GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Ole::{
    CF_BITMAP, CF_DSPBITMAP, CF_DSPENHMETAFILE, CF_DSPMETAFILEPICT, CF_DSPTEXT, CF_ENHMETAFILE,
    CF_OWNERDISPLAY, CF_PALETTE, CF_UNICODETEXT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CopyImage, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetWindowLongPtrW, KillTimer, PostQuitMessage, RegisterClassW, SetTimer, SetWindowLongPtrW,
    GDI_IMAGE_TYPE, GWLP_USERDATA, HWND_MESSAGE, IMAGE_FLAGS, MSG, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_DESTROYCLIPBOARD, WM_RENDERALLFORMATS, WM_RENDERFORMAT, WM_TIMER, WNDCLASSW,
};

const CLASS_NAME: PCWSTR = w!("TalkloftPasteTxWindow");
const TIMER_ID: usize = 1;
const TIMER_INTERVAL_MS: u32 = 25;
/// Skip clipboard formats larger than this when snapshotting.
const MAX_FORMAT_BYTES: usize = 64 * 1024 * 1024;

const IMAGE_BITMAP_TYPE: GDI_IMAGE_TYPE = GDI_IMAGE_TYPE(0);
const LR_CREATEDIBSECTION_FLAG: IMAGE_FLAGS = IMAGE_FLAGS(0x2000);

struct SavedFormat {
    format: u32,
    data: Vec<u8>,
}

pub(super) struct WinTxShared {
    state: Mutex<TxState>,
    text: String,
    snapshot: Mutex<Vec<SavedFormat>>,
    /// Copied HBITMAP (as raw usize), restored via SetClipboardData.
    saved_bitmap: Mutex<Option<usize>>,
    sequence: Mutex<u32>,
    enigo: EnigoSlot,
    press_enter: bool,
    /// talkloft: receives the settlement once, when the transaction finishes. Carries the gate
    /// permit; sending (or dropping the transaction) frees the gate.
    report: Mutex<Option<Reporter>>,
}

/// The transaction currently holding the clipboard, if any. A new
/// transaction settles it before snapshotting (see `flush_pending`).
static PENDING: Mutex<Option<Arc<WinTxShared>>> = Mutex::new(None);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn shared_ptr(hwnd: HWND) -> *const WinTxShared {
    GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WinTxShared
}

/// Sends the auto-submit Enter. Uses `try_lock` because the paste caller may
/// currently hold the enigo lock while waiting for this worker.
fn send_auto_submit(shared: &WinTxShared) -> bool {
    {
        let mut st = match shared.state.lock() {
            Ok(st) => st,
            Err(_) => return false,
        };
        if st.auto_submit_sent {
            return false;
        }
        st.auto_submit_sent = true;
    }
    match shared.enigo.try_lock() {
        Ok(mut enigo) => match enigo.as_mut() {
            Some(enigo) => send_enter(enigo).is_ok(),
            None => false,
        },
        Err(_) => {
            warn!("[reliable-paste] skipping auto-submit: input state busy");
            false
        }
    }
}

/// talkloft: settles once — Enter if owed, guarded restore, then reports the settlement.
unsafe fn settle(shared: &WinTxShared) {
    let still_ours = GetClipboardSequenceNumber() == *shared.sequence.lock().unwrap();
    let plan = match shared.state.lock() {
        Ok(st) => plan_settle(&st, still_ours, shared.press_enter),
        Err(_) => return,
    };

    // Auto-submit only once the target demonstrably read the transcript;
    // pressing Enter after an unconfirmed paste could submit stale content.
    let enter_sent = plan.send_enter && send_auto_submit(shared);

    let restored = if plan.restore {
        restore_snapshot(shared)
    } else {
        info!("[reliable-paste] clipboard changed externally; leaving it untouched");
        false
    };

    if let Ok(mut report) = shared.report.lock() {
        if let Some(report) = report.take() {
            report.send(plan.settlement(enter_sent, restored));
        }
    }
}

/// Writes UTF-16 text into the clipboard, which must already be open.
///
/// talkloft: reports failure instead of swallowing it, so the clipboard-only path cannot claim
/// success with only the opt-out markers on the clipboard (review F2).
unsafe fn set_unicode_text(text: &str) -> Result<(), String> {
    let wide_text = wide(text);
    let hg = GlobalAlloc(GMEM_MOVEABLE, wide_text.len() * 2)
        .map_err(|e| format!("GlobalAlloc failed: {e}"))?;
    let ptr = GlobalLock(hg) as *mut u16;
    if ptr.is_null() {
        let _ = GlobalFree(Some(hg));
        return Err("GlobalLock failed".to_string());
    }
    std::ptr::copy_nonoverlapping(wide_text.as_ptr(), ptr, wide_text.len());
    let _ = GlobalUnlock(hg);
    if let Err(e) = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(hg.0))) {
        let _ = GlobalFree(Some(hg));
        return Err(format!("SetClipboardData failed: {e}"));
    }
    Ok(())
}

/// Renders the promised transcript into the clipboard, which must already be
/// open: the system opens it on our behalf for WM_RENDERFORMAT; every other
/// caller has to wrap this in OpenClipboard/CloseClipboard itself.
unsafe fn render_text(shared: &WinTxShared) {
    if let Err(e) = set_unicode_text(&shared.text) {
        warn!("[reliable-paste] could not render transcript: {e}");
    }
}

unsafe extern "system" fn paste_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let shared = shared_ptr(hwnd);
    match msg {
        WM_RENDERFORMAT => {
            if !shared.is_null() {
                let shared = &*shared;
                if let Ok(mut st) = shared.state.lock() {
                    st.record_receipt(Instant::now());
                }
                if wparam.0 as u32 == CF_UNICODETEXT.0 as u32 {
                    render_text(shared);
                }
            }
            LRESULT(0)
        }
        WM_RENDERALLFORMATS => {
            // Sent when the window is destroyed while an unrendered promise is
            // still on the clipboard — not a consumer read, so no receipt.
            // Unlike WM_RENDERFORMAT the system does not open the clipboard on
            // our behalf here: open it and confirm we still own it first.
            if !shared.is_null() {
                let shared = &*shared;
                if OpenClipboard(Some(hwnd)).is_ok() {
                    if GetClipboardOwner()
                        .map(|owner| owner == hwnd)
                        .unwrap_or(false)
                    {
                        render_text(shared);
                    }
                    let _ = CloseClipboard();
                }
            }
            LRESULT(0)
        }
        WM_DESTROYCLIPBOARD => {
            if !shared.is_null() {
                if let Ok(mut st) = (&*shared).state.lock() {
                    st.ownership_lost = true;
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if !shared.is_null() {
                on_timer(hwnd, &*shared);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn ensure_window_class(hinstance: HINSTANCE) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(paste_wnd_proc),
            hInstance: hinstance,
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc);
        }
    });
}

/// If a previous transaction is still holding the clipboard, settle it now so
/// the snapshot below captures the user's original clipboard content. The
/// previous worker observes `cancelled` on its next timer tick and tears down
/// without restoring.
fn flush_pending() {
    let previous = match PENDING.lock() {
        Ok(mut slot) => slot.take(),
        Err(_) => None,
    };
    let Some(previous) = previous else {
        return;
    };
    {
        let mut st = match previous.state.lock() {
            Ok(st) => st,
            Err(_) => return,
        };
        st.cancelled = true;
    }
    unsafe { settle(&previous) };
}

/// Restores the snapshotted clipboard contents. Safe to call from any thread.
unsafe fn restore_snapshot(shared: &WinTxShared) -> bool {
    if OpenClipboard(None).is_err() {
        warn!("[reliable-paste] could not open clipboard to restore");
        return false;
    }
    let _ = EmptyClipboard();
    if let Ok(formats) = shared.snapshot.lock() {
        for saved in formats.iter() {
            if saved.data.is_empty() {
                continue;
            }
            let Ok(hg) = GlobalAlloc(GMEM_MOVEABLE, saved.data.len()) else {
                continue;
            };
            let ptr = GlobalLock(hg) as *mut u8;
            if ptr.is_null() {
                let _ = GlobalFree(Some(hg));
                continue;
            }
            std::ptr::copy_nonoverlapping(saved.data.as_ptr(), ptr, saved.data.len());
            let _ = GlobalUnlock(hg);
            // SetClipboardData takes ownership of the handle on success.
            if SetClipboardData(saved.format, Some(HANDLE(hg.0))).is_err() {
                let _ = GlobalFree(Some(hg));
            }
        }
    }
    if let Ok(mut bitmap) = shared.saved_bitmap.lock() {
        if let Some(raw) = bitmap.take() {
            let _ = SetClipboardData(CF_BITMAP.0 as u32, Some(HANDLE(raw as *mut _)));
        }
    }
    let _ = CloseClipboard();
    info!("[reliable-paste] restored previous clipboard");
    true
}

unsafe fn snapshot_clipboard(hwnd: HWND, shared: &WinTxShared) -> Result<(), String> {
    OpenClipboard(Some(hwnd)).map_err(|e| format!("OpenClipboard failed: {e}"))?;
    let mut formats = Vec::new();
    let mut format = 0u32;
    loop {
        format = EnumClipboardFormats(format);
        if format == 0 {
            break;
        }
        if format == CF_BITMAP.0 as u32 {
            // GDI object, not global memory: duplicate the handle instead.
            if let Ok(handle) = GetClipboardData(CF_BITMAP.0 as u32) {
                if let Ok(copy) =
                    CopyImage(handle, IMAGE_BITMAP_TYPE, 0, 0, LR_CREATEDIBSECTION_FLAG)
                {
                    if let Ok(mut slot) = shared.saved_bitmap.lock() {
                        *slot = Some(copy.0 as usize);
                    }
                }
            }
            continue;
        }
        // Formats whose handles are not plain global memory cannot be
        // byte-copied; skipping them matches what the legacy path restored.
        if format == CF_ENHMETAFILE.0 as u32
            || format == CF_DSPENHMETAFILE.0 as u32
            || format == CF_DSPBITMAP.0 as u32
            || format == CF_DSPMETAFILEPICT.0 as u32
            || format == CF_DSPTEXT.0 as u32
            || format == CF_OWNERDISPLAY.0 as u32
            || format == CF_PALETTE.0 as u32
        {
            continue;
        }
        if let Ok(handle) = GetClipboardData(format) {
            let hg = HGLOBAL(handle.0);
            let size = GlobalSize(hg);
            if size == 0 || size > MAX_FORMAT_BYTES {
                continue;
            }
            let ptr = GlobalLock(hg) as *const u8;
            if ptr.is_null() {
                continue;
            }
            let data = std::slice::from_raw_parts(ptr, size).to_vec();
            let _ = GlobalUnlock(hg);
            formats.push(SavedFormat { format, data });
        }
    }
    let _ = CloseClipboard();
    if let Ok(mut slot) = shared.snapshot.lock() {
        *slot = formats;
    }
    Ok(())
}

/// Publishes the transcript as a delayed-render promise plus clipboard
/// history / cloud / monitoring opt-out markers (the same formats Chrome uses
/// for Incognito copies). Returns the new clipboard sequence number.
unsafe fn publish(hwnd: HWND, eager_text: Option<&str>) -> Result<u32, String> {
    OpenClipboard(Some(hwnd)).map_err(|e| format!("OpenClipboard failed: {e}"))?;
    let published = publish_formats(eager_text);
    let closed = CloseClipboard();
    published?;
    closed.map_err(|e| format!("CloseClipboard failed: {e}"))?;
    Ok(GetClipboardSequenceNumber())
}

/// Everything `publish` does while the clipboard is open, split out so
/// `publish` closes the clipboard on every path — bailing out while holding it
/// open (and possibly already emptied) would strand the clipboard and leave
/// the legacy fallback snapshotting nothing.
///
/// talkloft: `eager_text` writes the text now instead of promising it (`restore: fixed_delay`
/// and the clipboard-only path).
unsafe fn publish_formats(eager_text: Option<&str>) -> Result<(), String> {
    EmptyClipboard().map_err(|e| format!("EmptyClipboard failed: {e}"))?;

    for (name, value) in [
        ("ExcludeClipboardContentFromMonitorProcessing", 1u32),
        ("CanIncludeInClipboardHistory", 0u32),
        ("CanUploadToCloudClipboard", 0u32),
    ] {
        let name_wide = wide(name);
        let format = RegisterClipboardFormatW(PCWSTR(name_wide.as_ptr()));
        if format == 0 {
            continue;
        }
        if let Ok(hg) = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of::<u32>()) {
            let ptr = GlobalLock(hg) as *mut u32;
            if !ptr.is_null() {
                *ptr = value;
                let _ = GlobalUnlock(hg);
                if SetClipboardData(format, Some(HANDLE(hg.0))).is_err() {
                    let _ = GlobalFree(Some(hg));
                }
            } else {
                let _ = GlobalFree(Some(hg));
            }
        }
    }

    if let Some(text) = eager_text {
        return set_unicode_text(text);
    }

    // NULL handle = delayed rendering: we are only asked for the data (via
    // WM_RENDERFORMAT) when a consumer actually reads it. SetClipboardData
    // returns the handle it was given, so for delayed rendering success is
    // also NULL and the windows crate reports it as an Err carrying
    // GetLastError(). Only a nonzero thread error is a real failure, and the
    // thread error must be cleared first so a stale value from an earlier
    // call can't masquerade as one.
    SetLastError(ERROR_SUCCESS);
    if let Err(e) = SetClipboardData(CF_UNICODETEXT.0 as u32, None) {
        if e.code().is_err() {
            return Err(format!("SetClipboardData failed: {e}"));
        }
    }
    Ok(())
}

fn on_timer(_hwnd: HWND, shared: &WinTxShared) {
    let now = Instant::now();
    let finish = {
        let mut st = match shared.state.lock() {
            Ok(st) => st,
            Err(_) => return,
        };
        if st.cancelled {
            // A newer transaction already settled this one (`flush_pending`).
            unsafe { PostQuitMessage(0) };
            return;
        }
        match evaluate(&st, now) {
            WaitDecision::KeepWaiting => false,
            WaitDecision::Finish => {
                st.cancelled = true;
                true
            }
        }
    };
    if !finish {
        return;
    }

    let (receipt, ownership_lost, injection_failed) = {
        let st = match shared.state.lock() {
            Ok(st) => st,
            Err(_) => return,
        };
        (
            st.any_receipt_after_injection(),
            st.ownership_lost,
            st.injection_failed,
        )
    };
    if ownership_lost {
        info!("[reliable-paste] settling: clipboard ownership lost");
    } else if receipt {
        info!("[reliable-paste] settling: reads went quiet");
    } else if injection_failed {
        info!("[reliable-paste] settling: chord injection failed, restoring quickly");
    } else {
        info!("[reliable-paste] settling: no read within timeout, restoring anyway");
    }

    unsafe { settle(shared) };

    if let Ok(mut slot) = PENDING.lock() {
        let is_us = slot
            .as_ref()
            .map(|pending| std::ptr::eq(Arc::as_ptr(pending), shared))
            .unwrap_or(false);
        if is_us {
            *slot = None;
        }
    }

    unsafe {
        PostQuitMessage(0);
    }
}

unsafe fn destroy_window_and_shared(hwnd: HWND) {
    let ptr = shared_ptr(hwnd);
    let _ = DestroyWindow(hwnd);
    if !ptr.is_null() {
        drop(Arc::from_raw(ptr));
    }
}

fn pump_thread(shared: Arc<WinTxShared>, ready: Sender<Result<(), String>>) {
    unsafe {
        // Settle any previous transaction first so the snapshot captures the
        // user's original clipboard, not the previous transcript.
        flush_pending();

        let hinstance = match GetModuleHandleW(PCWSTR::null()) {
            Ok(hmodule) => HINSTANCE(hmodule.0),
            Err(e) => {
                let _ = ready.send(Err(format!("GetModuleHandle failed: {e}")));
                return;
            }
        };
        ensure_window_class(hinstance);

        let hwnd = match CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            CLASS_NAME,
            w!("TalkloftPasteTx"),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(hinstance),
            None,
        ) {
            Ok(hwnd) => hwnd,
            Err(e) => {
                let _ = ready.send(Err(format!("CreateWindowEx failed: {e}")));
                return;
            }
        };
        SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            Arc::into_raw(shared.clone()) as *const _ as isize,
        );

        let eager = shared
            .state
            .lock()
            .map(|st| st.fixed_delay.is_some())
            .unwrap_or(false);
        let published = match snapshot_clipboard(hwnd, &shared) {
            Ok(()) => match publish(hwnd, eager.then_some(shared.text.as_str())) {
                Ok(sequence) => Ok(sequence),
                Err(e) => {
                    // publish may have emptied the clipboard before failing;
                    // put the snapshot back so the clipboard is as it was.
                    restore_snapshot(&shared);
                    Err(e)
                }
            },
            Err(e) => Err(e),
        };
        let sequence = match published {
            Ok(sequence) => sequence,
            Err(e) => {
                destroy_window_and_shared(hwnd);
                let _ = ready.send(Err(e));
                return;
            }
        };
        *shared.sequence.lock().unwrap() = sequence;
        shared.state.lock().unwrap().published_at = Instant::now();
        if let Ok(mut slot) = PENDING.lock() {
            *slot = Some(shared.clone());
        }
        let _ = SetTimer(Some(hwnd), TIMER_ID, TIMER_INTERVAL_MS, None);
        let _ = ready.send(Ok(()));

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = DispatchMessageW(&msg);
        }

        let _ = KillTimer(Some(hwnd), TIMER_ID);
        destroy_window_and_shared(hwnd);
    }
}

pub(super) fn paste(
    text: &str,
    options: &PasteOptions,
    _main_thread: &Arc<dyn MainThread>,
    enigo_slot: &EnigoSlot,
    guard: Arc<dyn PasteGuard>,
    permit: TxPermit,
) -> Result<PasteInFlight, PasteError> {
    // Create enigo before publishing so a failure leaves the clipboard untouched.
    with_enigo(enigo_slot, |_| Ok(()))?;

    let (report, settled) = mpsc::channel();
    let report = Reporter::new(report, permit);
    let shared = Arc::new(WinTxShared {
        state: Mutex::new(TxState::new(options.restore)),
        text: text.to_string(),
        snapshot: Mutex::new(Vec::new()),
        saved_bitmap: Mutex::new(None),
        sequence: Mutex::new(0),
        enigo: enigo_slot.clone(),
        press_enter: options.press_enter,
        report: Mutex::new(Some(report)),
    });
    drive(
        WinTx {
            shared,
            options,
            enigo_slot,
        },
        &*guard,
    )?;
    Ok(PasteInFlight::new(settled))
}

/// talkloft: one transaction as [`PasteTx`] steps (see `paste::drive`). The pump thread owns
/// the clipboard and waits; this side publishes through it and sends the chord.
struct WinTx<'a> {
    shared: Arc<WinTxShared>,
    options: &'a PasteOptions,
    enigo_slot: &'a EnigoSlot,
}

impl PasteTx for WinTx<'_> {
    fn publish(&mut self) -> Result<(), PasteError> {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let shared_for_pump = self.shared.clone();
        thread::spawn(move || pump_thread(shared_for_pump, ready_tx));

        // Wait until the transcript is actually published (or the worker reports
        // why it could not) before injecting the chord.
        match ready_rx.recv() {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(PasteError::Clipboard(e)),
            Err(_) => return Err(PasteError::Abandoned),
        }
        info!("[reliable-paste] published transcript (delayed render)");
        Ok(())
    }

    fn send_chord(&mut self) -> Result<(), String> {
        // Mark injection *before* sending: enigo holds the chord for ~100ms and a
        // fast target may legitimately read while the chord is still held.
        // talkloft: collapse the selection first (D-20), outside the injection window.
        let _ = with_enigo(self.enigo_slot, |enigo| {
            super::keep_selection(enigo, self.options);
            Ok(())
        });
        self.shared.state.lock().unwrap().injected_at = Some(Instant::now());
        // A chord blocked by UIPI fails here (enigo: "may have been blocked by UIPI").
        with_enigo(self.enigo_slot, |enigo| {
            send_chord(enigo, self.options.chord).map_err(PasteError::Input)
        })
        .map_err(|e| e.to_string())?;
        info!(
            "[reliable-paste] paste chord sent ({:?})",
            self.options.chord
        );
        Ok(())
    }

    fn leave_text(&mut self) -> Result<(), String> {
        // Stop the pump without settling (its timer quits on `cancelled`) and take this
        // transaction out of `PENDING` so a later `flush_pending` cannot restore over the text.
        self.shared.state.lock().unwrap().cancelled = true;
        if let Ok(mut slot) = PENDING.lock() {
            if slot
                .as_ref()
                .is_some_and(|pending| Arc::ptr_eq(pending, &self.shared))
            {
                *slot = None;
            }
        }
        unsafe { write_concealed(&self.shared.text) }?;
        info!("[reliable-paste] chord failed; left transcript on clipboard");
        Ok(())
    }

    fn wait_and_settle(self) {
        // The pump thread is already waiting for receipts.
    }
}

/// talkloft: writes `text` now (not as a promise) with the opt-out markers. The clipboard is
/// opened with a hidden window as owner: with a NULL owner, `EmptyClipboard` leaves no owner
/// and `SetClipboardData` is documented to fail.
unsafe fn write_concealed(text: &str) -> Result<(), String> {
    let hinstance = GetModuleHandleW(PCWSTR::null())
        .map(|hmodule| HINSTANCE(hmodule.0))
        .map_err(|e| format!("GetModuleHandle failed: {e}"))?;
    ensure_window_class(hinstance);
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE::default(),
        CLASS_NAME,
        w!("TalkloftClipboardOwner"),
        WINDOW_STYLE::default(),
        0,
        0,
        0,
        0,
        Some(HWND_MESSAGE),
        None,
        Some(hinstance),
        None,
    )
    .map_err(|e| format!("CreateWindowEx failed: {e}"))?;
    let result = OpenClipboard(Some(hwnd))
        .map_err(|e| format!("OpenClipboard failed: {e}"))
        .and_then(|()| {
            let published = publish_formats(Some(text));
            let _ = CloseClipboard();
            published
        });
    // The text was written eagerly, so it outlives its owner window.
    let _ = DestroyWindow(hwnd);
    result
}

/// talkloft: clipboard-only path. Leaves `text` on the clipboard with the history opt-out
/// markers. Settles any pending paste first so its restore cannot overwrite this.
pub(super) fn copy_concealed(
    text: &str,
    _main_thread: &Arc<dyn MainThread>,
) -> Result<(), PasteError> {
    flush_pending();
    unsafe { write_concealed(text) }.map_err(PasteError::Clipboard)
}

/// talkloft: [`copy_concealed`] that returns the clipboard sequence number after writing.
pub(super) fn copy_concealed_marked(
    text: &str,
    _main_thread: &Arc<dyn MainThread>,
) -> Result<i64, PasteError> {
    flush_pending();
    unsafe { write_concealed(text) }.map_err(PasteError::Clipboard)?;
    Ok(i64::from(unsafe { GetClipboardSequenceNumber() }))
}

/// talkloft: empties the clipboard if its sequence number is still `mark` (nothing newer).
pub(super) fn clear_if_unchanged(
    mark: i64,
    _main_thread: &Arc<dyn MainThread>,
) -> Result<bool, PasteError> {
    unsafe {
        if i64::from(GetClipboardSequenceNumber()) != mark {
            return Ok(false);
        }
        OpenClipboard(None)
            .map_err(|e| PasteError::Clipboard(format!("OpenClipboard failed: {e}")))?;
        let emptied = EmptyClipboard()
            .map_err(|e| PasteError::Clipboard(format!("EmptyClipboard failed: {e}")));
        let _ = CloseClipboard();
        emptied.map(|()| true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 클립보드를 열지 않고 쓰면 `SetClipboardData`가 실패한다. 그 실패가 오류로 올라와야
    /// 클립보드에만 남기기가 성공으로 보고되지 않는다(리뷰 F2). 클립보드를 열지 않으므로
    /// 사람의 클립보드를 건드리지 않는다.
    #[test]
    fn writing_text_without_an_open_clipboard_is_an_error() {
        assert!(unsafe { set_unicode_text("talkloft") }.is_err());
    }
}
