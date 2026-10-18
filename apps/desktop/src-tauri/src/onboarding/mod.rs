//! 첫 실행 안내를 어디까지 했는지(onboarding.md 「준비 상태와 다시 실행」). 데이터 폴더의 상태 파일에 남긴다.
//!
//! 안내 진행은 설정이 아니라 이 상태 파일에 남긴다(설정 DB에는 사용자가 정한 설정 값만 둔다, D-27). 이미 있는 설정
//! DB로 처음 켰으면(이번 실행에서 설정 DB를 새로 만들지 않았으면) 안내는 빠진 항목(권한, 모델)만 묻는다 —
//! [`OnboardingMode::MissingOnly`].

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;
use talkloft_runtime::Runtime;

use crate::readiness::OnboardingStep;

pub mod picks;

pub const STATE_FILE: &str = "onboarding.json";
const FILE_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Done,
    Skipped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct StepRecord {
    pub step: OnboardingStep,
    pub status: StepStatus,
}

/// 상태 파일 내용.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OnboardingFile {
    pub version: u32,
    pub completed: bool,
    /// 마친 UTC 밀리초.
    pub completed_at_ms: Option<i64>,
    pub steps: Vec<StepRecord>,
    /// 파일을 처음 만들 때 정한 안내 모드. 이 필드가 없는 옛 파일은 `Full` 이다. 매번 다시 계산하면 첫 단계를 기록하는
    /// 순간(파일이 생기는 순간) `MissingOnly` 가 `Full` 로 바뀐다.
    #[serde(default = "full")]
    pub mode: OnboardingMode,
}

fn full() -> OnboardingMode {
    OnboardingMode::Full
}

impl Default for OnboardingFile {
    fn default() -> Self {
        Self {
            version: FILE_VERSION,
            completed: false,
            completed_at_ms: None,
            steps: Vec::new(),
            mode: OnboardingMode::Full,
        }
    }
}

impl OnboardingFile {
    /// 같은 단계는 마지막 기록만 남긴다.
    pub fn record(&mut self, step: OnboardingStep, status: StepStatus) {
        self.steps.retain(|r| r.step != step);
        self.steps.push(StepRecord { step, status });
    }

    pub fn status(&self, step: OnboardingStep) -> Option<StepStatus> {
        self.steps.iter().find(|r| r.step == step).map(|r| r.status)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum OnboardingMode {
    /// 모든 단계를 차례로 보인다.
    Full,
    /// 이미 있는 설정 DB로 처음 켰다. 할 일이 있는 단계만 보인다.
    MissingOnly,
}

/// 화면이 받는 안내 상태.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct OnboardingState {
    pub completed: bool,
    pub mode: OnboardingMode,
    pub steps: Vec<StepView>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct StepView {
    pub step: OnboardingStep,
    pub status: Option<StepStatus>,
}

#[derive(Debug)]
pub struct OnboardingStore {
    path: PathBuf,
    /// 이번 실행에서 설정 DB를 새로 만들어 처음 값을 넣었다(첫 실행).
    created_config: bool,
}

impl OnboardingStore {
    /// 앱이 쓰는 자리. 안내 모드는 이번 실행에서 설정 DB를 새로 만들었는지([`Runtime::settings_created`])로 정한다.
    ///
    /// 설정 DB를 새로 만든 실행은 상태 파일을 그 자리에서 만들어 `full` 을 남긴다. 첫 단계를 기록할 때 만들면, 안내를
    /// 하나도 진행하지 않고 끝낸 다음 실행이 「상태 파일이 없고 새로 만들지 않음」이 되어 빠진 항목만 묻는다.
    pub fn for_runtime(runtime: &Runtime) -> Self {
        let store = Self::new(&runtime.paths().data_dir, runtime.settings_created());
        if store.created_config
            && !store.path.exists()
            && let Err(error) = store.save(&store.load_for_update())
        {
            tracing::warn!(%error, "onboarding state not created");
        }
        store
    }

    pub fn new(data_dir: &Path, created_config: bool) -> Self {
        Self {
            path: data_dir.join(STATE_FILE),
            created_config,
        }
    }

    /// 파일이 없거나 읽지 못하면 처음 상태다. 읽지 못한 파일은 다음 저장 때 덮어쓴다.
    pub fn load(&self) -> (OnboardingFile, bool) {
        match std::fs::read(&self.path) {
            Ok(bytes) => match serde_json::from_slice::<OnboardingFile>(&bytes) {
                Ok(file) => (file, true),
                Err(error) => {
                    tracing::warn!(path = %self.path.display(), %error, "onboarding state unreadable; starting over");
                    (OnboardingFile::default(), true)
                }
            },
            Err(_) => (OnboardingFile::default(), false),
        }
    }

    pub fn state(&self) -> OnboardingState {
        let (file, existed) = self.load();
        let mode = if existed {
            file.mode
        } else {
            self.initial_mode()
        };
        OnboardingState {
            completed: file.completed,
            mode,
            steps: OnboardingStep::ALL
                .iter()
                .map(|&step| StepView {
                    step,
                    status: file.status(step),
                })
                .collect(),
        }
    }

    /// 상태 파일이 아직 없을 때의 모드.
    fn initial_mode(&self) -> OnboardingMode {
        if self.created_config {
            OnboardingMode::Full
        } else {
            OnboardingMode::MissingOnly
        }
    }

    /// 파일이 없으면 처음 상태에 지금 정한 모드를 넣어 돌려준다(첫 저장 때 파일에 남는다).
    fn load_for_update(&self) -> OnboardingFile {
        let (file, existed) = self.load();
        if existed {
            file
        } else {
            OnboardingFile {
                mode: self.initial_mode(),
                ..file
            }
        }
    }

    pub fn record(&self, step: OnboardingStep, status: StepStatus) -> io::Result<OnboardingState> {
        let mut file = self.load_for_update();
        file.record(step, status);
        self.save(&file)?;
        Ok(self.state())
    }

    /// 안내를 마쳤다(8단계 성공 또는 사용자가 닫음). 다시 실행은 [`OnboardingStore::restart`].
    pub fn complete(&self, now_ms: i64) -> io::Result<OnboardingState> {
        let mut file = self.load_for_update();
        file.completed = true;
        file.completed_at_ms = Some(now_ms);
        self.save(&file)?;
        Ok(self.state())
    }

    /// 안내를 열 단계. 기록(마침·건너뜀)이 없는 첫 단계이고, 모두 기록됐으면 마지막 단계다. 「앱 다시 시작」으로 켠
    /// 실행이 그 단계부터 이어지게 한다.
    pub fn resume_step(&self) -> OnboardingStep {
        let (file, _) = self.load();
        OnboardingStep::ALL
            .into_iter()
            .find(|&step| file.status(step).is_none())
            .unwrap_or(OnboardingStep::TryElsewhere)
    }

    /// 「설정 도우미 다시 실행」. 설정은 건드리지 않고 진행 기록만 지운다. 사람이 다시 실행했으니 모든 단계를 보인다.
    pub fn restart(&self) -> io::Result<OnboardingState> {
        self.save(&OnboardingFile::default())?;
        Ok(self.state())
    }

    /// 임시 파일에 쓰고 이름을 바꿔 올린다 — 쓰는 도중 꺼져도 반쯤 쓴 파일이 남지 않는다.
    fn save(&self, file: &OnboardingFile) -> io::Result<()> {
        let tmp = self.path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(file).map_err(io::Error::other)?;
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(tmp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_run_starts_in_full_mode_and_remembers_steps() {
        let dir = tempfile::tempdir().unwrap();
        let store = OnboardingStore::new(dir.path(), true);
        let state = store.state();
        assert!(!state.completed);
        assert_eq!(state.mode, OnboardingMode::Full);
        assert!(state.steps.iter().all(|s| s.status.is_none()));

        store
            .record(OnboardingStep::Permissions, StepStatus::Skipped)
            .unwrap();
        let state = store
            .record(OnboardingStep::Permissions, StepStatus::Done)
            .unwrap();
        let permissions = state
            .steps
            .iter()
            .find(|s| s.step == OnboardingStep::Permissions)
            .unwrap();
        assert_eq!(permissions.status, Some(StepStatus::Done));

        // 다시 열어도(앱 재시작) 남아 있다.
        let again = OnboardingStore::new(dir.path(), false).state();
        assert_eq!(again.steps, state.steps);
        assert_eq!(again.mode, OnboardingMode::Full);
    }

    #[test]
    fn prepared_config_without_state_asks_only_missing_items() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            OnboardingStore::new(dir.path(), false).state().mode,
            OnboardingMode::MissingOnly
        );
    }

    #[test]
    fn missing_only_mode_survives_recording_steps_and_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let store = OnboardingStore::new(dir.path(), false);
        let state = store
            .record(OnboardingStep::Model, StepStatus::Done)
            .unwrap();
        assert_eq!(state.mode, OnboardingMode::MissingOnly);
        // 앱을 다시 켜도(이번엔 기본 파일을 만들었다고 해도) 처음 정한 모드를 쓴다.
        assert_eq!(
            OnboardingStore::new(dir.path(), true).state().mode,
            OnboardingMode::MissingOnly
        );
        assert_eq!(store.complete(1).unwrap().mode, OnboardingMode::MissingOnly);
        // 「설정 도우미 다시 실행」은 모든 단계를 보인다.
        assert_eq!(store.restart().unwrap().mode, OnboardingMode::Full);
        assert_eq!(store.state().mode, OnboardingMode::Full);
    }

    #[test]
    fn old_state_file_without_mode_reads_as_full() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(STATE_FILE),
            br#"{"version":1,"completed":false,"completed_at_ms":null,"steps":[]}"#,
        )
        .unwrap();
        assert_eq!(
            OnboardingStore::new(dir.path(), false).state().mode,
            OnboardingMode::Full
        );
    }

    #[test]
    fn next_launch_resumes_at_the_first_unrecorded_step() {
        // 권한 단계의 「앱 다시 시작」: 1단계만 마치고 다시 켜면 권한 단계부터 이어진다.
        let dir = tempfile::tempdir().unwrap();
        let store = OnboardingStore::new(dir.path(), true);
        assert_eq!(store.resume_step(), OnboardingStep::Intro);
        store
            .record(OnboardingStep::Intro, StepStatus::Done)
            .unwrap();
        let again = OnboardingStore::new(dir.path(), false);
        assert_eq!(again.resume_step(), OnboardingStep::Permissions);
        // 건너뛴 단계도 기록이다.
        again
            .record(OnboardingStep::Permissions, StepStatus::Skipped)
            .unwrap();
        assert_eq!(again.resume_step(), OnboardingStep::Microphone);
        for step in OnboardingStep::ALL {
            again.record(step, StepStatus::Done).unwrap();
        }
        assert_eq!(again.resume_step(), OnboardingStep::TryElsewhere);
    }

    #[test]
    fn complete_and_restart() {
        let dir = tempfile::tempdir().unwrap();
        let store = OnboardingStore::new(dir.path(), true);
        store
            .record(OnboardingStep::Model, StepStatus::Done)
            .unwrap();
        assert!(store.complete(1_000).unwrap().completed);
        let (file, _) = store.load();
        assert_eq!(file.completed_at_ms, Some(1_000));
        let restarted = store.restart().unwrap();
        assert!(!restarted.completed);
        assert!(restarted.steps.iter().all(|s| s.status.is_none()));
    }

    fn start(data_dir: &Path) -> Runtime {
        use std::ffi::OsString;
        use std::sync::Arc;

        use talkloft_runtime::secrets::MemorySecretStore;
        use talkloft_runtime::{Paths, RuntimeOptions, Secrets, SettingsSource};

        Runtime::start(RuntimeOptions {
            paths: Paths::new(data_dir.to_owned()),
            platform: talkloft_config::Platform::MacOs,
            secrets: Secrets::new(Arc::new(MemorySecretStore::new()), |_| None::<OsString>),
            resource_dir: None,
            engine: talkloft_engine::supervisor::SupervisorOptions::default(),
            settings: SettingsSource::Database,
        })
        .unwrap()
        .0
    }

    /// onboarding.md 「준비 상태와 다시 실행」: 상태 파일이 없고 이번 실행에서 설정 DB를 새로 만들지 않았으면 빠진
    /// 항목만 묻는다(`onboarding.json` 만 지운 경우, 다른 기기에서 옮겨 온 `settings.db`).
    #[test]
    fn mode_follows_whether_this_run_created_the_settings_db() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");

        let runtime = start(&data);
        assert!(runtime.settings_created());
        assert_eq!(
            OnboardingStore::for_runtime(&runtime).state().mode,
            OnboardingMode::Full
        );
        drop(runtime);

        // 안내를 하나도 진행하지 않고 끝낸 뒤 다시 켜도 전체 안내다(상태 파일은 첫 실행이 시작할 때 만들었다).
        let runtime = start(&data);
        assert!(!runtime.settings_created());
        assert_eq!(
            OnboardingStore::for_runtime(&runtime).state().mode,
            OnboardingMode::Full
        );
        drop(runtime);

        // `onboarding.json` 만 지우고 켰다.
        std::fs::remove_file(data.join(STATE_FILE)).unwrap();
        let runtime = start(&data);
        let store = OnboardingStore::for_runtime(&runtime);
        assert_eq!(store.state().mode, OnboardingMode::MissingOnly);
        drop(runtime);

        // 다른 기기에서 옮겨 온 설정 DB.
        let moved = dir.path().join("moved");
        std::fs::create_dir_all(&moved).unwrap();
        for entry in std::fs::read_dir(&data).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name();
            if name.to_string_lossy().starts_with("settings.db") {
                std::fs::copy(entry.path(), moved.join(name)).unwrap();
            }
        }
        let runtime = start(&moved);
        assert!(!runtime.settings_created());
        assert_eq!(
            OnboardingStore::for_runtime(&runtime).state().mode,
            OnboardingMode::MissingOnly
        );
        drop(runtime);

        // 처음 실행에서 정한 모드는 상태 파일에 남아, 다음 실행(설정 DB를 새로 만들지 않음)에서도 그대로다.
        let fresh = dir.path().join("fresh");
        let runtime = start(&fresh);
        OnboardingStore::for_runtime(&runtime)
            .record(OnboardingStep::Intro, StepStatus::Done)
            .unwrap();
        drop(runtime);
        let runtime = start(&fresh);
        assert_eq!(
            OnboardingStore::for_runtime(&runtime).state().mode,
            OnboardingMode::Full
        );
    }

    #[test]
    fn unreadable_state_file_starts_over() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(STATE_FILE), b"{not json").unwrap();
        let store = OnboardingStore::new(dir.path(), false);
        let state = store.state();
        assert!(!state.completed);
        // 파일은 있었으니 사용자가 이미 안내를 시작한 것이다.
        assert_eq!(state.mode, OnboardingMode::Full);
        assert!(store.complete(5).unwrap().completed);
    }
}
