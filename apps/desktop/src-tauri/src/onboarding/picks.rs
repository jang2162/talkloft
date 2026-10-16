//! 첫 실행 안내에서 고른 값을 설정 DB에 저장한다(onboarding.md 「단계」 3·4·5단계). 저장은 설정 화면과 같은
//! 쓰기 경로의 「첫 실행 안내」 길(`Edit::Onboarding`)이다(config.md 「쓰기 경로」).
//!
//! 고른 값이 지금 값과 같으면 쓰지 않는다. 「설정 도우미 다시 실행」은 이번에 바꾼 항목만 저장한다(onboarding.md
//! 「준비 상태와 다시 실행」). 앱 기본값이 채운 키에 같은 값을 쓰면 사용자가 정하지 않은 값이 사용자 값이 되어, 앱 판이
//! 기본값을 바꿔도 따라가지 않는다(config.md 「기본 설정」).

use serde::{Deserialize, Serialize};
use specta::Type;
use talkloft_config::settings::{Change, SttModel};
use talkloft_config::{ConfigSet, KeyPath};
use talkloft_runtime::settings::{Edit, WriteError};
use talkloft_runtime::{SettingsWriteError, SettingsWritten};

use crate::model_setup;

/// 안내에서 고른 값.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OnboardingPick {
    /// 3단계 입력 장치: 장치 이름, 또는 시스템 기본 장치를 따르는 `default`.
    InputDevice { name: String },
    /// 4단계: 저사양 기기에서 고른 카탈로그 저사양 모델(whisper-small). `stt.default` 제공자의 `model` 로 쓴다.
    LowSpecModel,
    /// 5단계: 바꾼 녹음 단축키(handy-keys 표기). 방식(`hotkeys.record.mode`)은 그대로 둔다.
    RecordKeys { keys: String },
}

/// 저장 결과. 화면이 고른 칸 옆에 보인다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PickOutcome {
    Saved,
    /// 지금 값과 같아 쓰지 않았다.
    Unchanged,
    /// 검증에 실패해 아무것도 쓰지 않았다(단축키 겹침 등). 키 경로와 이유.
    Rejected {
        messages: Vec<String>,
    },
}

/// 고른 값을 바꿀 것으로. 지금 값과 같으면 `None`.
pub fn change_for(pick: &OnboardingPick, current: &ConfigSet) -> Result<Option<Change>, String> {
    let config = &current.config;
    Ok(match pick {
        OnboardingPick::InputDevice { name } => {
            (config.audio.input_device != *name).then(|| Change::SetKey {
                path: KeyPath::parse("audio.input_device"),
                value: name.clone().into(),
            })
        }
        OnboardingPick::LowSpecModel => {
            let id = model_setup::low_spec_model()
                .ok_or("카탈로그에 저사양 모델이 없다")?
                .id
                .clone();
            let provider = config.stt.providers.get(&config.stt.default);
            let same = provider.is_some_and(|p| {
                p.model_path.is_none()
                    && p.model
                        .as_deref()
                        .is_some_and(|m| m.eq_ignore_ascii_case(&id))
            });
            (!same).then_some(Change::SetSttModel(SttModel::Catalog(id)))
        }
        OnboardingPick::RecordKeys { keys } => {
            let now = config
                .hotkeys
                .record
                .as_ref()
                .and_then(|b| b.keys.as_deref());
            (now != Some(keys.as_str())).then(|| Change::SetKey {
                path: KeyPath::parse("hotkeys.record.keys"),
                value: keys.clone().into(),
            })
        }
    })
}

/// 고른 값을 쓰기 경로로 저장한다. `current` 는 지금 저장된 설정(`Runtime::stored_settings`), `write` 는 쓰기 경로
/// (앱은 `Services::write_settings` — 커밋한 뒤 단축키·STT 를 새 설정에 맞춘다).
pub fn save(
    pick: &OnboardingPick,
    current: &ConfigSet,
    write: impl FnOnce(Edit) -> Result<SettingsWritten, SettingsWriteError>,
) -> Result<PickOutcome, String> {
    let Some(change) = change_for(pick, current)? else {
        return Ok(PickOutcome::Unchanged);
    };
    match write(Edit::Onboarding(change)) {
        Ok(_) => Ok(PickOutcome::Saved),
        Err(SettingsWriteError::Write(WriteError::Invalid(diagnostics))) => {
            Ok(PickOutcome::Rejected {
                messages: diagnostics
                    .errors()
                    .map(|d| format!("{}: {}", d.path, d.message))
                    .collect(),
            })
        }
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::Path;
    use std::sync::Arc;

    use serde_json::{Value, json};
    use talkloft_config::Platform;
    use talkloft_config::settings::Settings;
    use talkloft_engine::supervisor::SupervisorOptions;
    use talkloft_runtime::secrets::MemorySecretStore;
    use talkloft_runtime::{Paths, Runtime, RuntimeOptions, Secrets, SettingsSource};

    use super::*;

    fn start(data_dir: &Path) -> Runtime {
        Runtime::start(RuntimeOptions {
            paths: Paths::new(data_dir.to_owned()),
            platform: Platform::MacOs,
            secrets: Secrets::new(Arc::new(MemorySecretStore::new()), |_| None::<OsString>),
            resource_dir: None,
            engine: SupervisorOptions::default(),
            settings: SettingsSource::Database,
        })
        .unwrap()
        .0
    }

    fn stored(runtime: &Runtime) -> Settings {
        runtime.stored_settings().unwrap().settings
    }

    fn pick(runtime: &Runtime, pick: OnboardingPick) -> PickOutcome {
        let current = runtime.stored_settings().unwrap().set;
        save(&pick, &current, |edit| runtime.write_settings(edit)).unwrap()
    }

    /// 두 저장된 값이 `paths` 말고는 같은지 보고, `after` 의 `paths` 값을 돌려준다(없으면 `None`).
    fn only_changed(before: &Settings, after: &Settings, paths: &[&str]) -> Vec<Option<Value>> {
        let (mut b, mut a) = (before.clone(), after.clone());
        for path in paths {
            let remove = Change::RemoveKey {
                path: KeyPath::parse(path),
            };
            b.apply(&remove).unwrap();
            a.apply(&remove).unwrap();
        }
        assert!(b == a, "{paths:?} 밖의 값이 바뀌었다");
        paths
            .iter()
            .map(|path| {
                path.split('.')
                    .try_fold(&Value::Object(after.config.clone()), |v, k| v.get(k))
                    .cloned()
            })
            .collect()
    }

    #[test]
    fn each_step_writes_only_its_own_key() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());

        // 3단계: 입력 장치.
        let before = stored(&runtime);
        let outcome = pick(
            &runtime,
            OnboardingPick::InputDevice {
                name: "USB Mic".into(),
            },
        );
        assert_eq!(outcome, PickOutcome::Saved);
        let after = stored(&runtime);
        assert_eq!(
            only_changed(&before, &after, &["audio.input_device"]),
            [Some(json!("USB Mic"))]
        );
        assert_eq!(
            runtime.assembly().config().config.audio.input_device,
            "USB Mic"
        );

        // 4단계: 저사양 모델은 `stt.default`(`local`) 제공자의 `model` 만.
        let before = after;
        assert_eq!(
            pick(&runtime, OnboardingPick::LowSpecModel),
            PickOutcome::Saved
        );
        let after = stored(&runtime);
        assert_eq!(
            only_changed(&before, &after, &["stt.providers.local.model"]),
            [Some(json!("whisper-small"))]
        );
        let assembly = runtime.assembly();
        let local = &assembly.config().config.stt.providers["local"];
        assert_eq!(local.model.as_deref(), Some("whisper-small"));
        // 양자화 등 제공자의 다른 필드는 그대로다.
        assert_eq!(local.quant.as_deref(), Some("q8_0"));

        // 5단계: 녹음 단축키의 키만(방식은 그대로).
        let before = after;
        let outcome = pick(
            &runtime,
            OnboardingPick::RecordKeys {
                keys: "ctrl+shift+space".into(),
            },
        );
        assert_eq!(outcome, PickOutcome::Saved);
        let after = stored(&runtime);
        assert_eq!(
            only_changed(&before, &after, &["hotkeys.record.keys"]),
            [Some(json!("ctrl+shift+space"))]
        );
        let record = runtime
            .assembly()
            .config()
            .config
            .hotkeys
            .record
            .clone()
            .unwrap();
        assert_eq!(record.keys.as_deref(), Some("ctrl+shift+space"));
        assert_eq!(record.mode, talkloft_config::HotkeyMode::Hybrid);

        // 안내의 쓰기는 변경 기록을 남기지 않는다(config.md 「쓰기 경로」).
        assert!(runtime.settings_changes(10).unwrap().is_empty());
    }

    #[test]
    fn picking_the_current_value_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        let before = stored(&runtime);
        // `audio.input_device` 는 새 설정 DB에 저장되지 않은 앱 기본값(`default`)이다. 같은 값을 고르면 키를 만들지
        // 않는다 — 사용자가 정하지 않은 값으로 남아 앱 기본값을 따른다.
        assert_eq!(
            only_changed(&before, &before, &["audio.input_device"]),
            [None]
        );
        let unchanged = [
            OnboardingPick::InputDevice {
                name: "default".into(),
            },
            OnboardingPick::RecordKeys {
                keys: "right_option".into(),
            },
        ];
        for p in unchanged {
            assert_eq!(pick(&runtime, p.clone()), PickOutcome::Unchanged, "{p:?}");
        }
        assert!(stored(&runtime) == before);

        // 이미 저사양 모델이면 다시 쓰지 않는다.
        assert_eq!(
            pick(&runtime, OnboardingPick::LowSpecModel),
            PickOutcome::Saved
        );
        let saved = stored(&runtime);
        assert_eq!(
            pick(&runtime, OnboardingPick::LowSpecModel),
            PickOutcome::Unchanged
        );
        assert!(stored(&runtime) == saved);
    }

    #[test]
    fn a_rerun_keeps_what_was_not_picked_this_time() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        // 처음 안내에서 셋을 바꾸고, 그 뒤 설정 화면에서 다른 값도 바꿨다.
        for p in [
            OnboardingPick::InputDevice {
                name: "USB Mic".into(),
            },
            OnboardingPick::LowSpecModel,
            OnboardingPick::RecordKeys {
                keys: "ctrl+shift+space".into(),
            },
        ] {
            assert_eq!(pick(&runtime, p), PickOutcome::Saved);
        }
        runtime
            .write_settings(Edit::Screen(Change::SetKey {
                path: KeyPath::parse("vad.pause_ms"),
                value: json!(321),
            }))
            .unwrap();
        drop(runtime);

        // 「설정 도우미 다시 실행」: 다음 실행에서 안내를 다시 돌며 입력 장치만 바꾸고, 다른 단계는 지금 값을 그대로
        // 두었다(화면은 지금 값을 다시 고른 것으로 보낸다).
        let runtime = start(dir.path());
        let before = stored(&runtime);
        let outcomes: Vec<_> = [
            OnboardingPick::InputDevice {
                name: "Desk Mic".into(),
            },
            OnboardingPick::LowSpecModel,
            OnboardingPick::RecordKeys {
                keys: "ctrl+shift+space".into(),
            },
        ]
        .into_iter()
        .map(|p| pick(&runtime, p))
        .collect();
        assert_eq!(
            outcomes,
            [
                PickOutcome::Saved,
                PickOutcome::Unchanged,
                PickOutcome::Unchanged
            ]
        );
        let after = stored(&runtime);
        assert_eq!(
            only_changed(&before, &after, &["audio.input_device"]),
            [Some(json!("Desk Mic"))]
        );
        let assembly = runtime.assembly();
        let config = &assembly.config().config;
        assert_eq!(config.vad.pause_ms, 321);
        assert_eq!(
            config.stt.providers["local"].model.as_deref(),
            Some("whisper-small")
        );
    }

    #[test]
    fn a_conflicting_hotkey_is_rejected_with_its_key_path_and_nothing_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        let before = stored(&runtime);
        // 기본 `cancel` 은 `escape` 다.
        let outcome = pick(
            &runtime,
            OnboardingPick::RecordKeys {
                keys: "escape".into(),
            },
        );
        let PickOutcome::Rejected { messages } = outcome else {
            panic!("겹치는 단축키가 저장됐다: {outcome:?}");
        };
        assert!(
            messages.iter().any(|m| m.contains("hotkeys.")),
            "키 경로가 있어야 한다: {messages:?}"
        );
        assert!(stored(&runtime) == before);
        let record = runtime
            .assembly()
            .config()
            .config
            .hotkeys
            .record
            .clone()
            .unwrap();
        assert_eq!(record.keys.as_deref(), Some("right_option"));
    }

    #[test]
    fn a_runtime_without_a_settings_db_reports_an_error() {
        let current = talkloft_config::settings::initial_settings(Platform::MacOs)
            .to_config_set(Platform::MacOs)
            .unwrap()
            .value;
        let error = save(&OnboardingPick::LowSpecModel, &current, |_| {
            Err(SettingsWriteError::NoDatabase)
        })
        .unwrap_err();
        assert!(error.contains("설정 DB"), "{error}");
    }
}
