//! 첫 실행 안내에서 고른 값을 설정 DB에 저장한다(onboarding.md 「단계」 3·4·5·6·7단계). 저장은 설정 화면과 같은
//! 쓰기 경로의 「첫 실행 안내」 길(`Edit::Onboarding`)이다(config.md 「쓰기 경로」).
//!
//! 고른 값이 지금 값과 같으면 쓰지 않는다. 「설정 도우미 다시 실행」은 이번에 바꾼 항목만 저장한다(onboarding.md
//! 「준비 상태와 다시 실행」). 앱 기본값이 채운 키에 같은 값을 쓰면 사용자가 정하지 않은 값이 사용자 값이 되어, 앱 판이
//! 기본값을 바꿔도 따라가지 않는다(config.md 「기본 설정」).

use serde::{Deserialize, Serialize};
use specta::Type;
use talkloft_config::hotkey::canonical_keys;
use talkloft_config::settings::{Change, SttModel};
use talkloft_config::{ConfigSet, KeyPath, Platform};
use talkloft_platform::hotkey::{parse_keys, record_key_refusal};
use talkloft_runtime::settings::{Edit, WriteError};
use talkloft_runtime::{SettingsWriteError, SettingsWritten};

use crate::commands::CommandError;
use crate::model_setup;
use crate::settings_screen::llm::{self, LlmMethod};
use crate::settings_screen::{self, FieldError, FieldErrorCode, HotkeyName};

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
    /// 6단계: 정리 방식. 로컬 서버는 「로컬만」, API 는 「API만」, LLM 없이는 `[]`(onboarding.md 「정리 방식(LLM)」).
    /// 설정 화면의 방식 칸과 같은 키(`llm.chain`)다.
    LlmMethod { method: LlmMethod },
    /// 6단계 로컬 서버: 「찾기」에서 고른 서버 주소(`llm.providers.local.base_url`).
    LocalLlmServer { base_url: String },
    /// 6단계 로컬 서버: 그 서버의 모델 목록에서 고른 모델(`llm.providers.local.model`).
    LocalLlmModel { model: String },
    /// 7단계: 프로필 하나 켜기·끄기(`profiles` 몫의 그 프로필 `enabled`, onboarding.md 「프로필」). 끄기는 `false` 를
    /// 쓰고 켜기는 키를 지운다(앱 기본값이 켜짐). 설정 화면 「프로필」의 켜기 칸과 같은 바꿀 것이다.
    ProfileEnabled { id: String, enabled: bool },
}

/// 저장 결과. 화면이 고른 칸 옆에 보인다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PickOutcome {
    /// 저장했다. `warnings` 는 저장한 뒤의 경고(설정 화면 `Saved::Saved` 와 같은 줄)로, 고른 자리 옆에 보인다.
    Saved { warnings: Vec<String> },
    /// 지금 값과 같아 쓰지 않았다.
    Unchanged,
    /// 검증에 실패해 아무것도 쓰지 않았다(단축키 겹침 등). 설정 화면과 같은 칸 옆 오류다.
    Rejected { errors: Vec<FieldError> },
}

/// 고른 값으로 무엇을 할지.
#[derive(Debug, PartialEq)]
pub enum Decision {
    /// 지금 값과 같다(앱 기본값 포함). 쓰지 않는다.
    Unchanged,
    Write(Change),
    /// 쓰기 전에 거절한다. 칸 옆에 보일 키 경로와 이유.
    Refuse(FieldError),
}

/// 고른 값을 바꿀 것으로.
pub fn decide(
    pick: &OnboardingPick,
    current: &ConfigSet,
    platform: Platform,
) -> Result<Decision, String> {
    let config = &current.config;
    Ok(match pick {
        OnboardingPick::InputDevice { name } => {
            if config.audio.input_device == *name {
                Decision::Unchanged
            } else {
                Decision::Write(Change::SetKey {
                    path: KeyPath::parse("audio.input_device"),
                    value: name.clone().into(),
                })
            }
        }
        OnboardingPick::LowSpecModel => {
            let id = model_setup::low_spec_model()
                .ok_or("카탈로그에 저사양 모델이 없습니다")?
                .id
                .clone();
            let default = &config.stt.default;
            let provider = config.stt.providers.get(default);
            let same = provider.is_some_and(|p| {
                p.model_path.is_none()
                    && p.model
                        .as_deref()
                        .is_some_and(|m| m.eq_ignore_ascii_case(&id))
            });
            // 양자화는 앱이 몰래 바꾸지 않는다. 그 모델에 지금 양자화가 없으면 저장하고도 받지 못하므로 거절한다.
            let quant = provider.and_then(|p| p.quant.as_deref());
            if same {
                Decision::Unchanged
            } else if let Err(error) = model_setup::catalog_target(Some(&id), quant) {
                Decision::Refuse(settings_screen::model_refusal(
                    "config",
                    &format!("stt.providers.{default}.quant"),
                    &error,
                ))
            } else {
                Decision::Write(Change::SetSttModel(SttModel::Catalog(id)))
            }
        }
        OnboardingPick::RecordKeys { keys } => {
            const PATH: &str = "hotkeys.record";
            let refuse = |error: FieldError| Ok(Decision::Refuse(error));
            let path = format!("{PATH}.keys");
            let hotkey = match parse_keys(keys, platform) {
                Ok(hotkey) => hotkey,
                Err(error) => {
                    return refuse(FieldError::config(&path, FieldErrorCode::of_keys(&error)));
                }
            };
            if let Some(reason) = record_key_refusal(&hotkey) {
                return refuse(settings_screen::hotkey_refusal("config", &path, reason));
            }
            // 별칭·순서가 달라도(`right_alt` = `right_option`) 같은 단축키면 같은 값이다.
            let now = config
                .hotkeys
                .record
                .as_ref()
                .and_then(|b| b.keys.as_deref())
                .and_then(|now| canonical_keys(now).ok());
            if now.is_some() && now == canonical_keys(keys).ok() {
                Decision::Unchanged
            } else if let Some(taken) =
                settings_screen::screen_hotkey_taken(current, HotkeyName::Record, keys)
            {
                return refuse(FieldError::config(&path, taken));
            } else {
                // 저장된 `hotkeys.record` 가 줄임 꼴(`record: f13`)·`null`·없음이어도 쓰고, 방식은 그대로 둔다.
                Decision::Write(Change::SetHotkeyBinding {
                    path: KeyPath::parse(PATH),
                    keys: Some(keys.clone().into()),
                    mode: None,
                })
            }
        }
        OnboardingPick::LlmMethod { method } => {
            let chain = method.chain();
            if config.llm.chain == chain {
                Decision::Unchanged
            } else {
                Decision::Write(set_key("llm.chain", chain.into()))
            }
        }
        OnboardingPick::LocalLlmServer { base_url } => {
            let local = config.llm.providers.get(llm::LOCAL_PROVIDER);
            match llm::base_url(base_url) {
                Err(code) => Decision::Refuse(FieldError::config(llm::LOCAL_BASE_URL_KEY, code)),
                Ok(url) if local.and_then(|p| p.base_url.as_deref()) == Some(url.as_str()) => {
                    Decision::Unchanged
                }
                Ok(url) => Decision::Write(set_key(llm::LOCAL_BASE_URL_KEY, url.into())),
            }
        }
        OnboardingPick::LocalLlmModel { model } => {
            let local = config.llm.providers.get(llm::LOCAL_PROVIDER);
            match llm::model_name(model) {
                Err(code) => Decision::Refuse(FieldError::config(llm::LOCAL_MODEL_KEY, code)),
                Ok(model) if local.is_some_and(|p| p.model == model) => Decision::Unchanged,
                Ok(model) => Decision::Write(set_key(llm::LOCAL_MODEL_KEY, model.into())),
            }
        }
        OnboardingPick::ProfileEnabled { id, enabled } => match current.profiles.get(id) {
            // 안내를 연 뒤 다른 곳에서 지웠다. 쓰기 경로도 거부하지만 여기서 칸 옆 오류로 보인다.
            None => Decision::Refuse(FieldError::coded(
                "profiles",
                "enabled",
                FieldErrorCode::ProfileGone,
            )),
            Some(profile) if profile.enabled == *enabled => Decision::Unchanged,
            // 켜기는 키를 지운다(앱 기본값이 켜짐). 껐다 다시 켠 프로필에 처음에 없던 `enabled: true` 를 남기지 않는다.
            Some(_) if *enabled => Decision::Write(Change::RemoveProfileKey {
                id: id.clone(),
                path: KeyPath::parse("enabled"),
            }),
            Some(_) => Decision::Write(Change::SetProfileKey {
                id: id.clone(),
                path: KeyPath::parse("enabled"),
                value: false.into(),
            }),
        },
    })
}

fn set_key(dotted: &str, value: serde_json::Value) -> Change {
    Change::SetKey {
        path: KeyPath::parse(dotted),
        value,
    }
}

/// 고른 값을 쓰기 경로로 저장한다. `current` 는 지금 저장된 설정(`Runtime::stored_settings`), `write` 는 쓰기 경로
/// (앱은 `Services::write_settings` — 커밋한 뒤 단축키·STT 를 새 설정에 맞춘다).
pub fn save(
    pick: &OnboardingPick,
    current: &ConfigSet,
    platform: Platform,
    write: impl FnOnce(Edit) -> Result<SettingsWritten, SettingsWriteError>,
) -> Result<PickOutcome, CommandError> {
    let change =
        match decide(pick, current, platform).map_err(|e| CommandError::Internal.logged(e))? {
            Decision::Unchanged => return Ok(PickOutcome::Unchanged),
            Decision::Refuse(error) => {
                return Ok(PickOutcome::Rejected {
                    errors: vec![error],
                });
            }
            Decision::Write(change) => change,
        };
    match write(Edit::Onboarding(change)) {
        Ok(written) => Ok(PickOutcome::Saved {
            warnings: settings_screen::written_warnings(&written),
        }),
        Err(SettingsWriteError::Write(WriteError::Invalid(diagnostics))) => {
            Ok(PickOutcome::Rejected {
                errors: FieldError::from_diagnostics(&diagnostics),
            })
        }
        Err(error) => Err(CommandError::of_settings_write(error)),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::Path;
    use std::sync::Arc;

    use serde_json::{Value, json};
    use talkloft_config::Platform;
    use talkloft_config::settings::{PartValue, Settings};
    use talkloft_engine::supervisor::SupervisorOptions;
    use talkloft_runtime::secrets::MemorySecretStore;
    use talkloft_runtime::{Paths, Runtime, RuntimeOptions, Secrets, SettingsSource};

    use super::*;

    /// 경고 없이 저장했다.
    const SAVED: PickOutcome = PickOutcome::Saved {
        warnings: Vec::new(),
    };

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
        save(&pick, &current, Platform::MacOs, |edit| {
            runtime.write_settings(edit)
        })
        .unwrap()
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
        assert_eq!(outcome, SAVED);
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
        assert_eq!(pick(&runtime, OnboardingPick::LowSpecModel), SAVED);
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
        assert_eq!(outcome, SAVED);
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
        assert_eq!(pick(&runtime, OnboardingPick::LowSpecModel), SAVED);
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
            assert_eq!(pick(&runtime, p), SAVED);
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
            [SAVED, PickOutcome::Unchanged, PickOutcome::Unchanged]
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
        let PickOutcome::Rejected { errors } = outcome else {
            panic!("겹치는 단축키가 저장됐다: {outcome:?}");
        };
        assert!(
            errors
                .iter()
                .any(|e| e.part == "config" && e.path.starts_with("hotkeys.")),
            "키 경로가 있어야 한다: {errors:?}"
        );
        assert!(
            errors.iter().all(|e| !e.message.starts_with("hotkeys.")),
            "키 경로는 이유와 따로 온다: {errors:?}"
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

    /// 녹음 단축키를 녹음 중 두 키와 같은 키로 고르면 설정 화면과 같은 까닭으로 거부한다.
    #[test]
    fn a_record_key_that_takes_a_recording_key_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        screen(&runtime, "hotkeys.finish_recording", json!("f5"));
        let before = stored(&runtime);
        assert_eq!(
            pick(&runtime, record_keys("f5")),
            PickOutcome::Rejected {
                errors: vec![FieldError::config(
                    "hotkeys.record.keys",
                    FieldErrorCode::HotkeyTaken {
                        by: settings_screen::YieldView::Hotkey {
                            name: HotkeyName::FinishRecording
                        }
                    }
                )]
            }
        );
        assert!(stored(&runtime) == before);
    }

    /// 패널 단축키(D-92)와 같은 키도 같다.
    #[test]
    fn a_record_key_that_takes_a_panel_key_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        let before = stored(&runtime);
        let keys = format!("{}+j", Platform::current().primary_modifier());
        assert_eq!(
            pick(&runtime, record_keys(&keys)),
            PickOutcome::Rejected {
                errors: vec![FieldError::config(
                    "hotkeys.record.keys",
                    FieldErrorCode::HotkeyTaken {
                        by: settings_screen::YieldView::Hotkey {
                            name: HotkeyName::PanelEditSelection
                        }
                    }
                )]
            }
        );
        assert!(stored(&runtime) == before);
    }

    fn screen(runtime: &Runtime, path: &str, value: Value) {
        runtime
            .write_settings(Edit::Screen(Change::SetKey {
                path: KeyPath::parse(path),
                value,
            }))
            .unwrap();
    }

    fn record_keys(keys: &str) -> OnboardingPick {
        OnboardingPick::RecordKeys { keys: keys.into() }
    }

    fn stored_record(runtime: &Runtime) -> Option<Value> {
        stored(runtime)
            .config
            .get("hotkeys")
            .and_then(|h| h.get("record"))
            .cloned()
    }

    /// 저장된 `hotkeys.record` 가 줄임 꼴(`record: f13`)·`null`·`{ keys, mode }` 어느 꼴이어도 키를 바꾸고, 저장된
    /// 방식은 그대로 둔다.
    #[test]
    fn record_keys_are_saved_whatever_shape_the_stored_binding_has() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        let mode = |runtime: &Runtime| {
            runtime
                .assembly()
                .config()
                .config
                .hotkeys
                .record
                .clone()
                .unwrap()
                .mode
        };

        screen(&runtime, "hotkeys.record", json!("f13"));
        assert_eq!(pick(&runtime, record_keys("ctrl+shift+space")), SAVED);
        assert_eq!(
            stored_record(&runtime),
            Some(json!({ "keys": "ctrl+shift+space" }))
        );

        screen(&runtime, "hotkeys.record", Value::Null);
        assert_eq!(pick(&runtime, record_keys("ctrl+shift+space")), SAVED);
        assert_eq!(
            stored_record(&runtime),
            Some(json!({ "keys": "ctrl+shift+space" }))
        );

        screen(
            &runtime,
            "hotkeys.record",
            json!({ "keys": "right_option", "mode": "toggle" }),
        );
        assert_eq!(pick(&runtime, record_keys("cmd+shift+k")), SAVED);
        assert_eq!(
            stored_record(&runtime),
            Some(json!({ "keys": "cmd+shift+k", "mode": "toggle" }))
        );
        assert_eq!(mode(&runtime), talkloft_config::HotkeyMode::Toggle);
        // 실행 중 구성도 새 키다(다음 연습부터 쓴다).
        let record = runtime
            .assembly()
            .config()
            .config
            .hotkeys
            .record
            .clone()
            .unwrap();
        assert_eq!(record.keys.as_deref(), Some("cmd+shift+k"));
    }

    /// hotkeys-profiles.md 「단축키 종류」: 수정 키 없는 키는 F 키만 녹음 단축키로 받는다. 거절하면 아무것도 쓰지 않는다.
    #[test]
    fn a_bare_typing_key_is_refused_as_the_record_hotkey() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        let before = stored(&runtime);
        for keys in ["a", "space", "enter", "shift+a", "not-a-key"] {
            let outcome = pick(&runtime, record_keys(keys));
            let PickOutcome::Rejected { errors } = &outcome else {
                panic!("{keys}: {outcome:?}");
            };
            assert_eq!(errors.len(), 1, "{errors:?}");
            assert_eq!(errors[0].part, "config");
            assert_eq!(errors[0].path, "hotkeys.record.keys");
            assert!(!errors[0].message.is_empty());
        }
        assert!(stored(&runtime) == before);
        assert_eq!(pick(&runtime, record_keys("f13")), SAVED);
    }

    /// 별칭·순서만 다른 같은 단축키는 쓰지 않는다(hotkeys-profiles.md 「단축키 종류」의 정규화).
    #[test]
    fn the_same_hotkey_spelled_differently_is_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        assert_eq!(
            pick(&runtime, record_keys("right_alt")),
            PickOutcome::Unchanged
        );
        screen(&runtime, "hotkeys.record.keys", json!("ctrl+shift+space"));
        let before = stored(&runtime);
        assert_eq!(
            pick(&runtime, record_keys("shift+control+space")),
            PickOutcome::Unchanged
        );
        assert!(stored(&runtime) == before);
    }

    /// 저사양 모델은 `stt.default` 가 가리키는 제공자의 `model` 로 쓰고, 그 제공자의 `model_path` 는 지운다. 다른
    /// 제공자는 건드리지 않는다.
    #[test]
    fn the_low_spec_model_replaces_a_model_path_on_the_default_provider() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        let gguf = dir.path().join("mine.gguf").display().to_string();
        screen(
            &runtime,
            "stt.providers.mine",
            json!({ "type": "transcribe_cpp", "model_path": gguf, "quant": "q8_0" }),
        );
        screen(&runtime, "stt.default", json!("mine"));
        let before = stored(&runtime);

        assert_eq!(pick(&runtime, OnboardingPick::LowSpecModel), SAVED);
        let after = stored(&runtime);
        assert_eq!(
            only_changed(
                &before,
                &after,
                &["stt.providers.mine.model", "stt.providers.mine.model_path"]
            ),
            [Some(json!("whisper-small")), None]
        );
        let assembly = runtime.assembly();
        let providers = &assembly.config().config.stt.providers;
        assert_eq!(providers["mine"].model.as_deref(), Some("whisper-small"));
        assert_eq!(providers["mine"].model_path, None);
        assert_eq!(providers["local"].model.as_deref(), Some("qwen3-asr-1.7b"));
    }

    /// 지금 양자화가 그 모델에 없으면 저장하고도 받지 못하므로 거절한다(양자화는 앱이 바꾸지 않는다).
    #[test]
    fn the_low_spec_model_is_refused_when_the_current_quant_does_not_exist_for_it() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        screen(&runtime, "stt.providers.local.quant", json!("bf16"));
        let before = stored(&runtime);
        let outcome = pick(&runtime, OnboardingPick::LowSpecModel);
        let PickOutcome::Rejected { errors } = &outcome else {
            panic!("{outcome:?}");
        };
        assert_eq!(errors[0].path, "stt.providers.local.quant", "{errors:?}");
        assert!(stored(&runtime) == before);
    }

    // --- 6단계 정리 방식(LLM) (onboarding.md 「정리 방식(LLM)」) -------------------------------------------

    fn method(method: LlmMethod) -> OnboardingPick {
        OnboardingPick::LlmMethod { method }
    }

    /// 로컬 서버 → 「로컬만」(주소·모델), API → 「API만」, LLM 없이 → `[]`. 각 고르기는 설정 화면과 같은 키 하나만 쓴다.
    #[test]
    fn step_six_writes_the_same_keys_as_the_settings_screen() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());

        let before = stored(&runtime);
        let outcome = pick(
            &runtime,
            OnboardingPick::LocalLlmServer {
                base_url: "http://localhost:1234/v1".into(),
            },
        );
        assert_eq!(outcome, SAVED);
        let after = stored(&runtime);
        assert_eq!(
            only_changed(&before, &after, &["llm.providers.local.base_url"]),
            [Some(json!("http://localhost:1234/v1"))]
        );

        let before = after;
        let outcome = pick(
            &runtime,
            OnboardingPick::LocalLlmModel {
                model: "qwen3:8b".into(),
            },
        );
        assert_eq!(outcome, SAVED);
        let after = stored(&runtime);
        assert_eq!(
            only_changed(&before, &after, &["llm.providers.local.model"]),
            [Some(json!("qwen3:8b"))]
        );

        for (m, chain) in [
            (LlmMethod::LocalOnly, json!(["local"])),
            (LlmMethod::ApiOnly, json!(["anthropic-fast"])),
            (LlmMethod::NoLlm, json!([])),
        ] {
            let before = stored(&runtime);
            assert_eq!(pick(&runtime, method(m)), SAVED, "{m:?}");
            let after = stored(&runtime);
            assert_eq!(only_changed(&before, &after, &["llm.chain"]), [Some(chain)]);
            assert_eq!(runtime.assembly().config().config.llm.chain, m.chain());
        }
        // 안내의 쓰기는 변경 기록을 남기지 않는다.
        assert!(runtime.settings_changes(10).unwrap().is_empty());
    }

    /// 「설정 도우미 다시 실행」: 지금 값과 같은 방식·주소·모델은 쓰지 않는다.
    #[test]
    fn step_six_writes_nothing_when_the_pick_is_the_current_value() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        let before = stored(&runtime);
        for p in [
            // 새 설정 DB의 체인은 「API 먼저」다.
            method(LlmMethod::ApiThenLocal),
            OnboardingPick::LocalLlmServer {
                base_url: " http://localhost:11434/v1 ".into(),
            },
            OnboardingPick::LocalLlmModel {
                model: "gemma4:e4b".into(),
            },
        ] {
            assert_eq!(pick(&runtime, p.clone()), PickOutcome::Unchanged, "{p:?}");
        }
        assert!(stored(&runtime) == before);

        assert_eq!(pick(&runtime, method(LlmMethod::LocalOnly)), SAVED);
        assert_eq!(
            pick(&runtime, method(LlmMethod::LocalOnly)),
            PickOutcome::Unchanged
        );
    }

    #[test]
    fn step_six_refuses_an_unusable_address_or_empty_model() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        let before = stored(&runtime);
        for (p, key) in [
            (
                OnboardingPick::LocalLlmServer {
                    base_url: "localhost:11434".into(),
                },
                "llm.providers.local.base_url",
            ),
            (
                OnboardingPick::LocalLlmModel { model: " ".into() },
                "llm.providers.local.model",
            ),
        ] {
            let outcome = pick(&runtime, p);
            let PickOutcome::Rejected { errors } = &outcome else {
                panic!("{outcome:?}");
            };
            assert_eq!(errors[0].path, key);
        }
        assert!(stored(&runtime) == before);
    }

    // --- 7단계 프로필 (onboarding.md 「프로필」) ---------------------------------------------------------

    fn profile_body(runtime: &Runtime, id: &str) -> serde_json::Map<String, Value> {
        stored(runtime)
            .profiles
            .items
            .into_iter()
            .find(|e| e.key == id)
            .unwrap()
            .body
    }

    /// 켜기·끄기는 그 프로필의 `enabled` 하나만 쓴다. 지금 값(앱 기본값 포함)과 같으면 쓰지 않는다.
    #[test]
    fn step_seven_writes_only_the_enabled_key_and_skips_the_current_value() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        let before = stored(&runtime);
        // messenger 는 `enabled` 를 저장하지 않았다(앱 기본값 켜짐). 켜기를 골라도 키를 만들지 않는다.
        let on = |id: &str, enabled| OnboardingPick::ProfileEnabled {
            id: id.into(),
            enabled,
        };
        assert_eq!(
            pick(&runtime, on("messenger", true)),
            PickOutcome::Unchanged
        );
        // ai_coding 은 `enabled: true` 를 적어 두었다.
        assert_eq!(
            pick(&runtime, on("ai_coding", true)),
            PickOutcome::Unchanged
        );
        assert!(stored(&runtime) == before);

        assert_eq!(pick(&runtime, on("messenger", false)), SAVED);
        let after = stored(&runtime);
        assert!(after.config == before.config && after.dictionary == before.dictionary);
        assert_eq!(profile_body(&runtime, "messenger")["enabled"], json!(false));
        let mut rest = after.profiles.clone();
        rest.items.retain(|e| e.key != "messenger");
        let mut was = before.profiles.clone();
        was.items.retain(|e| e.key != "messenger");
        assert!(rest == was, "다른 프로필은 그대로다");
        assert!(
            !runtime
                .assembly()
                .config()
                .profiles
                .get("messenger")
                .unwrap()
                .enabled
        );
        assert_eq!(
            pick(&runtime, on("messenger", false)),
            PickOutcome::Unchanged
        );

        // 다시 켜면 `enabled: true` 를 쓰지 않고 키를 지운다 — 처음 값(키 없음)으로 돌아간다.
        assert_eq!(pick(&runtime, on("messenger", true)), SAVED);
        assert!(!profile_body(&runtime, "messenger").contains_key("enabled"));
        assert!(stored(&runtime) == before, "껐다 켜면 처음 값 그대로");
        assert!(
            runtime
                .assembly()
                .config()
                .profiles
                .get("messenger")
                .unwrap()
                .enabled
        );
        // `enabled: true` 를 적어 둔 프로필도 껐다 켜면 키가 없어진다(읽는 값은 같은 켜짐).
        assert_eq!(pick(&runtime, on("ai_coding", false)), SAVED);
        assert_eq!(pick(&runtime, on("ai_coding", true)), SAVED);
        assert!(!profile_body(&runtime, "ai_coding").contains_key("enabled"));
        assert!(runtime.settings_changes(10).unwrap().is_empty());
    }

    #[test]
    fn step_seven_refuses_a_profile_that_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        let outcome = pick(
            &runtime,
            OnboardingPick::ProfileEnabled {
                id: "gone".into(),
                enabled: false,
            },
        );
        let PickOutcome::Rejected { errors } = outcome else {
            panic!("{outcome:?}");
        };
        assert_eq!(errors[0].part, "profiles");
    }

    #[test]
    fn a_runtime_without_a_settings_db_reports_an_error() {
        let current = talkloft_config::settings::initial_settings(Platform::MacOs)
            .to_config_set(Platform::MacOs)
            .unwrap()
            .value;
        let error = save(
            &OnboardingPick::LowSpecModel,
            &current,
            Platform::MacOs,
            |_| Err(SettingsWriteError::NoDatabase),
        )
        .unwrap_err();
        assert_eq!(error, CommandError::Internal);
    }

    /// 저장한 뒤의 경고(반영 진단)는 결과에 실려 고른 자리 옆에 보인다(onboarding.md 「단계」의 화면 목록(반영 경고)).
    #[test]
    fn a_saved_pick_carries_the_warnings_of_the_reload() {
        use crate::settings_screen::{ReplacementView, ScreenEdit, change_for};
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        // 컴파일되지 않는 정규식 규칙은 저장되지만 경고가 붙는다(설정 화면과 같은 쓰기).
        let loaded = runtime.stored_settings().unwrap();
        let change = change_for(
            &ScreenEdit::PutReplacement {
                replacement: ReplacementView {
                    pattern: "(열린".into(),
                    to: "x".into(),
                    regex: true,
                    particles: true,
                },
            },
            &loaded,
            Platform::MacOs,
        )
        .unwrap();
        runtime.write_settings(Edit::Screen(change)).unwrap();

        let outcome = pick(
            &runtime,
            OnboardingPick::InputDevice {
                name: "USB Mic".into(),
            },
        );
        let PickOutcome::Saved { warnings } = &outcome else {
            panic!("{outcome:?}");
        };
        assert!(
            warnings.iter().any(|w| w.contains("replacements")),
            "{warnings:?}"
        );
    }

    /// 이미 있던 단축키 겹침은 무관한 단계에서 고른 자리 옆에 나오지 않는다. 까닭은 설정의 그 단축키 줄이 보인다.
    #[test]
    fn a_pick_does_not_repeat_a_stored_hotkey_overlap() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = start(dir.path());
        let mut config = runtime.stored_settings().unwrap().settings.config;
        config.insert("hotkeys".into(), json!({ "cancel": "tab" }));
        runtime
            .write_settings(Edit::Import(Change::ReplaceParts(vec![PartValue::Config(
                config,
            )])))
            .unwrap();
        assert_eq!(
            runtime.stored_settings().unwrap().warnings.len(),
            1,
            "저장된 설정에는 겹침 경고가 있다"
        );
        assert_eq!(
            pick(
                &runtime,
                OnboardingPick::InputDevice {
                    name: "USB Mic".into(),
                },
            ),
            SAVED
        );
    }
}
