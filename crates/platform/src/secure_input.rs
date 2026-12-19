// Copied from Handy (https://github.com/cjpais/Handy, MIT, Copyright (c) 2025 CJ Pais).
// Origin, commit and talkloft changes: crates/platform/UPSTREAM.md.
//! macOS Secure Event Input detection, monitoring, and fallback.
//!
//! When any process enables secure event input (password fields, Terminal's
//! "Secure Keyboard Entry", a stuck `loginwindow`), CGEventTaps stop receiving
//! KeyDown/KeyUp events while FlagsChanged still flows. The handy-keys
//! implementation is tap-based, so keyed shortcuts (e.g. Option+Space) die
//! silently while modifier-only shortcuts keep working. See issue #1578.
//!
//! This module:
//! - polls `IsSecureEventInputEnabled()` and tracks state transitions
//! - looks up the holding process (best effort — Apple documents no reliable
//!   API; the IORegistry PID is frequently wrong or absent)
//! - while secure input is sustained, shadow-registers vulnerable *keyed*
//!   bindings through a Carbon-backed global-shortcut path, which is
//!   not affected by secure input (modifier-only bindings need no fallback)
//! - dynamically shadows the Cancel binding while recording, so Escape and
//!   other keyed cancellation shortcuts remain available under secure input
//!
//! talkloft: the Carbon path is Tauri's global-shortcut plugin, which this crate must not
//! depend on (workspace.md 「가져온 코드 관리」). The desktop app implements
//! [`FallbackRegistrar`] with it; this module decides what to shadow.

use std::time::{Duration, Instant};

use handy_keys::Hotkey;
use talkloft_config::{HotkeyAction, HotkeyMode, Platform, RegisteredHotkey};

use crate::hotkey::{parse_keys, HotkeyBusy, KeyEdge, HELD_KEY_LIMIT};

/// How often the monitor thread polls.
pub const POLL_INTERVAL: Duration = Duration::from_secs(1);
/// Secure input must be held this long before we treat it as stuck.
/// Momentary activation (a password field gaining focus) is normal.
pub const SUSTAIN_THRESHOLD: Duration = Duration::from_secs(3);

/// True if secure input is enabled right now (live check, macOS only).
pub fn is_enabled_now() -> bool {
    imp::is_enabled()
}

/// The process holding secure input, best effort.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Culprit {
    pub pid: i32,
    pub name: String,
}

/// A keyed binding re-registered through the Carbon path while secure input is sustained.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShadowBinding {
    pub action: HotkeyAction,
    pub mode: HotkeyMode,
    /// Carbon has no left/right modifiers, so side-specific modifiers are widened.
    pub hotkey: Hotkey,
    /// `hotkey` in Handy notation (`Hotkey::to_handy_string`), which Handy's Tauri
    /// shortcut path parses.
    pub accelerator: String,
}

/// Registers shadows through a path that secure input does not block (Tauri global-shortcut).
pub trait FallbackRegistrar {
    fn register(&mut self, shadow: &ShadowBinding) -> Result<(), String>;
    fn unregister(&mut self, shadow: &ShadowBinding) -> Result<(), String>;
}

/// Desired fallback for one binding, computed without plugin calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShadowPlan {
    /// Modifier-only or mouse-based; unaffected by secure input.
    Immune,
    /// Cannot be represented through Carbon.
    Uncovered,
    /// Register this shadow through Carbon.
    Shadow {
        shadow: ShadowBinding,
        degraded: bool,
    },
}

fn is_mouse_key(key: &handy_keys::Key) -> bool {
    key.to_string().to_lowercase().starts_with("mouse")
}

/// Build the Carbon-registrable equivalent of a keyed hotkey.
///
/// Carbon has no concept of left/right modifiers, so side-specific
/// modifiers widen to the whole group — returned as `degraded: true` so
/// the UI can call out the changed matching. The fn key cannot be
/// expressed at all (`None`).
fn carbon_equivalent(hotkey: &Hotkey) -> Option<(Hotkey, bool)> {
    use handy_keys::Modifiers as M;

    if hotkey.modifiers.contains(M::FN) {
        return None;
    }

    let mut widened = M::empty();
    let mut degraded = false;
    for group in [M::CTRL, M::OPT, M::SHIFT, M::CMD] {
        if hotkey.modifiers.intersects(group) {
            widened |= group;
            if !hotkey.modifiers.contains(group) {
                // Only one side was specified — matching gets wider
                degraded = true;
            }
        }
    }

    let carbon_hotkey = Hotkey::new(widened, hotkey.key).ok()?;
    Some((carbon_hotkey, degraded))
}

pub fn plan_fallback_binding(binding: &RegisteredHotkey, platform: Platform) -> ShadowPlan {
    let Ok(hotkey) = parse_keys(&binding.keys, platform) else {
        tracing::warn!(
            "SecureInput fallback: {:?} has unparseable binding '{}', skipping",
            binding.action,
            binding.keys
        );
        return ShadowPlan::Uncovered;
    };

    match &hotkey.key {
        // Modifier-only or mouse-based: immune, no shadow needed.
        None => return ShadowPlan::Immune,
        Some(k) if is_mouse_key(k) => return ShadowPlan::Immune,
        Some(_) => {}
    }

    let Some((carbon_hotkey, degraded)) = carbon_equivalent(&hotkey) else {
        tracing::warn!(
            "SecureInput fallback: {:?} ('{}') cannot be expressed via Carbon",
            binding.action,
            binding.keys
        );
        return ShadowPlan::Uncovered;
    };

    ShadowPlan::Shadow {
        shadow: ShadowBinding {
            action: binding.action.clone(),
            mode: binding.mode,
            accelerator: carbon_hotkey.to_handy_string(),
            hotkey: carbon_hotkey,
        },
        degraded,
    }
}

/// Which bindings are protected while secure input is sustained.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FallbackReport {
    /// Shadowed with identical semantics
    pub covered: Vec<HotkeyAction>,
    /// Shadowed, but side-specific modifiers widened to either side
    pub degraded: Vec<HotkeyAction>,
    /// Cannot fire at all while secure input is held
    pub uncovered: Vec<HotkeyAction>,
}

impl FallbackReport {
    /// User-visible impact exists: some binding is degraded or dead.
    pub fn warning_active(&self) -> bool {
        !self.degraded.is_empty() || !self.uncovered.is_empty()
    }
}

/// talkloft: a shadow whose press arrived through the Carbon path and whose release has not.
struct HeldShadow {
    shadow: ShadowBinding,
    /// Presses without a release (see [`SecureInputFallback::held`]).
    presses: u32,
    /// Set once the shadow is no longer wanted: when to drop it even without a release.
    drop_at: Option<Instant>,
}

/// Keeps shadow registrations in sync with the bindings, secure-input state and recording.
pub struct SecureInputFallback<R: FallbackRegistrar> {
    registrar: R,
    platform: Platform,
    bindings: Vec<RegisteredHotkey>,
    sustained: bool,
    /// talkloft: which busy-only bindings (cancel, preview `Tab`) the app wants now (D-59).
    busy: HotkeyBusy,
    /// Bindings shadow-registered through the Carbon path (possibly
    /// with widened modifiers), kept so deactivation unregisters the
    /// exact strings we registered.
    registered: Vec<ShadowBinding>,
    /// talkloft: shadows whose press arrived through the Carbon path and whose release has not.
    /// They stay registered after they stop being wanted: Carbon sends the release only to the
    /// registration that received the press, and handy-keys never reports a release for a press it
    /// did not see, so dropping a held shadow would leave a push-to-talk recording running.
    /// Counted per press: the app notes a press at once but a release only after the callback, so
    /// pressing the key again in between must not let the first release drop the registration.
    /// (Carbon hot keys do not auto-repeat, so a held key is one press.)
    /// Busy-only bindings wait at most [`HELD_KEY_LIMIT`]: if the release is lost, a plain key such
    /// as `Enter` would stay blocked in every app. Recording hotkeys have no limit, holding them
    /// for long is how push-to-talk is used.
    held: Vec<HeldShadow>,
    report: FallbackReport,
}

impl<R: FallbackRegistrar> SecureInputFallback<R> {
    pub fn new(registrar: R, platform: Platform) -> Self {
        Self {
            registrar,
            platform,
            bindings: Vec::new(),
            sustained: false,
            busy: HotkeyBusy::Idle,
            registered: Vec::new(),
            held: Vec::new(),
            report: FallbackReport::default(),
        }
    }

    pub fn registrar(&self) -> &R {
        &self.registrar
    }

    pub fn report(&self) -> &FallbackReport {
        &self.report
    }

    pub fn fallback_active(&self) -> bool {
        !self.registered.is_empty()
    }

    /// The bindings to protect (`ConfigSet::hotkeys()`).
    pub fn set_bindings(&mut self, bindings: Vec<RegisteredHotkey>, at: Instant) {
        self.bindings = bindings;
        self.reconcile(at);
    }

    /// Secure input became sustained (or ended). See [`SustainTracker`].
    pub fn set_sustained(&mut self, sustained: bool, at: Instant) {
        self.sustained = sustained;
        self.reconcile(at);
    }

    /// Shadow the Cancel binding only while a recording and sustained Secure Input overlap,
    /// mirroring when the cancel hotkey itself is registered. talkloft: the other busy-only
    /// bindings ([`HotkeyAction::only_while_busy`]) follow [`HotkeyBusy::allows`], so only Cancel is
    /// shadowed while processing or while only the preview panel is open (D-59).
    pub fn set_busy(&mut self, busy: HotkeyBusy, at: Instant) {
        self.busy = busy;
        if self.sustained {
            self.reconcile(at);
        }
    }

    /// talkloft: a press or release arrived through the registration of `shadow`. A release of a
    /// shadow that is no longer wanted unregisters it.
    pub fn note_edge(&mut self, shadow: &ShadowBinding, edge: KeyEdge, at: Instant) {
        match edge {
            KeyEdge::Pressed => {
                if !self.registered.contains(shadow) {
                    return;
                }
                match self.held.iter_mut().find(|h| h.shadow == *shadow) {
                    Some(held) => held.presses += 1,
                    None => self.held.push(HeldShadow {
                        shadow: shadow.clone(),
                        presses: 1,
                        drop_at: None,
                    }),
                }
            }
            KeyEdge::Released => {
                let Some(i) = self.held.iter().position(|h| h.shadow == *shadow) else {
                    return;
                };
                self.held[i].presses -= 1;
                if self.held[i].presses == 0 {
                    self.held.remove(i);
                    self.reconcile(at);
                }
            }
        }
    }

    /// talkloft: when [`sweep`](Self::sweep) next has something to drop. The caller must arrange
    /// that call itself: no event may arrive before then, and Secure Input may already be off.
    pub fn sweep_due(&self) -> Option<Instant> {
        self.held.iter().filter_map(|h| h.drop_at).min()
    }

    /// talkloft: drops the unwanted busy-only shadows whose release did not arrive within
    /// [`HELD_KEY_LIMIT`].
    pub fn sweep(&mut self, now: Instant) {
        let before = self.held.len();
        self.held
            .retain(|h| h.drop_at.is_none_or(|drop_at| now < drop_at));
        if self.held.len() != before {
            self.reconcile(now);
        }
    }

    /// Reconcile fallback registrations without replacing unchanged shadows.
    ///
    /// Carbon sends a release only to the registration that received the press.
    /// Replacing a held push-to-talk registration loses its release. See #1999.
    pub fn reconcile(&mut self, at: Instant) {
        let previous = std::mem::take(&mut self.registered);

        let mut next = FallbackReport::default();
        let mut registered = Vec::new();
        let mut wanted: Vec<(ShadowBinding, bool)> = Vec::new();
        if self.sustained {
            for binding in &self.bindings {
                if binding.action.only_while_busy() && !self.busy.allows(&binding.action) {
                    continue;
                }
                match plan_fallback_binding(binding, self.platform) {
                    ShadowPlan::Immune => {}
                    ShadowPlan::Uncovered => next.uncovered.push(binding.action.clone()),
                    ShadowPlan::Shadow { shadow, degraded } => wanted.push((shadow, degraded)),
                }
            }
        }

        // Preserve unchanged registrations; unregister only stale shadows.
        let (kept, stale): (Vec<ShadowBinding>, Vec<ShadowBinding>) = previous
            .into_iter()
            .partition(|prev| wanted.iter().any(|(shadow, _)| shadow == prev));
        // talkloft: a held shadow waits for its release (see `held`). It is not reported: it is
        // no longer protecting anything, only finishing a press.
        let (lingering, stale): (Vec<ShadowBinding>, Vec<ShadowBinding>) = stale
            .into_iter()
            .partition(|prev| self.held.iter().any(|h| h.shadow == *prev));
        for held in &mut self.held {
            if !lingering.contains(&held.shadow) {
                held.drop_at = None;
            } else if held.shadow.action.only_while_busy() {
                held.drop_at.get_or_insert(at + HELD_KEY_LIMIT);
            }
        }
        registered.extend(lingering);
        for shadow in stale {
            if let Err(e) = self.registrar.unregister(&shadow) {
                tracing::warn!(
                    "SecureInput fallback: failed to unregister '{}': {}",
                    shadow.accelerator,
                    e
                );
            }
        }

        for (shadow, degraded) in wanted {
            let ok = kept.contains(&shadow) || {
                match self.registrar.register(&shadow) {
                    Ok(()) => true,
                    Err(e) => {
                        tracing::warn!(
                            "SecureInput fallback: could not cover {:?} ('{}'): {}",
                            shadow.action,
                            shadow.accelerator,
                            e
                        );
                        false
                    }
                }
            };
            if !ok {
                next.uncovered.push(shadow.action);
                continue;
            }
            if degraded {
                next.degraded.push(shadow.action.clone());
            } else {
                next.covered.push(shadow.action.clone());
            }
            registered.push(shadow);
        }

        if self.sustained {
            tracing::info!(
                "SecureInput fallback active: {} covered, {} degraded, {} uncovered (user impact: {})",
                next.covered.len(),
                next.degraded.len(),
                next.uncovered.len(),
                next.warning_active()
            );
        }
        self.registered = registered;
        self.report = next;
    }
}

/// A secure-input state change seen by the monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecureInputChange {
    Enabled,
    Disabled,
    /// Held for [`SUSTAIN_THRESHOLD`]: keyed shortcuts are blocked, activate the fallback.
    BecameSustained,
    /// Released after having been sustained: drop the fallback.
    SustainEnded,
    /// talkloft: still enabled, but the holder looked up again differs from the last one sent
    /// (another app took it, or the holder is gone).
    HolderChanged,
}

/// talkloft: the monitor's state transitions, split from the polling thread so they can be
/// tested with explicit times.
#[derive(Debug, Clone, Default)]
pub struct SustainTracker {
    enabled_since: Option<Instant>,
    sustained: bool,
}

impl SustainTracker {
    pub fn is_sustained(&self) -> bool {
        self.sustained
    }

    pub fn observe(&mut self, enabled: bool, now: Instant) -> Vec<SecureInputChange> {
        let mut changes = Vec::new();
        match (enabled, self.enabled_since) {
            (true, None) => {
                self.enabled_since = Some(now);
                changes.push(SecureInputChange::Enabled);
            }
            (true, Some(since)) => {
                // Promote to "sustained" after the threshold.
                if !self.sustained && now.saturating_duration_since(since) >= SUSTAIN_THRESHOLD {
                    self.sustained = true;
                    changes.push(SecureInputChange::BecameSustained);
                }
            }
            (false, Some(_)) => {
                self.enabled_since = None;
                changes.push(SecureInputChange::Disabled);
                if std::mem::take(&mut self.sustained) {
                    changes.push(SecureInputChange::SustainEnded);
                }
            }
            (false, None) => {}
        }
        changes
    }
}

/// One monitor observation delivered to the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecureInputEvent {
    pub change: SecureInputChange,
    /// Looked up when secure input becomes enabled, and again for [`SecureInputChange::HolderChanged`].
    pub culprit: Option<Culprit>,
}

/// talkloft: attaches the holder to the tracker's changes and, while secure input stays enabled,
/// looks it up again on every poll so a new holder replaces the old name. Split from the polling
/// thread so it can be tested with a fake lookup.
#[derive(Debug, Clone, Default)]
pub(crate) struct HolderWatch {
    /// The holder last sent to the app.
    last: Option<Culprit>,
}

impl HolderWatch {
    /// `changes` from [`SustainTracker::observe`] for this poll; `enabled` is what it observed.
    pub(crate) fn events(
        &mut self,
        changes: Vec<SecureInputChange>,
        enabled: bool,
        mut lookup: impl FnMut() -> Option<Culprit>,
    ) -> Vec<SecureInputEvent> {
        let mut looked_up = false;
        let mut events: Vec<SecureInputEvent> = changes
            .into_iter()
            .map(|change| {
                let culprit = match change {
                    SecureInputChange::Enabled => {
                        looked_up = true;
                        self.last = lookup();
                        self.last.clone()
                    }
                    SecureInputChange::Disabled => {
                        self.last = None;
                        None
                    }
                    _ => None,
                };
                SecureInputEvent { change, culprit }
            })
            .collect();
        if enabled && !looked_up {
            let now = lookup();
            if now != self.last {
                self.last = now.clone();
                events.push(SecureInputEvent {
                    change: SecureInputChange::HolderChanged,
                    culprit: now,
                });
            }
        }
        events
    }
}

/// Polls secure input on a background thread. Dropping it stops the thread.
pub struct SecureInputMonitor {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl SecureInputMonitor {
    /// Starts polling. On non-macOS platforms secure input never enables, so nothing is sent.
    ///
    /// talkloft: a failed thread spawn is returned instead of swallowed, so the app can report
    /// that keyed shortcuts have no fallback.
    pub fn start(
        mut on_event: impl FnMut(SecureInputEvent) + Send + 'static,
    ) -> std::io::Result<Self> {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let thread = std::thread::Builder::new()
            .name("talkloft-secure-input".into())
            .spawn(move || {
                tracing::info!("secure-input monitor started");
                let mut tracker = SustainTracker::default();
                let mut holder = HolderWatch::default();
                while !thread_stop.load(Ordering::SeqCst) {
                    std::thread::sleep(POLL_INTERVAL);
                    let enabled = imp::is_enabled();
                    let changes = tracker.observe(enabled, Instant::now());
                    for SecureInputEvent { change, culprit } in
                        holder.events(changes, enabled, imp::lookup_culprit)
                    {
                        match (&change, &culprit) {
                            // talkloft: the holder's name is shown in the tray only, never logged.
                            (SecureInputChange::Enabled, Some(c)) => {
                                tracing::info!("SecureInput ENABLED (held by pid {})", c.pid)
                            }
                            (SecureInputChange::Enabled, None) => {
                                tracing::info!("SecureInput ENABLED (no visible holder)")
                            }
                            (SecureInputChange::Disabled, _) => tracing::info!("SecureInput DISABLED"),
                            (SecureInputChange::BecameSustained, _) => tracing::warn!(
                                "SecureInput held for {}s — keyed shortcuts are blocked; activating fallback",
                                SUSTAIN_THRESHOLD.as_secs()
                            ),
                            (SecureInputChange::HolderChanged, Some(c)) => {
                                tracing::info!("SecureInput holder changed (pid {})", c.pid)
                            }
                            (SecureInputChange::HolderChanged, None) => {
                                tracing::info!("SecureInput holder changed (no visible holder)")
                            }
                            (SecureInputChange::SustainEnded, _) => {}
                        }
                        on_event(SecureInputEvent { change, culprit });
                    }
                }
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for SecureInputMonitor {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// talkloft: shown in the tray in place of the holder's name when its process is gone (the tray
/// shows the name in parentheses).
pub const HOLDER_GONE: &str = "이미 끝난 프로세스";

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::c_void;

    use core_foundation::array::CFArray;
    use core_foundation::base::{kCFAllocatorDefault, CFAllocatorRef, CFType, CFTypeRef, TCFType};
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::number::CFNumber;
    use core_foundation::string::{CFString, CFStringRef};

    use super::{Culprit, HOLDER_GONE};

    #[link(name = "Carbon", kind = "framework")]
    extern "C" {
        // Carbon HIToolbox; Boolean is an unsigned char
        fn IsSecureEventInputEnabled() -> u8;
    }

    // talkloft: mach_port_t and io_object_t are both natural_t (u32).
    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IORegistryGetRootEntry(main_port: u32) -> u32;
        fn IORegistryEntryCreateCFProperty(
            entry: u32,
            key: CFStringRef,
            allocator: CFAllocatorRef,
            options: u32,
        ) -> CFTypeRef;
        fn IOObjectRelease(object: u32) -> i32;
    }

    // libproc, part of libSystem.
    extern "C" {
        fn proc_pidpath(pid: i32, buffer: *mut c_void, buffer_size: u32) -> i32;
    }

    /// `kIOMainPortDefault` (`MACH_PORT_NULL`).
    const IO_MAIN_PORT_DEFAULT: u32 = 0;
    /// `PROC_PIDPATHINFO_MAXSIZE` (4 * `MAXPATHLEN`).
    const PROC_PIDPATH_MAX: usize = 4 * 1024;

    pub fn is_enabled() -> bool {
        unsafe { IsSecureEventInputEnabled() != 0 }
    }

    /// Best-effort culprit lookup via the IORegistry session property.
    /// Apple documents no reliable API for this; the PID may be missing
    /// (an app quit while holding secure input) or point at the wrong
    /// process (often the responsible parent, or `loginwindow`).
    ///
    /// talkloft: the monitor calls this on every poll while secure input is enabled, so it reads
    /// the registry root's `IOConsoleUsers` and the executable path in-process instead of running
    /// `ioreg` and `ps` (two processes and about 20ms per poll).
    pub fn lookup_culprit() -> Option<Culprit> {
        let pid = secure_input_pid(&console_users()?)?;
        let name = process_name(pid).unwrap_or_else(|| HOLDER_GONE.to_string());
        Some(Culprit { pid, name })
    }

    /// The registry root's `IOConsoleUsers` property: what `ioreg -d 1 -l` printed.
    fn console_users() -> Option<CFType> {
        let key = CFString::from_static_string("IOConsoleUsers");
        // SAFETY: the root entry is released below; the property follows the Create Rule, so
        // wrapping hands the reference to CFType, which releases it on drop.
        unsafe {
            let root = IORegistryGetRootEntry(IO_MAIN_PORT_DEFAULT);
            if root == 0 {
                return None;
            }
            let value = IORegistryEntryCreateCFProperty(
                root,
                key.as_concrete_TypeRef(),
                kCFAllocatorDefault,
                0,
            );
            IOObjectRelease(root);
            (!value.is_null()).then(|| CFType::wrap_under_create_rule(value))
        }
    }

    /// `kCGSSessionSecureInputPID` of the first console session that has it.
    pub(super) fn secure_input_pid(users: &CFType) -> Option<i32> {
        let key = CFString::from_static_string("kCGSSessionSecureInputPID");
        users.downcast::<CFArray>()?.iter().find_map(|session| {
            // SAFETY: the array holds its elements alive while we read them.
            let session = unsafe { CFType::wrap_under_get_rule(*session) };
            let session = session.downcast::<CFDictionary>()?;
            let pid = session.find(key.as_CFTypeRef())?;
            // SAFETY: as above, the dictionary holds its values.
            unsafe { CFType::wrap_under_get_rule(*pid) }
                .downcast::<CFNumber>()?
                .to_i32()
        })
    }

    /// The binary name ("Terminal", not ".../Terminal.app/Contents/MacOS/Terminal"), or `None`
    /// once the process is gone.
    pub(super) fn process_name(pid: i32) -> Option<String> {
        let mut buffer = vec![0u8; PROC_PIDPATH_MAX];
        // SAFETY: the buffer is writable for its whole length.
        let len = unsafe { proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
        if len <= 0 {
            return None;
        }
        buffer.truncate(len as usize);
        let path = String::from_utf8_lossy(&buffer);
        Some(path.rsplit('/').next().unwrap_or(&path).to_string())
    }

    #[cfg(test)]
    mod tests {
        use std::process::Command;

        use super::*;

        fn session(pairs: &[(&'static str, CFType)]) -> CFType {
            let pairs: Vec<(CFString, CFType)> = pairs
                .iter()
                .map(|(k, v)| (CFString::from_static_string(k), v.clone()))
                .collect();
            CFDictionary::from_CFType_pairs(&pairs).as_CFType()
        }

        #[test]
        fn the_pid_comes_from_the_first_session_that_has_one() {
            let user = |name| CFString::from_static_string(name).as_CFType();
            let pid = |n: i32| CFNumber::from(n).as_CFType();
            let users = CFArray::from_CFTypes(&[
                session(&[("kCGSSessionUserNameKey", user("other"))]),
                session(&[
                    ("kCGSSessionUserNameKey", user("me")),
                    ("kCGSSessionSecureInputPID", pid(412)),
                ]),
                session(&[("kCGSSessionSecureInputPID", pid(7))]),
            ]);
            assert_eq!(secure_input_pid(&users.as_CFType()), Some(412));

            let none = CFArray::from_CFTypes(&[session(&[("kCGSSessionUserNameKey", user("me"))])]);
            assert_eq!(
                secure_input_pid(&none.as_CFType()),
                None,
                "아무도 쥐지 않음"
            );
            assert_eq!(secure_input_pid(&user("me")), None, "배열이 아님");
        }

        #[test]
        fn a_process_is_named_by_its_binary_until_it_is_gone() {
            let me = std::env::current_exe().unwrap();
            assert_eq!(
                process_name(std::process::id() as i32).as_deref(),
                me.file_name().and_then(|n| n.to_str())
            );
            // loginwindow 처럼 다른 사용자(root)의 프로세스도 이름이 나와야 한다.
            assert_eq!(process_name(1).as_deref(), Some("launchd"));

            let mut child = Command::new("/usr/bin/true").spawn().unwrap();
            let pid = child.id() as i32;
            child.wait().unwrap();
            assert_eq!(process_name(pid), None);
        }

        #[link(name = "Carbon", kind = "framework")]
        extern "C" {
            fn EnableSecureEventInput() -> i32;
            fn DisableSecureEventInput() -> i32;
        }

        /// Turns Secure Input on for the whole session for a moment, so it is not run by default:
        /// `cargo test -p talkloft-platform --lib secure_input -- --ignored`.
        #[test]
        #[ignore = "turns Secure Input on for the whole login session"]
        fn the_lookup_agrees_with_ioreg_and_ps() {
            unsafe { EnableSecureEventInput() };
            let found = lookup_culprit();
            let ioreg = Command::new("ioreg")
                .args(["-d", "1", "-l", "-w", "0"])
                .output()
                .unwrap();
            unsafe { DisableSecureEventInput() };

            let text = String::from_utf8_lossy(&ioreg.stdout);
            let pid: i32 = text
                .split("\"kCGSSessionSecureInputPID\"=")
                .nth(1)
                .expect("ioreg 에 쥔 pid 가 있다")
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse()
                .unwrap();
            let ps = Command::new("ps")
                .args(["-o", "comm=", "-p", &pid.to_string()])
                .output()
                .unwrap();
            let comm = String::from_utf8_lossy(&ps.stdout);
            let name = comm.trim().rsplit('/').next().unwrap().to_string();
            assert_eq!(found, Some(Culprit { pid, name }));
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::Culprit;

    pub fn is_enabled() -> bool {
        false
    }

    pub fn lookup_culprit() -> Option<Culprit> {
        None
    }
}

#[cfg(test)]
mod tests {
    use handy_keys::{Key, Modifiers};
    use talkloft_config::{FileKind, HotkeyOrigin, KeyPath};

    use super::*;
    use crate::hotkey::KeyEdge;

    fn binding(action: HotkeyAction, keys: &str) -> RegisteredHotkey {
        RegisteredHotkey {
            action,
            keys: keys.into(),
            mode: HotkeyMode::PushToTalk,
            origin: HotkeyOrigin {
                file: FileKind::Config,
                path: KeyPath::root().key("hotkeys"),
            },
        }
    }

    fn plan(keys: &str) -> ShadowPlan {
        plan_fallback_binding(&binding(HotkeyAction::Record, keys), Platform::MacOs)
    }

    #[test]
    fn modifier_only_and_mouse_bindings_are_immune() {
        assert_eq!(plan("right_option"), ShadowPlan::Immune);
        assert_eq!(plan("mouse4"), ShadowPlan::Immune);
    }

    #[test]
    fn keyed_bindings_get_a_carbon_shadow() {
        let ShadowPlan::Shadow { shadow, degraded } = plan("ctrl+alt+space") else {
            panic!("shadow expected");
        };
        assert!(!degraded);
        assert_eq!(
            shadow.hotkey,
            Hotkey::new(Modifiers::CTRL | Modifiers::OPT, Key::Space).unwrap()
        );
        assert_eq!(shadow.accelerator, shadow.hotkey.to_handy_string());
        assert_eq!(shadow.mode, HotkeyMode::PushToTalk);
    }

    #[test]
    fn side_specific_modifiers_widen_and_degrade() {
        let ShadowPlan::Shadow { shadow, degraded } = plan("right_cmd+e") else {
            panic!("shadow expected");
        };
        assert!(degraded);
        assert_eq!(shadow.hotkey, Hotkey::new(Modifiers::CMD, Key::E).unwrap());
    }

    #[test]
    fn fn_and_unparseable_bindings_are_uncovered() {
        assert_eq!(plan("fn+e"), ShadowPlan::Uncovered);
        assert_eq!(plan("hyper+e"), ShadowPlan::Uncovered);
    }

    #[test]
    fn tracker_promotes_to_sustained_after_three_seconds() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut tracker = SustainTracker::default();
        assert_eq!(tracker.observe(false, ms(0)), []);
        assert_eq!(
            tracker.observe(true, ms(1000)),
            [SecureInputChange::Enabled]
        );
        assert_eq!(tracker.observe(true, ms(3999)), []);
        assert!(!tracker.is_sustained());
        assert_eq!(
            tracker.observe(true, ms(4000)),
            [SecureInputChange::BecameSustained]
        );
        assert_eq!(tracker.observe(true, ms(5000)), []);
        assert_eq!(
            tracker.observe(false, ms(6000)),
            [SecureInputChange::Disabled, SecureInputChange::SustainEnded]
        );
        assert!(!tracker.is_sustained());
    }

    #[test]
    fn momentary_secure_input_never_sustains() {
        let t0 = Instant::now();
        let mut tracker = SustainTracker::default();
        tracker.observe(true, t0);
        assert_eq!(
            tracker.observe(false, t0 + Duration::from_secs(1)),
            [SecureInputChange::Disabled]
        );
        // 다시 켜지면 시간을 처음부터 잰다.
        tracker.observe(true, t0 + Duration::from_secs(2));
        assert_eq!(tracker.observe(true, t0 + Duration::from_secs(4)), []);
    }

    fn culprit(pid: i32, name: &str) -> Option<Culprit> {
        Some(Culprit {
            pid,
            name: name.into(),
        })
    }

    #[test]
    fn a_new_holder_while_enabled_replaces_the_old_name() {
        let mut watch = HolderWatch::default();
        let enabled = watch.events(vec![SecureInputChange::Enabled], true, || {
            culprit(1, "Terminal")
        });
        assert_eq!(
            enabled,
            [SecureInputEvent {
                change: SecureInputChange::Enabled,
                culprit: culprit(1, "Terminal"),
            }],
            "켜진 순간 찾은 이름은 한 번만 찾는다"
        );
        assert_eq!(
            watch.events(vec![], true, || culprit(1, "Terminal")),
            [],
            "같은 앱이면 알리지 않는다"
        );
        assert_eq!(
            watch.events(vec![SecureInputChange::BecameSustained], true, || {
                culprit(2, "1Password")
            }),
            [
                SecureInputEvent {
                    change: SecureInputChange::BecameSustained,
                    culprit: None,
                },
                SecureInputEvent {
                    change: SecureInputChange::HolderChanged,
                    culprit: culprit(2, "1Password"),
                },
            ]
        );
        assert_eq!(
            watch.events(vec![], true, || None),
            [SecureInputEvent {
                change: SecureInputChange::HolderChanged,
                culprit: None,
            }],
            "쥔 앱을 못 찾게 되면 옛 이름을 지운다"
        );
    }

    #[test]
    fn a_disabled_secure_input_is_not_looked_up() {
        let mut watch = HolderWatch::default();
        watch.events(vec![SecureInputChange::Enabled], true, || {
            culprit(1, "Terminal")
        });
        let mut lookups = 0;
        let events = watch.events(vec![SecureInputChange::Disabled], false, || {
            lookups += 1;
            culprit(1, "Terminal")
        });
        assert_eq!(lookups, 0);
        assert_eq!(
            events,
            [SecureInputEvent {
                change: SecureInputChange::Disabled,
                culprit: None,
            }]
        );
        // 다시 켜지면 같은 앱이어도 이름을 실어 보낸다.
        assert_eq!(
            watch.events(vec![SecureInputChange::Enabled], true, || {
                culprit(1, "Terminal")
            })[0]
                .culprit,
            culprit(1, "Terminal")
        );
    }

    #[derive(Default)]
    struct FakeCarbon {
        live: Vec<ShadowBinding>,
        registrations: usize,
        refuse: Vec<String>,
    }

    impl FallbackRegistrar for FakeCarbon {
        fn register(&mut self, shadow: &ShadowBinding) -> Result<(), String> {
            if self.refuse.contains(&shadow.accelerator) {
                return Err("refused".into());
            }
            self.registrations += 1;
            self.live.push(shadow.clone());
            Ok(())
        }

        fn unregister(&mut self, shadow: &ShadowBinding) -> Result<(), String> {
            self.live.retain(|s| s != shadow);
            Ok(())
        }
    }

    fn bindings() -> Vec<RegisteredHotkey> {
        vec![
            binding(HotkeyAction::Record, "right_option"),
            binding(HotkeyAction::Cancel, "escape"),
            binding(HotkeyAction::PasteLast, "ctrl+alt+v"),
            binding(HotkeyAction::Profile("en".into()), "right_cmd+e"),
            binding(HotkeyAction::FixLast, "fn+f"),
        ]
    }

    fn actions(shadows: &[ShadowBinding]) -> Vec<HotkeyAction> {
        shadows.iter().map(|s| s.action.clone()).collect()
    }

    #[test]
    fn nothing_is_shadowed_until_sustained() {
        let mut fallback = SecureInputFallback::new(FakeCarbon::default(), Platform::MacOs);
        fallback.set_bindings(bindings(), Instant::now());
        assert!(fallback.registrar().live.is_empty());
        assert!(!fallback.fallback_active());
        assert!(!fallback.report().warning_active());
    }

    #[test]
    fn sustained_secure_input_shadows_keyed_bindings_but_not_cancel_while_idle() {
        let mut fallback = SecureInputFallback::new(FakeCarbon::default(), Platform::MacOs);
        fallback.set_bindings(bindings(), Instant::now());
        fallback.set_sustained(true, Instant::now());
        assert_eq!(
            actions(&fallback.registrar().live),
            [HotkeyAction::PasteLast, HotkeyAction::Profile("en".into())]
        );
        let report = fallback.report();
        assert_eq!(report.covered, [HotkeyAction::PasteLast]);
        assert_eq!(report.degraded, [HotkeyAction::Profile("en".into())]);
        assert_eq!(report.uncovered, [HotkeyAction::FixLast]);
        assert!(report.warning_active());
    }

    #[test]
    fn cancel_is_shadowed_only_while_requested() {
        let mut fallback = SecureInputFallback::new(FakeCarbon::default(), Platform::MacOs);
        fallback.set_bindings(bindings(), Instant::now());
        fallback.set_sustained(true, Instant::now());
        fallback.set_busy(HotkeyBusy::Recording, Instant::now());
        assert!(actions(&fallback.registrar().live).contains(&HotkeyAction::Cancel));
        fallback.set_busy(HotkeyBusy::Idle, Instant::now());
        assert!(!actions(&fallback.registrar().live).contains(&HotkeyAction::Cancel));
    }

    #[test]
    fn preview_tab_is_shadowed_only_while_requested() {
        let mut fallback = SecureInputFallback::new(FakeCarbon::default(), Platform::MacOs);
        let mut list = bindings();
        list.push(binding(HotkeyAction::Preview, "tab"));
        fallback.set_bindings(list, Instant::now());
        fallback.set_sustained(true, Instant::now());
        assert!(!actions(&fallback.registrar().live).contains(&HotkeyAction::Preview));
        fallback.set_busy(HotkeyBusy::Recording, Instant::now());
        assert!(actions(&fallback.registrar().live).contains(&HotkeyAction::Preview));
        // 처리 중에는 `cancel` 만 남는다.
        fallback.set_busy(HotkeyBusy::CancelOnly, Instant::now());
        let live = actions(&fallback.registrar().live);
        assert!(live.contains(&HotkeyAction::Cancel));
        assert!(!live.contains(&HotkeyAction::Preview));
    }

    /// talkloft D-59: while only the preview panel is open, Cancel is shadowed but `Tab` is not.
    #[test]
    fn only_cancel_is_shadowed_while_only_the_panel_is_open() {
        let mut fallback = SecureInputFallback::new(FakeCarbon::default(), Platform::MacOs);
        let mut list = bindings();
        list.push(binding(HotkeyAction::Preview, "tab"));
        fallback.set_bindings(list, Instant::now());
        fallback.set_sustained(true, Instant::now());
        fallback.set_busy(HotkeyBusy::CancelOnly, Instant::now());
        let live = actions(&fallback.registrar().live);
        assert!(live.contains(&HotkeyAction::Cancel));
        assert!(!live.contains(&HotkeyAction::Preview));
    }

    #[test]
    fn reconcile_keeps_unchanged_shadows_registered() {
        // Carbon은 누름을 받은 등록에만 뗌을 보낸다. 눌린 채로 다시 등록하면 뗌을 잃는다(Handy #1999).
        let mut fallback = SecureInputFallback::new(FakeCarbon::default(), Platform::MacOs);
        fallback.set_bindings(bindings(), Instant::now());
        fallback.set_sustained(true, Instant::now());
        let before = fallback.registrar().registrations;
        fallback.set_busy(HotkeyBusy::Recording, Instant::now());
        assert_eq!(
            fallback.registrar().registrations,
            before + 1,
            "cancel만 새로 등록"
        );
        fallback.reconcile(Instant::now());
        assert_eq!(fallback.registrar().registrations, before + 1);
    }

    #[test]
    fn sustain_end_unregisters_everything() {
        let mut fallback = SecureInputFallback::new(FakeCarbon::default(), Platform::MacOs);
        fallback.set_bindings(bindings(), Instant::now());
        fallback.set_sustained(true, Instant::now());
        fallback.set_sustained(false, Instant::now());
        assert!(fallback.registrar().live.is_empty());
        assert_eq!(*fallback.report(), FallbackReport::default());
    }

    fn shadow_of(
        fallback: &SecureInputFallback<FakeCarbon>,
        action: HotkeyAction,
    ) -> ShadowBinding {
        fallback
            .registrar()
            .live
            .iter()
            .find(|s| s.action == action)
            .cloned()
            .expect("shadow registered")
    }

    #[test]
    fn a_held_shadow_outlives_secure_input_until_released() {
        // handy-keys는 자기가 본 누름에만 뗌을 보낸다. 대체 경로로 누른 채 Secure Input이 꺼질 때 대체 등록을
        // 내리면 뗌이 어디에도 오지 않아 push-to-talk 녹음이 끝나지 않는다.
        let mut fallback = SecureInputFallback::new(FakeCarbon::default(), Platform::MacOs);
        fallback.set_bindings(
            vec![binding(HotkeyAction::Record, "ctrl+alt+space")],
            Instant::now(),
        );
        fallback.set_sustained(true, Instant::now());
        let shadow = shadow_of(&fallback, HotkeyAction::Record);
        fallback.note_edge(&shadow, KeyEdge::Pressed, Instant::now());

        fallback.set_sustained(false, Instant::now());
        assert_eq!(
            actions(&fallback.registrar().live),
            [HotkeyAction::Record],
            "눌린 동안은 남긴다"
        );
        assert_eq!(
            *fallback.report(),
            FallbackReport::default(),
            "남긴 등록은 경고에 넣지 않는다"
        );

        fallback.note_edge(&shadow, KeyEdge::Released, Instant::now());
        assert!(fallback.registrar().live.is_empty(), "떼면 내린다");
        assert!(!fallback.fallback_active());
    }

    #[test]
    fn a_press_between_a_release_and_its_late_note_keeps_the_shadow() {
        // 앱은 누름을 바로 적고 뗌은 콜백이 끝난 뒤에 적는다. 그 사이 같은 키를 다시 누르면 첫 뗌이 늦게 적힐 때
        // 등록을 내려, 두 번째 누름의 뗌이 어디에도 오지 않는다.
        let mut fallback = SecureInputFallback::new(FakeCarbon::default(), Platform::MacOs);
        fallback.set_bindings(
            vec![binding(HotkeyAction::Record, "ctrl+alt+space")],
            Instant::now(),
        );
        fallback.set_sustained(true, Instant::now());
        let shadow = shadow_of(&fallback, HotkeyAction::Record);
        fallback.note_edge(&shadow, KeyEdge::Pressed, Instant::now());
        fallback.set_sustained(false, Instant::now());

        // 첫 뗌(아직 적히지 않음) 뒤 다시 누름이 먼저 적히고, 그다음 첫 뗌이 적힌다.
        fallback.note_edge(&shadow, KeyEdge::Pressed, Instant::now());
        fallback.note_edge(&shadow, KeyEdge::Released, Instant::now());
        assert_eq!(
            actions(&fallback.registrar().live),
            [HotkeyAction::Record],
            "두 번째 누름의 뗌을 기다린다"
        );

        fallback.note_edge(&shadow, KeyEdge::Released, Instant::now());
        assert!(fallback.registrar().live.is_empty(), "마지막 뗌에 내린다");
    }

    #[test]
    fn a_held_shadow_is_not_registered_twice_when_secure_input_returns() {
        let mut fallback = SecureInputFallback::new(FakeCarbon::default(), Platform::MacOs);
        fallback.set_bindings(
            vec![binding(HotkeyAction::Record, "ctrl+alt+space")],
            Instant::now(),
        );
        fallback.set_sustained(true, Instant::now());
        let shadow = shadow_of(&fallback, HotkeyAction::Record);
        fallback.note_edge(&shadow, KeyEdge::Pressed, Instant::now());
        fallback.set_sustained(false, Instant::now());
        let before = fallback.registrar().registrations;

        fallback.set_sustained(true, Instant::now());
        assert_eq!(
            fallback.registrar().registrations,
            before,
            "다시 등록하지 않는다"
        );
        fallback.note_edge(&shadow, KeyEdge::Released, Instant::now());
        assert_eq!(
            actions(&fallback.registrar().live),
            [HotkeyAction::Record],
            "Secure Input이 다시 켜졌으니 남긴다"
        );
        assert_eq!(fallback.report().covered, [HotkeyAction::Record]);
    }

    #[test]
    fn a_released_shadow_is_dropped_at_once_after_secure_input_ends() {
        let mut fallback = SecureInputFallback::new(FakeCarbon::default(), Platform::MacOs);
        fallback.set_bindings(
            vec![binding(HotkeyAction::Record, "ctrl+alt+space")],
            Instant::now(),
        );
        fallback.set_sustained(true, Instant::now());
        let shadow = shadow_of(&fallback, HotkeyAction::Record);
        fallback.note_edge(&shadow, KeyEdge::Pressed, Instant::now());
        fallback.note_edge(&shadow, KeyEdge::Released, Instant::now());
        fallback.set_sustained(false, Instant::now());
        assert!(fallback.registrar().live.is_empty());
    }

    /// Secure Input 중에 녹음하며 `Enter`(`Finish`)를 누른 채인 대체 등록.
    fn holding_enter(t0: Instant) -> (SecureInputFallback<FakeCarbon>, ShadowBinding) {
        let mut fallback = SecureInputFallback::new(FakeCarbon::default(), Platform::MacOs);
        let mut list = bindings();
        list.push(binding(HotkeyAction::Finish, "enter"));
        fallback.set_bindings(list, t0);
        fallback.set_sustained(true, t0);
        fallback.set_busy(HotkeyBusy::Recording, t0);
        let enter = shadow_of(&fallback, HotkeyAction::Finish);
        fallback.note_edge(&enter, KeyEdge::Pressed, t0);
        assert_eq!(fallback.sweep_due(), None, "녹음 중에는 쓰는 키다");
        (fallback, enter)
    }

    fn enter_is_live(fallback: &SecureInputFallback<FakeCarbon>) -> bool {
        actions(&fallback.registrar().live).contains(&HotkeyAction::Finish)
    }

    /// 뗌 알림을 잃어도 `Enter` 가 모든 앱에서 막힌 채 남지 않는다.
    #[test]
    fn a_held_busy_shadow_is_dropped_after_two_seconds() {
        let t0 = Instant::now();
        let (mut fallback, enter) = holding_enter(t0);
        // 누른 지 오래여도 2초는 필요 없어진 때부터 센다.
        let at = t0 + Duration::from_secs(5);
        fallback.set_busy(HotkeyBusy::CancelOnly, at);
        assert!(enter_is_live(&fallback), "눌린 동안은 남긴다");
        assert_eq!(fallback.sweep_due(), Some(at + HELD_KEY_LIMIT));

        fallback.sweep(at + Duration::from_millis(1900));
        assert!(enter_is_live(&fallback));
        fallback.sweep(at + Duration::from_secs(2));
        assert!(!enter_is_live(&fallback));
        assert_eq!(fallback.sweep_due(), None);
        // 늦게 온 뗌은 아무 일도 하지 않고, 다음 녹음은 새로 등록한다.
        fallback.note_edge(&enter, KeyEdge::Released, at + Duration::from_secs(3));
        fallback.set_busy(HotkeyBusy::Recording, at + Duration::from_secs(4));
        assert!(enter_is_live(&fallback));
    }

    /// Secure Input 이 풀려 남은 것도 같고, 그 뒤의 다른 변화가 2초를 늘리지 않는다.
    #[test]
    fn the_limit_also_holds_after_secure_input_ends() {
        let t0 = Instant::now();
        let (mut fallback, _) = holding_enter(t0);
        fallback.set_sustained(false, t0);
        fallback.set_busy(HotkeyBusy::Idle, t0 + Duration::from_millis(500));
        fallback.set_bindings(bindings(), t0 + Duration::from_millis(1500));
        assert!(enter_is_live(&fallback));
        assert_eq!(fallback.sweep_due(), Some(t0 + HELD_KEY_LIMIT));
        fallback.sweep(t0 + HELD_KEY_LIMIT);
        assert!(fallback.registrar().live.is_empty());
    }

    #[test]
    fn a_held_busy_shadow_is_dropped_on_release_before_the_limit() {
        let t0 = Instant::now();
        let (mut fallback, enter) = holding_enter(t0);
        fallback.set_busy(HotkeyBusy::Idle, t0);
        fallback.note_edge(&enter, KeyEdge::Released, t0 + Duration::from_millis(100));
        assert!(!enter_is_live(&fallback));
        assert_eq!(fallback.sweep_due(), None);
    }

    /// 남아 있는 동안 다음 녹음이 다시 쓰면 한도를 거두고, 다음에 필요 없어질 때 새로 센다.
    #[test]
    fn a_lingering_busy_shadow_is_reused_by_the_next_recording() {
        let t0 = Instant::now();
        let (mut fallback, _) = holding_enter(t0);
        let registrations = fallback.registrar().registrations;
        fallback.set_busy(HotkeyBusy::CancelOnly, t0);
        fallback.set_busy(HotkeyBusy::Recording, t0 + Duration::from_secs(1));
        assert_eq!(fallback.sweep_due(), None);
        fallback.sweep(t0 + Duration::from_secs(10));
        assert!(enter_is_live(&fallback));
        assert_eq!(fallback.registrar().registrations, registrations);

        let again = t0 + Duration::from_secs(20);
        fallback.set_busy(HotkeyBusy::CancelOnly, again);
        assert_eq!(fallback.sweep_due(), Some(again + HELD_KEY_LIMIT));
    }

    /// 녹음 단축키는 오래 누르는 것이 정상이라 한도가 없다.
    #[test]
    fn a_held_record_shadow_has_no_limit() {
        let t0 = Instant::now();
        let mut fallback = SecureInputFallback::new(FakeCarbon::default(), Platform::MacOs);
        fallback.set_bindings(vec![binding(HotkeyAction::Record, "ctrl+alt+space")], t0);
        fallback.set_sustained(true, t0);
        let shadow = shadow_of(&fallback, HotkeyAction::Record);
        fallback.note_edge(&shadow, KeyEdge::Pressed, t0);
        fallback.set_sustained(false, t0);
        assert_eq!(fallback.sweep_due(), None);
        fallback.sweep(t0 + Duration::from_secs(60));
        assert_eq!(actions(&fallback.registrar().live), [HotkeyAction::Record]);
    }

    #[test]
    fn refused_shadow_is_uncovered() {
        let carbon = FakeCarbon {
            refuse: vec![Hotkey::new(Modifiers::CTRL | Modifiers::OPT, Key::V)
                .unwrap()
                .to_handy_string()],
            ..FakeCarbon::default()
        };
        let mut fallback = SecureInputFallback::new(carbon, Platform::MacOs);
        fallback.set_bindings(bindings(), Instant::now());
        fallback.set_sustained(true, Instant::now());
        assert!(fallback
            .report()
            .uncovered
            .contains(&HotkeyAction::PasteLast));
    }
}
