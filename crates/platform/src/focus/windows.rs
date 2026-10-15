//! Windows: `GetForegroundWindow` → 프로세스 ID → `QueryFullProcessImageNameW`의 파일 이름, `GetWindowTextW`.

use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
};

use super::{FocusError, FocusedApp, WindowTitle};

/// 핸들을 닫는 것을 잊지 않게 감싼다.
struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: the handle came from OpenProcess/OpenProcessToken and is closed once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub(super) fn focused_app() -> Result<FocusedApp, FocusError> {
    read(true)
}

/// 창 핸들·프로세스 ID·입력 차단만 읽는다(`FocusProbe::focused_target`).
pub(super) fn focused_target() -> Result<FocusedApp, FocusError> {
    read(false)
}

/// `names`가 거짓이면 실행 파일 이름과 창 제목을 읽지 않는다.
fn read(names: bool) -> Result<FocusedApp, FocusError> {
    // SAFETY: plain Win32 queries on the foreground window; no state is changed.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return Err(FocusError::NoForegroundApp);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return Err(FocusError::Os(
                "GetWindowThreadProcessId returned no process".into(),
            ));
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
            .ok()
            .map(OwnedHandle);
        let app_id = names
            .then(|| process.as_ref().and_then(|p| executable_name(p.0)))
            .flatten();
        let target_elevated = process.as_ref().and_then(|p| is_elevated(p.0));
        let self_elevated = is_elevated(GetCurrentProcess()).unwrap_or(false);
        Ok(FocusedApp {
            app_id,
            window_title: names.then(|| window_title(hwnd)).flatten(),
            pid: Some(pid),
            window: Some(hwnd.0 as isize),
            // 권한을 읽지 못하면 막혔다고 보지 않는다. 잘못 막으면 그 앱에는 영영 붙여넣지 못하고,
            // 잘못 시도하면 UIPI가 `SendInput`을 막아 키 입력이 실패하고, 그때 텍스트는 클립보드에
            // 남는다(`paste::drive`, `PasteError::ChordFailed`).
            input_blocked: !self_elevated && target_elevated == Some(true),
        })
    }
}

unsafe fn executable_name(process: HANDLE) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut size = buffer.len() as u32;
    QueryFullProcessImageNameW(
        process,
        PROCESS_NAME_WIN32,
        PWSTR(buffer.as_mut_ptr()),
        &mut size,
    )
    .ok()?;
    let path = String::from_utf16_lossy(&buffer[..size as usize]);
    path.rsplit(['\\', '/']).next().map(str::to_owned)
}

unsafe fn window_title(hwnd: windows::Win32::Foundation::HWND) -> Option<WindowTitle> {
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 {
        return None;
    }
    let mut buffer = vec![0u16; len as usize + 1];
    let copied = GetWindowTextW(hwnd, &mut buffer);
    (copied > 0).then(|| WindowTitle::new(String::from_utf16_lossy(&buffer[..copied as usize])))
}

/// `Some(true)`면 관리자 권한. 토큰을 읽을 수 없으면 `None`.
unsafe fn is_elevated(process: HANDLE) -> Option<bool> {
    let mut token = HANDLE::default();
    OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
    let token = OwnedHandle(token);
    let mut elevation = TOKEN_ELEVATION::default();
    let mut returned = 0u32;
    GetTokenInformation(
        token.0,
        TokenElevation,
        Some(&mut elevation as *mut _ as *mut _),
        std::mem::size_of::<TOKEN_ELEVATION>() as u32,
        &mut returned,
    )
    .ok()?;
    Some(elevation.TokenIsElevated != 0)
}
