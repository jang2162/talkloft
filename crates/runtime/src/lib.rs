//! 설정을 읽어 제공자·저장소·오디오를 만들고 core에 넣는 데스크톱 조립 코드. 앱과 CLI 가 같은 방식으로 core 를
//! 띄운다(workspace.md 「크레이트 의존 관계」의 `talkloft-runtime`, D-21).
//!
//! 호스트 중립 부분(설정 DB·쓰기 경로·실행 중 교체, 이 기기 ID, 원격 체인·사전·프로필·프롬프트 조립, `SecretStore`
//! trait)은 `talkloft-host` 에 있고(D-72) 여기서 같은 이름으로 다시 내보낸다. 앱·CLI 는 지금처럼 이 크레이트만 쓴다.
//!
//! - [`Runtime::start`]: 아래를 모두 묶은 진입점. 앱과 CLI 가 이 함수 하나로 같은 구성을 얻는다. 안에서
//!   [`talkloft_host::Host`] 를 연다.
//! - [`paths`]: 데이터 폴더 위치(OS 로 정한다).
//! - [`settings`]: 설정 DB(D-27) — host 것을 다시 내보내고, 진단 정보의 설정 몫을 더한다.
//! - [`secrets`]: host 의 참조 해석과 [`secrets::KeyringStore`](OS 보안 저장소), [`secrets::system`].
//! - [`device`]: 이 기기 ID(host)와 행 이름으로 쓰는 호스트 이름.
//! - [`Assembly`]: 설정 하나로 만든 LLM 체인·사전 치환·STT 요청 설정(host).
//! - [`stt`]: STT 제공자(`TranscribeCppStt`) 올리기. [`audio`]: VAD 자원과 마이크 열기.
//! - [`logging`]: 실행 파일별 로그 설정과 진단 정보(logging.md).
//! - [`playground`]: 플레이그라운드 서비스(core)에 넣을 LLM 체인과 실행 결과 파일(D-17).
//! - [`recent_audio`]: 최근 오디오 보관(D-17). 오디오를 디스크에 쓰는 유일한 곳. [`replay_stt`]: 그 오디오로
//!   STT 부터 다시 돌리는 재료(`replay --from stt`).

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
pub mod sync_schedule;

#[cfg(test)]
mod tests;

pub use paths::{Paths, PathsError};
pub use runtime::{
    ReloadOutcome, Runtime, RuntimeError, RuntimeOptions, SettingsReadError, SettingsSource,
    SettingsWriteError, SettingsWritten, StartupReport,
};
pub use secrets::{SecretError, Secrets};
/// 받아쓰기 흐름이 ffi 와 같이 쓰는 작은 규칙(프로필 없는 발화의 기본값, 프롬프트 출처).
pub use talkloft_host::dictation;
/// 통합 처리 릴레이의 기기 쪽 조립(D-74): 묶음·고르기·전송 표시·연결 확인·연결과 끊기.
pub use talkloft_host::limit_notice;
pub use talkloft_host::relay;
/// 동기화 구동(D-71 작업 C). 언제 돌릴지는 [`sync_schedule`].
pub use talkloft_host::sync;
pub use talkloft_host::{
    Assembly, AssemblyError, DEFAULT_REMOTE_STT_TIMEOUT, DEFAULT_STT_TIMEOUT, KeyProblem, SttRoute,
    WarmUpRunning,
};
/// STT 칸 풀기·연결 확인·전송 표시(D-73 작업 E). 데스크톱 셸과 설정 화면이 쓴다.
pub use talkloft_host::{
    SttCheck, SttCheckRequest, SttDestination, SttDisclosure, SttSlots, SttSlotsError,
    stt_check_code, stt_check_status, stt_check_target, stt_disclosure,
};
