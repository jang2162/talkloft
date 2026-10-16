//! 설정을 읽어 제공자·저장소·오디오를 만들고 core에 넣는 조립 코드. 앱과 CLI 가 같은 방식으로 core 를
//! 띄운다(workspace.md 「크레이트 의존 관계」의 `talkloft-runtime`, D-21).
//!
//! - [`Runtime::start`]: 아래를 모두 묶은 진입점. 앱과 CLI 가 이 함수 하나로 같은 구성을 얻는다.
//! - [`paths`]: 설정 폴더·데이터 폴더 위치.
//! - [`settings`]: 첫 실행 기본 파일 생성, 설정 읽기와 다시 읽기.
//! - [`secrets`]: API 키 참조(`keychain:`·`env:`) 해석, 보안 저장소 읽기·쓰기.
//! - [`device`]: 이 기기 ID(`device_id` 파일과 `device` 행).
//! - [`Assembly`]: 설정 하나로 만든 LLM 체인·사전 치환·STT 요청 설정.
//! - [`stt`]: STT 제공자(`TranscribeCppStt`) 올리기. [`audio`]: VAD 자원과 마이크 열기.
//! - [`logging`]: 실행 파일별 로그 설정과 진단 정보(logging.md).

mod assembly;
pub mod audio;
pub mod device;
pub mod logging;
pub mod paths;
mod runtime;
pub mod secrets;
pub mod settings;
pub mod stt;

#[cfg(test)]
mod tests;

pub use assembly::{Assembly, AssemblyError, DEFAULT_STT_TIMEOUT, KeyProblem};
pub use paths::{Paths, PathsError};
pub use runtime::{ReloadOutcome, Runtime, RuntimeError, RuntimeOptions, StartupReport};
pub use secrets::{SecretError, Secrets};
