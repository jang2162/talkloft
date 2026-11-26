//! 받아쓰기의 호스트 중립 조립(D-72). 데스크톱(`talkloft-runtime`)과 Android(`talkloft-ffi`)가 같은 코드로 설정을
//! 열고 쓰고, 같은 구성을 만든다. OS·UI·녹음·로컬 STT 는 모른다 — cpal·transcribe-cpp·keyring·Tauri·파일 로그
//! appender 에 의존하지 않는다(`scripts/check-forbidden-deps.sh`).
//!
//! - [`Host::open`]: 데이터 폴더(값으로 받는다)의 기록 DB·이 기기 ID·설정 DB를 열고 구성을 만든다. 실행 중 설정
//!   교체(쓰기 경로 뒤, 다른 프로세스가 쓴 변경, 다시 읽기)도 여기서 한다.
//! - [`settings`]: 설정 DB(D-27) 열기·처음 값, 쓰기 경로, 다른 프로세스가 쓴 변경 감시, 읽지 못함의 선택지,
//!   CLI 의 읽기 전용 읽기.
//! - [`secrets`]: API 키 참조(`keychain:`·`env:`) 해석, [`secrets::SecretStore`] trait 과 메모리 구현. OS 보안
//!   저장소 구현은 부르는 쪽에 있다.
//! - [`device`]: 이 기기 ID(`device_id` 파일과 `device` 행).
//! - [`Assembly`]: 설정 하나로 만든 원격 STT·LLM 체인·사전 치환·STT 요청 설정. 로컬 STT 는 이름(칸)만 고르고
//!   올리는 것은 부르는 쪽이 한다.
//!
//! 동기화를 구동하는 진입점(D-71 작업 C 의 OS 를 모르는 몫: `sync_now`, 받은 값을 쓰기 경로로 얹기·보류·변경 기록
//! `sync`)과 원격 STT 경로 해석(D-73)이 들어올 자리도 여기다.

mod assembly;
pub mod device;
mod host;
pub mod secrets;
pub mod settings;

#[cfg(test)]
mod tests;

pub use assembly::{
    Assembly, AssemblyError, DEFAULT_REMOTE_STT_TIMEOUT, DEFAULT_STT_TIMEOUT, KeyProblem, SttRoute,
    WarmUpRunning,
};
pub use host::{
    DB_FILE, Host, HostError, HostOptions, ReloadOutcome, SettingsReadError, SettingsSource,
    SettingsWriteError, SettingsWritten, StartupReport,
};
pub use secrets::{SecretError, Secrets};
