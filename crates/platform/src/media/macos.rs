//! macOS 구현. 볼륨은 CoreAudio, 명령은 MediaRemote(비공개), 재생 상태 읽기는 `osascript` 로 한다.
//!
//! 재생 상태를 앱 안에서 읽지 않는 까닭: MediaRemote 는 Apple 이 서명한 프로세스가 아니면 재생 정보를 주지 않는다 — 재생
//! 중이어도 오류 없이 「재생 중 아님, 앱 없음」을 답한다(D-89 「조사」). 같은 API 를 macOS 에 든 `osascript` 의 JXA 로
//! 부르면 맞는 값이 온다. CoreAudio 의 「그 프로세스가 출력 중」(`kAudioProcessPropertyIsRunningOutput`)은 대신 쓸 수
//! 없다: 플레이어가 멈춘 뒤에도 몇 초 동안 참으로 남아, 사용자가 방금 멈춘 것과 우리가 멈춘 것을 가르지 못한다.

use std::ffi::{c_char, c_void, CStr};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use core_foundation::base::TCFType;
use core_foundation::string::{CFString, CFStringRef};

use super::{MediaError, MediaOs, NowPlaying, OutputLevel, PlayingApp, SystemMedia};

impl MediaOs for SystemMedia {
    fn now_playing(&self) -> Result<NowPlaying, MediaError> {
        let output = run_limited(
            Command::new("/usr/bin/osascript").args(["-l", "JavaScript", "-e", READ_SCRIPT]),
            READ_LIMIT,
        )?;
        parse_reading(&output)
    }

    fn pause(&self) -> Result<(), MediaError> {
        send(REMOTE_PAUSE)
    }

    fn play(&self) -> Result<(), MediaError> {
        send(REMOTE_PLAY)
    }

    fn default_output(&self) -> Result<Option<OutputLevel>, MediaError> {
        let device: u32 = get(SYSTEM_OBJECT, DEFAULT_OUTPUT, GLOBAL)?;
        if device == UNKNOWN_OBJECT || !volume_is_settable(device) {
            return Ok(None);
        }
        Ok(Some(OutputLevel {
            uid: device_uid(device)?,
            volume: get(device, MAIN_VOLUME, OUTPUT)?,
            // 음소거 속성이 없는 장치는 음소거가 아니다.
            muted: has(device, MUTE, OUTPUT) && get::<u32>(device, MUTE, OUTPUT)? != 0,
        }))
    }

    fn output_volume(&self, uid: &str) -> Result<Option<f32>, MediaError> {
        match find_device(uid)? {
            Some(device) => get(device, MAIN_VOLUME, OUTPUT).map(Some),
            None => Ok(None),
        }
    }

    fn set_output_volume(&self, uid: &str, volume: f32) -> Result<(), MediaError> {
        let device = find_device(uid)?.ok_or(MediaError::Failed("finding the output device"))?;
        let address = address(MAIN_VOLUME, OUTPUT);
        // SAFETY: 주소와 값은 이 부름 동안 살아 있고, 크기는 넘긴 값(`f32`)의 크기다.
        let code = unsafe {
            AudioObjectSetPropertyData(
                device,
                &address,
                0,
                std::ptr::null(),
                size_of::<f32>() as u32,
                (&raw const volume).cast(),
            )
        };
        check("setting the output volume", code)
    }
}

// --- 재생 상태 읽기 ---------------------------------------------------------------------------

/// 읽기 한 번의 시간 제한. 넘으면 자식 프로세스를 끝내고 「모름」이다. 보통 걸리는 시간은 D-89 「조사」.
const READ_LIMIT: Duration = Duration::from_secs(2);

/// 재생 여부와 앱 번들 ID 만 읽는다. 곡명 등 다른 재생 정보를 읽는 줄을 더하지 않는다(D-89). 클래스나 메서드가 없는
/// macOS 에서는 예외로 끝나 「모름」이 된다.
const READ_SCRIPT: &str = r#"
ObjC.import('Foundation');
$.NSBundle.bundleWithPath('/System/Library/PrivateFrameworks/MediaRemote.framework').load;
const request = $.NSClassFromString('MRNowPlayingRequest');
const playing = request.localIsPlaying;
if (typeof playing !== 'boolean') throw new Error('unexpected type');
const id = ObjC.unwrap(request.localNowPlayingPlayerPath.client.bundleIdentifier);
JSON.stringify([playing, typeof id === 'string' ? id : null]);
"#;

/// [`READ_SCRIPT`] 의 출력(`[재생 여부, 앱 ID 또는 null]`).
fn parse_reading(output: &[u8]) -> Result<NowPlaying, MediaError> {
    let (playing, app): (bool, Option<String>) = serde_json::from_slice(output)
        .map_err(|_| MediaError::Failed("parsing the playback state"))?;
    Ok(NowPlaying {
        playing,
        app: app.filter(|id| !id.is_empty()).map(PlayingApp::new),
    })
}

/// 자식 프로세스를 `limit` 까지 돌려 표준 출력을 받는다. 넘으면 끝내고 거둔다. 출력이 파이프 버퍼보다 작은 명령만 쓴다
/// (끝난 뒤에 읽는다). 표준 오류는 버린다 — 재생 정보가 섞일 수 있어 로그로 옮기지 않는다.
fn run_limited(command: &mut Command, limit: Duration) -> Result<Vec<u8>, MediaError> {
    const WHAT: &str = "reading the playback state";
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| MediaError::Failed(WHAT))?;
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            outcome => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(match outcome {
                    Ok(_) => MediaError::Timeout(WHAT),
                    Err(_) => MediaError::Failed(WHAT),
                });
            }
        }
    };
    let mut output = Vec::new();
    if let Some(mut stdout) = child.stdout.take() {
        stdout
            .read_to_end(&mut output)
            .map_err(|_| MediaError::Failed(WHAT))?;
    }
    if status.success() {
        Ok(output)
    } else {
        Err(MediaError::Failed(WHAT))
    }
}

// --- 재생 명령 --------------------------------------------------------------------------------

/// MediaRemote 의 명령 번호. 토글(2)은 쓰지 않는다 — 멈춰 있던 것을 틀 수 있다.
const REMOTE_PLAY: u32 = 0;
const REMOTE_PAUSE: u32 = 1;

type SendCommand = unsafe extern "C" fn(command: u32, options: *const c_void) -> u8;

extern "C" {
    fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

/// 비공개 프레임워크라 링크하지 않고 실행 중에 찾는다 — 기호가 없는 macOS 에서도 앱은 뜬다.
fn send_command() -> Option<SendCommand> {
    static FOUND: OnceLock<Option<SendCommand>> = OnceLock::new();
    *FOUND.get_or_init(|| {
        const PATH: &CStr = c"/System/Library/PrivateFrameworks/MediaRemote.framework/MediaRemote";
        const SYMBOL: &CStr = c"MRMediaRemoteSendCommand";
        const RTLD_LAZY: i32 = 1;
        // SAFETY: 두 문자열은 NUL 로 끝나는 상수다. 프레임워크는 내리지 않으므로 찾은 주소는 끝까지 유효하다.
        let symbol = unsafe {
            let handle = dlopen(PATH.as_ptr(), RTLD_LAZY);
            if handle.is_null() {
                return None;
            }
            dlsym(handle, SYMBOL.as_ptr())
        };
        // SAFETY: 이 기호의 모양은 `Boolean (MRCommand, CFDictionaryRef)` 다.
        (!symbol.is_null())
            .then(|| unsafe { std::mem::transmute::<*mut c_void, SendCommand>(symbol) })
    })
}

fn send(command: u32) -> Result<(), MediaError> {
    const WHAT: &str = "MRMediaRemoteSendCommand";
    let send = send_command().ok_or(MediaError::Missing(WHAT))?;
    // SAFETY: 옵션은 없어도 된다(NULL).
    if unsafe { send(command, std::ptr::null()) } != 0 {
        Ok(())
    } else {
        Err(MediaError::Failed(WHAT))
    }
}

// --- 출력 볼륨 --------------------------------------------------------------------------------

#[repr(C)]
struct PropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectHasProperty(object: u32, address: *const PropertyAddress) -> u8;
    fn AudioObjectIsPropertySettable(
        object: u32,
        address: *const PropertyAddress,
        settable: *mut u8,
    ) -> i32;
    fn AudioObjectGetPropertyData(
        object: u32,
        address: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
    fn AudioObjectSetPropertyData(
        object: u32,
        address: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: u32,
        data: *const c_void,
    ) -> i32;
}

const SYSTEM_OBJECT: u32 = 1;
const UNKNOWN_OBJECT: u32 = 0;
const GLOBAL: u32 = u32::from_be_bytes(*b"glob");
const OUTPUT: u32 = u32::from_be_bytes(*b"outp");
/// `kAudioHardwarePropertyDefaultOutputDevice`.
const DEFAULT_OUTPUT: u32 = u32::from_be_bytes(*b"dOut");
/// `kAudioHardwarePropertyTranslateUIDToDevice`.
const UID_TO_DEVICE: u32 = u32::from_be_bytes(*b"uidd");
/// `kAudioDevicePropertyDeviceUID`.
const DEVICE_UID: u32 = u32::from_be_bytes(*b"uid ");
/// `kAudioHardwareServiceDeviceProperty_VirtualMainVolume`. 메뉴 막대·볼륨 키와 같은 값이다(채널마다의 볼륨이 아니다).
const MAIN_VOLUME: u32 = u32::from_be_bytes(*b"vmvc");
/// `kAudioDevicePropertyMute`.
const MUTE: u32 = u32::from_be_bytes(*b"mute");

fn address(selector: u32, scope: u32) -> PropertyAddress {
    PropertyAddress {
        selector,
        scope,
        element: 0,
    }
}

fn check(what: &'static str, code: i32) -> Result<(), MediaError> {
    if code == 0 {
        Ok(())
    } else {
        Err(MediaError::Status { what, code })
    }
}

fn has(object: u32, selector: u32, scope: u32) -> bool {
    // SAFETY: 주소는 이 부름 동안 살아 있다.
    unsafe { AudioObjectHasProperty(object, &address(selector, scope)) != 0 }
}

fn volume_is_settable(device: u32) -> bool {
    let mut settable = 0u8;
    // SAFETY: 주소와 결과 자리는 이 부름 동안 살아 있다.
    has(device, MAIN_VOLUME, OUTPUT)
        && unsafe {
            AudioObjectIsPropertySettable(device, &address(MAIN_VOLUME, OUTPUT), &mut settable)
        } == 0
        && settable != 0
}

/// 값 하나를 읽는다. `T` 는 그 속성의 C 타입과 같은 크기의 수(`u32`·`f32`)나 포인터다.
fn get<T: Copy + Default>(object: u32, selector: u32, scope: u32) -> Result<T, MediaError> {
    get_with(object, selector, scope, 0, std::ptr::null())
}

fn get_with<T: Copy + Default>(
    object: u32,
    selector: u32,
    scope: u32,
    qualifier_size: u32,
    qualifier: *const c_void,
) -> Result<T, MediaError> {
    let mut value = T::default();
    let mut size = size_of::<T>() as u32;
    // SAFETY: 값 자리는 `size` 바이트이고 CoreAudio 는 그보다 많이 쓰지 않는다. 한정자는 부르는 쪽이 살려 둔다.
    let code = unsafe {
        AudioObjectGetPropertyData(
            object,
            &address(selector, scope),
            qualifier_size,
            qualifier,
            &mut size,
            (&raw mut value).cast(),
        )
    };
    check("reading an audio property", code)?;
    Ok(value)
}

/// CF 문자열을 받는 자리. [`get`] 이 기본값(널)으로 시작하게 감싼다.
#[derive(Clone, Copy)]
#[repr(transparent)]
struct StringSlot(CFStringRef);

impl Default for StringSlot {
    fn default() -> Self {
        Self(std::ptr::null())
    }
}

fn device_uid(device: u32) -> Result<String, MediaError> {
    let StringSlot(raw) = get(device, DEVICE_UID, GLOBAL)?;
    if raw.is_null() {
        return Err(MediaError::Failed("reading the output device uid"));
    }
    // SAFETY: CoreAudio 는 부른 쪽이 놓을 문자열을 준다(Create 규칙).
    Ok(unsafe { CFString::wrap_under_create_rule(raw) }.to_string())
}

/// UID 로 장치를 찾는다. 지금 연결돼 있지 않으면 `None`.
fn find_device(uid: &str) -> Result<Option<u32>, MediaError> {
    let uid = CFString::new(uid);
    let raw = uid.as_concrete_TypeRef();
    let device: u32 = get_with(
        SYSTEM_OBJECT,
        UID_TO_DEVICE,
        GLOBAL,
        size_of::<CFStringRef>() as u32,
        (&raw const raw).cast(),
    )?;
    Ok((device != UNKNOWN_OBJECT).then_some(device))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reading_is_the_playing_flag_and_the_app_only() {
        assert_eq!(
            parse_reading(b"[true,\"com.example.player\"]\n").unwrap(),
            NowPlaying {
                playing: true,
                app: Some(PlayingApp::new("com.example.player")),
            }
        );
        assert_eq!(
            parse_reading(b"[false,null]\n").unwrap(),
            NowPlaying {
                playing: false,
                app: None,
            }
        );
        // 모르는 모양은 「재생 중 아님」이 아니라 오류(모름)다.
        for unknown in [&b""[..], b"undefined", b"[null,null]", b"[1,\"a\"]"] {
            assert!(parse_reading(unknown).is_err(), "{unknown:?}");
        }
    }

    /// 읽는 값은 둘뿐이다. 곡명 등을 읽는 API 이름이 스크립트에 들어오면 깨진다.
    #[test]
    fn the_script_reads_nothing_but_the_flag_and_the_app() {
        for name in ["Info", "Item", "title", "artist", "Queue", "Artwork"] {
            assert!(!READ_SCRIPT.contains(name), "{name}");
        }
    }

    /// 시간을 넘긴 자식 프로세스는 끝내고 「모름」이다. 실패로 끝난 것도 값으로 읽지 않는다.
    #[test]
    fn a_slow_or_failed_child_is_unknown() {
        let started = Instant::now();
        let slow = run_limited(
            Command::new("/bin/sleep").arg("30"),
            Duration::from_millis(50),
        );
        assert!(matches!(slow, Err(MediaError::Timeout(_))), "{slow:?}");
        assert!(started.elapsed() < Duration::from_secs(10));
        let failed = run_limited(&mut Command::new("/usr/bin/false"), Duration::from_secs(10));
        assert!(matches!(failed, Err(MediaError::Failed(_))), "{failed:?}");
        let read = run_limited(
            Command::new("/bin/echo").arg("[false,null]"),
            Duration::from_secs(10),
        );
        assert_eq!(read.unwrap(), b"[false,null]\n");
    }

    /// 없는 장치는 오류가 아니라 없음이다. 읽기만 한다.
    #[test]
    fn an_unplugged_device_is_absent() {
        // 오디오 서버가 없는 기계에서는 판정하지 않는다.
        if let Ok(found) = SystemMedia.output_volume("talkloft-no-such-device") {
            assert_eq!(found, None);
        }
    }

    /// 실제 재생 상태를 읽는 데 걸리는 시간(명령은 보내지 않는다). 재는 법:
    /// `cargo test -p talkloft-platform --lib reading_latency -- --ignored --nocapture`
    #[test]
    #[ignore = "실측: osascript 를 여러 번 띄운다(읽기만)"]
    fn reading_latency() {
        let mut took: Vec<Duration> = (0..30)
            .map(|_| {
                let started = Instant::now();
                SystemMedia.now_playing().unwrap();
                started.elapsed()
            })
            .collect();
        took.sort();
        println!(
            "median {:?}, max {:?}",
            took[took.len() / 2],
            took[took.len() - 1]
        );
    }

    /// 실제 기본 출력 장치의 볼륨을 잠깐 낮췄다가 되돌린다. 통화·재생 중에는 돌리지 않는다. `--ignored` 로 다른 시험을
    /// 고르다가 함께 돌지 않게 환경 변수를 따로 요구한다:
    /// `TALKLOFT_TEST_REAL_VOLUME=1 cargo test -p talkloft-platform --lib the_real_volume -- --ignored --nocapture`
    #[test]
    #[ignore = "실제 시스템 볼륨을 바꾼다. 사람이 다른 소리가 없을 때 돌린다"]
    fn the_real_volume_round_trips() {
        assert!(
            std::env::var_os("TALKLOFT_TEST_REAL_VOLUME").is_some(),
            "TALKLOFT_TEST_REAL_VOLUME=1 이 있어야 돈다"
        );
        let before = SystemMedia
            .default_output()
            .unwrap()
            .expect("볼륨이 있는 장치");
        let lowered = before.volume * 0.2;
        SystemMedia.set_output_volume(&before.uid, lowered).unwrap();
        let read = SystemMedia.output_volume(&before.uid);
        SystemMedia
            .set_output_volume(&before.uid, before.volume)
            .unwrap();
        let after = SystemMedia.output_volume(&before.uid).unwrap().unwrap();
        println!(
            "before {}, asked {lowered}, read {read:?}, after {after}",
            before.volume
        );
        assert!((read.unwrap().unwrap() - lowered).abs() < 0.01);
        assert!((after - before.volume).abs() < 0.01);
    }
}
