//! 권한 확인(text-insertion.md 「권한과 Secure Input」, onboarding.md 「권한 (macOS)」).
//!
//! 여기 있는 확인 함수는 읽기만 한다. 권한 요청 창을 띄우는 API(`AXIsProcessTrustedWithOptions`의
//! 프롬프트, `AVCaptureDevice requestAccess`)는 확인 함수에서 부르지 않는다 — 언제 물을지는 첫 실행 안내가 정한다.
//! 마이크 요청 창은 [`request_microphone`] 만 띄우고, 그것은 첫 실행 안내(권한 단계의 「권한 요청」, 그 단계를
//! 건너뛰고 온 음량 확인)에서만 부른다.
//!
//! 예외 하나: 접근성 판정의 이벤트 탭 시험([`accessibility_granted`])은 권한이 없을 때 접근성 요청 창을 띄울 수
//! 있다(Apple 개발자 포럼 122492 의 사용자 보고: 능동 탭은 접근성, 듣기 전용 탭은 입력 모니터링 요청이 뜬다.
//! 실증하지 못했다). 그래서 이 실행에서 사람이 접근성 「시스템 설정 열기」를 누른 뒤에만 탭을 만든다 — 창이
//! 뜨더라도 사람이 권한을 켜러 가는 순간에만 뜨고, 앱을 켜자마자는 뜨지 않는다.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{mpsc, Mutex, PoisonError};
use std::time::Duration;

/// 이 실행에서 [`open_accessibility_settings`] 를 불렀다. 그 뒤로만 탭 시험을 한다(머리 주석).
static ACCESSIBILITY_SETTINGS_OPENED: AtomicBool = AtomicBool::new(false);

/// 이 실행에서 [`request_microphone`] 이 받은 답. 0 없음, 1 허용, 2 거부.
static MICROPHONE_ANSWER: AtomicU8 = AtomicU8::new(0);

/// 요청은 한 번에 하나다([`request_alone`]).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
static MICROPHONE_REQUEST: Mutex<()> = Mutex::new(());

/// 요청 창 앞에서 사람이 고르기를 기다리는 시간. 넘으면 지금 상태를 다시 읽어 돌려준다 — 창은 그대로 떠 있고, 그 뒤에
/// 고른 것은 1초 읽기가 알아챈다. 사람이 안내 문구를 읽고 고르기에 넉넉하게 잡았다(실측 아님).
pub const MICROPHONE_REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// 권한 하나의 상태.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionState {
    Granted,
    Denied,
    /// 아직 묻지 않았다(macOS 마이크).
    NotDetermined,
    /// 기기 관리 정책 등으로 사용자가 바꿀 수 없다(macOS 마이크).
    Restricted,
    /// 이 OS에는 그런 권한이 없다.
    NotRequired,
    /// 이 OS에서는 미리 알 수 없다. 장치를 열 때 실패로 드러난다(Windows 마이크 개인정보 설정).
    Unknown,
}

/// 첫 실행 안내와 진단 정보 내보내기(logging.md 「권한 상태」)에 쓰는 권한 상태.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermissionStatus {
    /// 단축키·붙여넣기·창 제목에 필요하다(macOS).
    pub accessibility: PermissionState,
    pub microphone: PermissionState,
}

/// 지금 권한 상태를 읽는다. 요청 창을 띄우지 않는다.
pub fn check_permissions() -> PermissionStatus {
    PermissionStatus {
        accessibility: if cfg!(target_os = "macos") {
            if accessibility_granted() {
                PermissionState::Granted
            } else {
                PermissionState::Denied
            }
        } else {
            PermissionState::NotRequired
        },
        microphone: microphone_state(),
    }
}

/// 권한 상태 표시·준비 상태·단축키 다시 등록에 쓰는 접근성 판정. macOS가 아니면 늘 `true`.
///
/// `AXIsProcessTrusted()` 가 거짓이고 이 실행에서 접근성 설정 화면을 열었으면 이벤트 탭을 만들어 한 번 더 본다.
/// 실행 중에 시스템 설정에서 켠 권한을 `AXIsProcessTrusted()` 가 그 프로세스에 반영하지 않는 일이 있어서다(Darwin
/// 27 에서 4분 넘게 거짓, 다시 켜자 바로 참). 탭 생성은 만들 때마다 권한을 다시 묻는다고 알려져 있다(Apple 개발자
/// 포럼 727984: 「재시작 없이 바뀐 권한을 알아내는 믿을 만한 방법은 CGEventTapCreate 가 NULL 인지 보는 것뿐」).
/// 실행 중에 켠 권한이 이 길로 잡히는지는 사람이 확인한다(manual-check.md).
///
/// 이것이 참이어도 키 보내기가 먹는다는 뜻은 아니다 — 키를 보낼지는 [`accessibility_trusted_by_ax`] 로 정한다.
pub fn accessibility_granted() -> bool {
    #[cfg(target_os = "macos")]
    {
        trusted(
            handy_keys::check_accessibility,
            ACCESSIBILITY_SETTINGS_OPENED.load(Ordering::Relaxed),
            macos::event_tap_allowed,
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// `AXIsProcessTrusted()` 만 본 접근성 판정(탭 시험 없음). 붙여넣기 키 보내기에 쓴다 — 탭은 되는데 이것이 거짓인
/// 상태에서 `CGEventPost` 가 먹는지 확인한 적이 없다. macOS가 아니면 늘 `true`.
pub fn accessibility_trusted_by_ax() -> bool {
    #[cfg(target_os = "macos")]
    {
        handy_keys::check_accessibility()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// 1초마다 불리므로 탭 시험은 `ax` 가 거짓일 때만, 그리고 설정 화면을 연 뒤에만 한다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn trusted(ax: impl FnOnce() -> bool, settings_opened: bool, probe: impl FnOnce() -> bool) -> bool {
    ax() || (settings_opened && probe())
}

/// 시스템 설정의 접근성 화면을 연다(macOS). 다른 OS에서는 아무것도 하지 않는다.
pub fn open_accessibility_settings() -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        mark_opened_then(handy_keys::open_accessibility_settings)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}

/// 여는 데 실패해도 표시는 남긴다. 사람은 이미 권한을 켜러 가려 했다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn mark_opened_then(open: impl FnOnce() -> std::io::Result<()>) -> std::io::Result<()> {
    ACCESSIBILITY_SETTINGS_OPENED.store(true, Ordering::Relaxed);
    open()
}

/// 마이크 개인정보 설정 화면을 연다.
pub fn open_microphone_settings() -> std::io::Result<()> {
    let target = if cfg!(target_os = "macos") {
        "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
    } else if cfg!(windows) {
        "ms-settings:privacy-microphone"
    } else {
        return Ok(());
    };
    open_url(target)
}

/// 시스템 설정 화면이나 주소를 OS 기본 처리기(macOS `open`, Windows `start`)로 연다. 부르는 쪽이 고정된 대상만 넘긴다 —
/// 화면에서 받은 임의 문자열을 넘기지 않는다(Windows 는 `cmd` 를 거친다).
pub fn open_url(target: &str) -> std::io::Result<()> {
    let mut command = if cfg!(windows) {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", "", target]);
        c
    } else {
        let mut c = std::process::Command::new("open");
        c.arg(target);
        c
    };
    command.spawn()?.wait()?;
    Ok(())
}

/// 마이크 권한을 묻는다(macOS 시스템 요청 창, `AVCaptureDevice requestAccessForMediaType:`). 아직 묻지 않았을 때만
/// 묻고, 이미 정해졌으면 지금 상태를 바로 돌려준다. 사람이 고르거나 [`MICROPHONE_REQUEST_TIMEOUT`] 이 지날 때까지
/// 이 스레드를 막는다. 다른 OS에서는 묻지 않고 지금 상태를 돌려준다.
///
/// 마이크를 열어(CoreAudio) 띄운 요청 창으로 허용하면, 그 실행의 `authorizationStatusForMediaType:` 이 「아직 묻지
/// 않음」에 머물렀다(Darwin 27, 개발 빌드). 이 API 로 물으면 같은 프레임워크가 답을 받는다. 그래도 읽기가 따라오지
/// 않으면 받은 답을 이 실행의 상태로 쓴다([`with_answer`]).
pub fn request_microphone() -> PermissionState {
    #[cfg(target_os = "macos")]
    {
        request_alone(
            &MICROPHONE_REQUEST,
            || {
                request_with(
                    microphone_state,
                    macos::has_microphone_usage_description(),
                    macos::request_microphone_access,
                    MICROPHONE_REQUEST_TIMEOUT,
                )
            },
            |state| {
                let answer = match state {
                    PermissionState::Granted => 1,
                    PermissionState::Denied => 2,
                    _ => 0,
                };
                if answer != 0 {
                    MICROPHONE_ANSWER.store(answer, Ordering::Relaxed);
                }
            },
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        microphone_state()
    }
}

/// 도는 요청이 있으면 그것이 끝나고 답을 남길 때까지 기다린 뒤 `request` 를 부른다. 그때는 이미 정해졌거나 받은 답이
/// 있어 묻지 않고 같은 답을 돌려준다. 요청 창이 떠 있는 동안 단계를 넘기면 음량 확인이 다시 부르고, 개발 실행의
/// StrictMode 도 화면 효과를 두 번 돌린다 — 그때 요청 API 를 한 번 더 부르지 않는다. 앞 요청이 시간 제한으로 끝났으면
/// 아직 묻지 않음이라 다시 묻는다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn request_alone(
    lock: &Mutex<()>,
    request: impl FnOnce() -> PermissionState,
    remember: impl FnOnce(PermissionState),
) -> PermissionState {
    let _alone = lock.lock().unwrap_or_else(PoisonError::into_inner);
    let state = request();
    remember(state);
    state
}

/// `ask` 는 답을 보낼 쪽을 받아 요청을 시작하고 바로 돌아온다. 답은 아무 스레드에서나 온다(Apple 문서: 완료 처리기는
/// 메인 큐가 아닐 수 있다). 사용 문구가 없으면 묻지 않는다 — 요청 API 가 예외를 던지고, 예외는 Rust 로 넘어오면
/// 프로세스를 끝낸다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn request_with(
    read: impl Fn() -> PermissionState,
    has_usage_description: bool,
    ask: impl FnOnce(mpsc::Sender<bool>),
    timeout: Duration,
) -> PermissionState {
    let state = read();
    if state != PermissionState::NotDetermined {
        tracing::debug!(state = ?state, "microphone already determined; not requesting");
        return state;
    }
    if !has_usage_description {
        tracing::warn!("NSMicrophoneUsageDescription missing; not requesting microphone access");
        return state;
    }
    let (reply, answer) = mpsc::channel();
    ask(reply);
    // 이 두 줄은 요청 창으로 실제로 물었을 때만 남는다(manual-check.md 「권한 (마이크 요청)」이 센다).
    match answer.recv_timeout(timeout) {
        Ok(granted) => {
            let state = if granted {
                PermissionState::Granted
            } else {
                PermissionState::Denied
            };
            tracing::info!(state = ?state, "microphone request answered");
            state
        }
        Err(_) => {
            let state = read();
            tracing::info!(state = ?state, "microphone request timed out");
            state
        }
    }
}

/// 읽은 값이 「아직 묻지 않음」인데 이 실행에서 요청의 답을 받았으면 그 답. 읽은 값이 정해져 있으면 그것을 따른다
/// — 사람이 실행 중에 시스템 설정에서 바꾼 것이다.
fn with_answer(read: PermissionState, answer: Option<PermissionState>) -> PermissionState {
    match (read, answer) {
        (PermissionState::NotDetermined, Some(answer)) => answer,
        _ => read,
    }
}

fn microphone_state() -> PermissionState {
    let answer = match MICROPHONE_ANSWER.load(Ordering::Relaxed) {
        1 => Some(PermissionState::Granted),
        2 => Some(PermissionState::Denied),
        _ => None,
    };
    with_answer(read_microphone_state(), answer)
}

#[cfg(target_os = "macos")]
fn read_microphone_state() -> PermissionState {
    use objc2::msg_send;
    use objc2::runtime::AnyClass;
    use objc2_foundation::NSInteger;

    let Some(class) = AnyClass::get(c"AVCaptureDevice") else {
        return PermissionState::Unknown;
    };
    // SAFETY: `authorizationStatusForMediaType:` is a class method taking an AVMediaType
    // (NSString) and returning AVAuthorizationStatus (NSInteger). It only reads state.
    let status: NSInteger =
        unsafe { msg_send![class, authorizationStatusForMediaType: macos::AVMediaTypeAudio] };
    match status {
        0 => PermissionState::NotDetermined,
        1 => PermissionState::Restricted,
        2 => PermissionState::Denied,
        3 => PermissionState::Granted,
        _ => PermissionState::Unknown,
    }
}

#[cfg(not(target_os = "macos"))]
fn read_microphone_state() -> PermissionState {
    PermissionState::Unknown
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::c_void;
    use std::sync::mpsc;

    use block2::RcBlock;
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, Bool};
    use objc2_foundation::{NSBundle, NSString};

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        pub(super) static AVMediaTypeAudio: &'static NSString;
    }

    /// 앱의 Info.plist(번들이 아니면 실행 파일에 넣은 것)에 마이크 사용 문구가 있는가.
    pub(super) fn has_microphone_usage_description() -> bool {
        let key = NSString::from_str("NSMicrophoneUsageDescription");
        NSBundle::mainBundle()
            .objectForInfoDictionaryKey(&key)
            .is_some()
    }

    /// 요청을 시작하고 바로 돌아온다. 답은 `reply` 로 온다. 클래스가 없으면 `reply` 를 버려 기다리는 쪽이 바로
    /// 다시 읽게 한다.
    pub(super) fn request_microphone_access(reply: mpsc::Sender<bool>) {
        let Some(class) = AnyClass::get(c"AVCaptureDevice") else {
            return;
        };
        let completion = move |granted: Bool| {
            let _ = reply.send(granted.as_bool());
        };
        // block2 는 스레드 안전 블록을 타입으로 표현하지 못한다. completion 은 다른 스레드에서 불리고 거기서 마지막으로
        // 해제될 수 있으므로, 잡은 것이 `Send + Sync` 인지 여기서 컴파일러가 본다(`Rc`·`Cell` 을 넣으면 막힌다).
        fn send_and_sync<T: Send + Sync>(_: &T) {}
        send_and_sync(&completion);
        let handler = RcBlock::new(completion);
        // SAFETY: `requestAccessForMediaType:completionHandler:` is a class method taking an AVMediaType (NSString)
        // and a `void (^)(BOOL)` block; it copies the block (`_Block_copy` retains this heap block) and returns
        // immediately, so dropping `handler` here only releases our reference. The completion runs on an arbitrary
        // queue and may also drop the block there; that is sound because the closure only captures an
        // `mpsc::Sender<bool>`, which is `Send + Sync` (checked by `send_and_sync` above). A late call after the
        // receiver timed out just gets `Err` from `send`. The caller checked the usage description, without which
        // this raises an Objective-C exception.
        unsafe {
            let _: () = msg_send![
                class,
                requestAccessForMediaType: AVMediaTypeAudio,
                completionHandler: &*handler
            ];
        }
    }

    type CfMachPortRef = *mut c_void;

    // CGEventTapLocation::kCGSessionEventTap, CGEventTapPlacement::kCGHeadInsertEventTap,
    // CGEventTapOptions::kCGEventTapOptionDefault, CGEventType::kCGEventKeyDown.
    const SESSION_EVENT_TAP: u32 = 1;
    const HEAD_INSERT_EVENT_TAP: u32 = 0;
    const TAP_OPTION_DEFAULT: u32 = 0;
    const KEY_DOWN: u64 = 10;

    type TapCallback = unsafe extern "C" fn(
        proxy: *mut c_void,
        event_type: u32,
        event: *mut c_void,
        user_info: *mut c_void,
    ) -> *mut c_void;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventTapCreate(
            tap: u32,
            place: u32,
            options: u32,
            events_of_interest: u64,
            callback: TapCallback,
            user_info: *mut c_void,
        ) -> CfMachPortRef;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFMachPortInvalidate(port: CfMachPortRef);
        fn CFRelease(value: *const c_void);
    }

    unsafe extern "C" fn pass_through(
        _proxy: *mut c_void,
        _event_type: u32,
        event: *mut c_void,
        _user_info: *mut c_void,
    ) -> *mut c_void {
        event
    }

    /// handy-keys 가 단축키에 쓰는 것과 같은 능동(`Default`) 키 탭을 만들 수 있는가. 만들면 런루프에 붙이지 않고
    /// 바로 해제한다.
    ///
    /// 듣기 전용(`ListenOnly`) 탭으로 보지 않는다 — 그것은 입력 모니터링 권한으로도 만들어져, 접근성 없이 단축키를
    /// 등록할 수 없는데도 참이 된다. 이 탭이 생기면 handy-keys 의 탭도 생긴다는 뜻이라 거짓 양성이 없다.
    pub(super) fn event_tap_allowed() -> bool {
        // SAFETY: plain C call with valid constants and a callback that never runs — the port is never added
        // to a run loop. A non-null result is an owned (+1) CFMachPort, released below exactly once.
        unsafe {
            let tap = CGEventTapCreate(
                SESSION_EVENT_TAP,
                HEAD_INSERT_EVENT_TAP,
                TAP_OPTION_DEFAULT,
                1 << KEY_DOWN,
                pass_through,
                std::ptr::null_mut(),
            );
            if tap.is_null() {
                return false;
            }
            CFMachPortInvalidate(tap);
            CFRelease(tap);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    /// 실제 권한 상태를 읽어 출력한다. 읽기만 하고 요청 창을 띄우지 않는다.
    ///
    /// `cargo test -p talkloft-platform -- --ignored --nocapture reads_real_permission_status`
    #[test]
    #[ignore = "실제 OS 권한 상태를 읽는다. 수동 확인용"]
    fn reads_real_permission_status() {
        println!("{:?}", check_permissions());
    }

    #[test]
    fn event_tap_is_tried_only_when_ax_says_no_after_settings_were_opened() {
        let probed = std::cell::Cell::new(false);
        let probed = &probed;
        let probe = |answer| {
            move || {
                probed.set(true);
                answer
            }
        };
        assert!(trusted(|| true, true, probe(false)));
        assert!(
            !probed.get(),
            "AXIsProcessTrusted 가 참이면 탭을 만들지 않는다"
        );
        assert!(!trusted(|| false, false, probe(true)));
        assert!(
            !probed.get(),
            "설정 화면을 열기 전에는 탭을 만들지 않는다(요청 창이 뜰 수 있다)"
        );
        assert!(trusted(|| false, true, probe(true)));
        assert!(probed.get());
        assert!(!trusted(|| false, true, probe(false)));
    }

    fn ask_answering(answer: Option<bool>) -> impl FnOnce(mpsc::Sender<bool>) {
        move |reply| {
            // completion 은 다른 스레드에서 온다(Apple 문서). 답이 없으면 보낼 쪽을 붙든 채 시간 제한을 기다리게 한다.
            std::thread::spawn(move || match answer {
                Some(granted) => {
                    let _ = reply.send(granted);
                }
                None => {
                    std::thread::sleep(Duration::from_millis(300));
                    drop(reply);
                }
            });
        }
    }

    #[test]
    fn microphone_request_returns_the_answer_from_the_completion_thread() {
        let read = || PermissionState::NotDetermined;
        let long = Duration::from_secs(5);
        assert_eq!(
            request_with(read, true, ask_answering(Some(true)), long),
            PermissionState::Granted
        );
        assert_eq!(
            request_with(read, true, ask_answering(Some(false)), long),
            PermissionState::Denied
        );
    }

    #[test]
    fn microphone_request_times_out_to_a_fresh_read() {
        let reads = std::cell::Cell::new(0);
        let read = || {
            reads.set(reads.get() + 1);
            PermissionState::NotDetermined
        };
        let started = std::time::Instant::now();
        let state = request_with(read, true, ask_answering(None), Duration::from_millis(50));
        assert_eq!(state, PermissionState::NotDetermined);
        assert!(
            started.elapsed() < Duration::from_millis(250),
            "시간 제한에서 멈춘다"
        );
        assert_eq!(reads.get(), 2, "넘으면 지금 상태를 다시 읽는다");
    }

    #[test]
    fn microphone_request_asks_only_when_not_determined_and_described() {
        let asked = std::cell::Cell::new(false);
        let ask = |_: mpsc::Sender<bool>| asked.set(true);
        let long = Duration::from_secs(5);
        assert_eq!(
            request_with(|| PermissionState::Denied, true, ask, long),
            PermissionState::Denied
        );
        assert!(!asked.get(), "이미 정해졌으면 묻지 않는다");
        let ask = |_: mpsc::Sender<bool>| asked.set(true);
        assert_eq!(
            request_with(|| PermissionState::NotDetermined, false, ask, long),
            PermissionState::NotDetermined
        );
        assert!(
            !asked.get(),
            "사용 문구가 없으면 묻지 않는다(요청 API 가 예외를 던진다)"
        );
    }

    #[test]
    fn a_second_request_while_one_is_open_waits_for_its_answer_instead_of_asking() {
        use std::sync::atomic::AtomicUsize;
        use std::sync::{Arc, Mutex};

        /// `request_microphone` 과 같은 조립. 받은 답은 `answer`(`MICROPHONE_ANSWER` 자리)에 남고, 실제 읽기는 늘
        /// 「아직 묻지 않음」이다(읽기가 따라오지 않는 경우).
        fn spawn(
            lock: &Arc<Mutex<()>>,
            answer: &Arc<AtomicU8>,
            asks: &Arc<AtomicUsize>,
            ask: impl FnOnce(mpsc::Sender<bool>) + Send + 'static,
        ) -> std::thread::JoinHandle<PermissionState> {
            let (lock, answer, asks) = (Arc::clone(lock), Arc::clone(answer), Arc::clone(asks));
            std::thread::spawn(move || {
                let read = || {
                    let known =
                        (answer.load(Ordering::SeqCst) == 1).then_some(PermissionState::Granted);
                    with_answer(PermissionState::NotDetermined, known)
                };
                let ask = |reply| {
                    asks.fetch_add(1, Ordering::SeqCst);
                    ask(reply)
                };
                request_alone(
                    &lock,
                    || request_with(read, true, ask, Duration::from_secs(5)),
                    |state| {
                        if state == PermissionState::Granted {
                            answer.store(1, Ordering::SeqCst);
                        }
                    },
                )
            })
        }

        let lock = Arc::new(Mutex::new(()));
        let answer = Arc::new(AtomicU8::new(0));
        let asks = Arc::new(AtomicUsize::new(0));
        // 첫 요청: 요청 창이 떠 있다(답을 보낼 쪽을 붙든다).
        let (asked_tx, asked_rx) = mpsc::channel();
        let first = spawn(&lock, &answer, &asks, move |reply| {
            asked_tx.send(reply).unwrap()
        });
        let reply = asked_rx.recv().unwrap();
        // 그 사이 음량 확인이 다시 부른다. 가짜는 바로 허용으로 답해, 막지 못해도 멈추지 않고 실패한다.
        let second = spawn(&lock, &answer, &asks, |reply| {
            let _ = reply.send(true);
        });
        std::thread::sleep(Duration::from_millis(50));
        reply.send(true).unwrap();

        assert_eq!(first.join().unwrap(), PermissionState::Granted);
        assert_eq!(second.join().unwrap(), PermissionState::Granted);
        assert_eq!(
            asks.load(Ordering::SeqCst),
            1,
            "두 번째 요청은 묻지 않고 첫 요청의 답을 받는다"
        );
    }

    #[test]
    fn answered_request_covers_a_read_stuck_at_not_determined() {
        use PermissionState::*;
        assert_eq!(with_answer(NotDetermined, Some(Granted)), Granted);
        assert_eq!(with_answer(NotDetermined, Some(Denied)), Denied);
        assert_eq!(with_answer(NotDetermined, None), NotDetermined);
        // 읽은 값이 정해져 있으면 그것을 따른다(사람이 실행 중에 시스템 설정에서 바꿨다).
        assert_eq!(with_answer(Denied, Some(Granted)), Denied);
        assert_eq!(with_answer(Granted, Some(Denied)), Granted);
    }

    /// 시험 실행 파일에는 사용 문구가 없어 [`request_microphone`] 이 요청 창을 띄우지 않는다. 이것이 깨지면 아래
    /// 수동 확인 시험이 사람 화면에 창을 띄운다.
    #[cfg(target_os = "macos")]
    #[test]
    fn test_binary_has_no_microphone_usage_description() {
        assert!(!macos::has_microphone_usage_description());
    }

    /// 실제 요청 창을 띄운다(사람 화면). 사용 문구가 있는 번들에서만 묻는다 — `cargo test` 실행 파일에는 없어 지금
    /// 상태만 돌려준다. 번들 앱에서 보는 방법은 manual-check.md 「권한」.
    ///
    /// `cargo test -p talkloft-platform -- --ignored --nocapture requests_real_microphone`
    #[test]
    #[ignore = "실제 마이크 요청 창을 띄울 수 있다. 수동 확인용"]
    fn requests_real_microphone() {
        println!("{:?}", request_microphone());
        println!("{:?}", check_permissions());
    }

    #[test]
    fn opening_accessibility_settings_marks_this_run() {
        // 실제 시스템 설정은 열지 않는다(사람 화면). 여는 함수가 실패해도 표시는 남는다.
        let result = mark_opened_then(|| Err(std::io::Error::other("no settings app")));
        assert!(result.is_err());
        assert!(ACCESSIBILITY_SETTINGS_OPENED.load(Ordering::Relaxed));
    }

    /// `AXIsProcessTrusted()` 와 탭 시험을 따로 읽어 출력한다. 돌리는 터미널 앱에 접근성이 없으면 탭 시험이
    /// 요청 창을 띄울 수 있다(머리 주석).
    ///
    /// `cargo test -p talkloft-platform -- --ignored --nocapture reads_real_event_tap_probe`
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "실제 OS 권한 상태를 읽는다. 수동 확인용"]
    fn reads_real_event_tap_probe() {
        println!(
            "AXIsProcessTrusted={} event_tap_allowed={}",
            handy_keys::check_accessibility(),
            macos::event_tap_allowed()
        );
    }
}
