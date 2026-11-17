//! 설정을 읽어 제공자·저장소·오디오를 만들고 core에 넣는 조립 코드. 앱과 CLI 가 같은 방식으로 core 를
//! 띄운다(workspace.md 「크레이트 의존 관계」의 `talkloft-runtime`, D-21).
//!
//! - [`Runtime::start`]: 아래를 모두 묶은 진입점. 앱과 CLI 가 이 함수 하나로 같은 구성을 얻는다.
//! - [`paths`]: 데이터 폴더 위치.
//! - [`settings`]: 설정 DB(D-27) 열기·처음 값, 쓰기 경로, 다른 프로세스가 쓴 변경 감시, 읽지 못함의 선택지,
//!   CLI 의 읽기 전용 읽기.
//! - [`secrets`]: API 키 참조(`keychain:`·`env:`) 해석, 보안 저장소 읽기·쓰기.
//! - [`device`]: 이 기기 ID(`device_id` 파일과 `device` 행).
//! - [`Assembly`]: 설정 하나로 만든 LLM 체인·사전 치환·STT 요청 설정.
//! - [`stt`]: STT 제공자(`TranscribeCppStt`) 올리기. [`audio`]: VAD 자원과 마이크 열기.
//! - [`logging`]: 실행 파일별 로그 설정과 진단 정보(logging.md).
//! - [`playground`]: 플레이그라운드 서비스(core)에 넣을 LLM 체인과 실행 결과 파일(D-17).
//! - [`recent_audio`]: 최근 오디오 보관(D-17). 오디오를 디스크에 쓰는 유일한 곳. [`replay_stt`]: 그 오디오로
//!   STT 부터 다시 돌리는 재료(`replay --from stt`).

mod assembly;
pub mod audio;
pub mod device;
pub mod logging;
pub mod paths;
pub mod playground;
pub mod recent_audio;
pub mod replay_stt;
mod runtime;
pub mod secrets;
pub mod settings;
pub mod stt;

#[cfg(test)]
mod tests;

pub use assembly::{
    Assembly, AssemblyError, DEFAULT_REMOTE_STT_TIMEOUT, DEFAULT_STT_TIMEOUT, KeyProblem, SttRoute,
    WarmUpRunning,
};
pub use paths::{Paths, PathsError};
pub use runtime::{
    ReloadOutcome, Runtime, RuntimeError, RuntimeOptions, SettingsReadError, SettingsSource,
    SettingsWriteError, SettingsWritten, StartupReport,
};
pub use secrets::{SecretError, Secrets};
