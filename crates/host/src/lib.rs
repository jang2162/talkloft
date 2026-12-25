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
//! - STT 라우팅(D-73): 경로 이름을 칸으로 풀기([`SttSlots`]), 이 기기 칸이 없는 소스([`RemoteSttSource`]), 원격 연결
//!   확인([`SttCheckRequest`]), 전송 표시([`SttDisclosure`]).
//!
//! - [`relay`]: 통합 처리(D-74)의 기기 쪽: 설정 묶음, 통합 처리 고르기, 릴레이 토큰, 전송 표시, 연결 확인.
//! - [`sync`]: 동기화 구동(D-71 작업 C 의 OS 를 모르는 몫): [`Host::sync_now`], 받은 값의 검증과 보류·변경 기록
//!   `sync`([`sync::SettingsGate`]), 연결·기기 관리. 언제 돌릴지는 부르는 쪽이 정한다.

mod assembly;
pub mod device;
pub mod dictation;
mod host;
pub mod limit_notice;
pub mod relay;
mod remote_stt;
pub mod secrets;
pub mod settings;
mod stt_check;
mod stt_disclosure;
mod stt_slots;
pub mod sync;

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
pub use remote_stt::{NoRemoteStt, RemoteSttSource};
pub use secrets::{ApiKeyStatus, SecretError, Secrets, api_key_status};
pub use stt_check::{
    SttCheckRequest, SttCheckResult, SttKeyRefused, stt_check_code, stt_check_status,
    stt_check_target,
};
pub use stt_disclosure::{SttDestination, SttDisclosure, stt_disclosure};
pub use stt_slots::{SttSlots, SttSlotsError};
// 연결 확인 결과와 전송 표시의 보존 값. 화면·ffi 가 talkloft-llm·relay-proto 를 따로 의존하지 않게 다시 내보낸다.
pub use talkloft_llm::SttCheck;
pub use talkloft_llm::relay_proto::Retention;
