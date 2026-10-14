//! talkloft-engine: transcribe.cpp 를 격리된 워커 프로세스에서 돌리는 STT 엔진, 모델 카탈로그와 받기.
//!
//! - [`supervisor`]: Handy `engine_supervisor` 를 옮긴 것. 워커 프로세스와 GPU 실패 시 CPU 재시도.
//! - [`TranscribeCppStt`]: 엔진 수준 STT API. core 의 `SttProvider` 가 이것을 그대로 감싼다.
//! - [`catalog`], [`models`]: 앱에 넣은 모델 카탈로그와 받기·이어받기·sha256 검증(D-22).

pub mod catalog;
pub mod models;
mod stt;
pub mod supervisor;

pub use stt::{
    EngineCapabilities, EngineRequest, EngineResult, ModelProvenance, ModelSpec, TimedSegment,
    TranscribeCppStt, WARM_UP_SAMPLES,
};
pub use supervisor::{is_worker_invocation, run_worker, WORKER_FLAG};
