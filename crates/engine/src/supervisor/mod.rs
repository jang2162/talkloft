// Copyright (c) 2025 CJ Pais. MIT License.
// Copied from Handy src-tauri/src/engine_supervisor/mod.rs; see UPSTREAM.md for the commit and the changes.

//! Process isolation for transcribe.cpp.
//!
//! All transcribe.cpp native code (backend init, device enumeration, model
//! load, inference, streaming) runs in a child process: the talkloft executable
//! (app or CLI) re-launched with [`WORKER_FLAG`]. A GPU driver fault, `GGML_ASSERT` abort,
//! or hang then kills only the worker.
//!
//! [`EngineSupervisor`] is the single owner of that worker. It loads and
//! unloads models, runs and streams transcriptions, cancels them, and
//! recovers from crashes and hangs (retrying in a CPU-only worker when the
//! GPU was at fault), so the rest of the app never sees processes, restarts
//! or fallback. At most one worker holds a model at a time, and it lives
//! exactly as long as that model, so unloading returns all of its CPU and GPU
//! memory to the OS. Listing compute devices may briefly run a second,
//! model-less worker.
//!
//! A CPU-only worker ([`CPU_ONLY_FLAG`]) restricts transcribe.cpp to its CPU
//! backends before any are registered, so no GPU driver code runs in it at
//! all: a driver that crashes or hangs while initializing can't take the CPU
//! fallback down with it.
//!
//! - `protocol`: the framed request/response protocol between the two.
//! - `supervisor`: the parent side ([`EngineSupervisor`]).
//! - `worker`: the child process.
//! - `memory`: glibc allocator tuning shared by the app and the worker.
//! - `redact`: keeps prompt and vocabulary text out of re-logged worker
//!   output (talkloft addition, D-24).

mod memory;
mod protocol;
mod redact;
// Keeps Handy's file layout, so the quarterly upstream diff (UPSTREAM.md) maps
// file to file.
#[allow(clippy::module_inception)]
mod supervisor;
mod worker;

pub use protocol::{DeviceInfo, DeviceSelector, LoadedInfo};
pub(crate) use redact::redact_error_detail;
pub use supervisor::{
    EngineError, EngineSupervisor, Finalized, LoadSpec, StreamHandle, StreamProgress,
    SupervisorOptions, TranscribeTicket, Unloading,
};

/// Hidden first argument that turns the executable into a worker.
pub const WORKER_FLAG: &str = "--transcribe-worker";
/// Worker argument: register only the CPU backends.
const CPU_ONLY_FLAG: &str = "--cpu-only";
const LOG_LEVEL_ENV: &str = "TALKLOFT_TRANSCRIBE_WORKER_LOG";
/// Worker log level when [`LOG_LEVEL_ENV`] is unset (logging.md: the worker
/// logs at `warn` by default).
const DEFAULT_WORKER_LOG_LEVEL: &str = "warn";

/// Whether this process was launched as a transcription worker. Checked in
/// `main` before CLI parsing or Tauri.
pub fn is_worker_invocation() -> bool {
    std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == WORKER_FLAG)
}

/// Run the worker until the parent closes its stdin. Returns the exit code.
pub fn run_worker() -> i32 {
    worker::run()
}
