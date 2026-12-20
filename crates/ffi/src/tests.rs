//! ffi 겉면을 Rust 라이브러리로 부르는 시험(D-72 「결과가 같은지 보는 방법」의 호스트 CI 층). 임시 데이터 폴더와
//! 가짜 콜백을 쓴다 — 키체인·네트워크·실제 데이터 폴더를 건드리지 않는다. Kotlin 이 나르는 자리(JVM 시험)는 작업 E 다.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use talkloft_core::Sensitive;

use crate::logging::SinkLayer;
use crate::*;

const CANARY: &str = "sk-ant-CANARY-ffi-7d21";

#[derive(Default)]
pub(crate) struct FakeSecrets {
    entries: Mutex<HashMap<String, String>>,
    /// `set` 을 부른 이름(차례대로). 넣었다 지운 것도 남는다.
    sets: Mutex<Vec<String>>,
    fail: bool,
    /// 읽기·쓰기·지우기가 모두 실패하는 이름.
    broken: Mutex<Vec<String>>,
    /// `set` 만 실패하는 이름.
    unwritable: Mutex<Vec<String>>,
}

impl SecretStore for Arc<FakeSecrets> {
    fn get(&self, name: String) -> Result<Option<String>, SecretStoreError> {
        if self.fail || self.is_broken(&name) {
            return Err(locked());
        }
        Ok(self.entries.lock().unwrap().get(&name).cloned())
    }

    fn set(&self, name: String, value: String) -> Result<(), SecretStoreError> {
        if self.fail || self.is_broken(&name) || self.unwritable.lock().unwrap().contains(&name) {
            return Err(locked());
        }
        self.sets.lock().unwrap().push(name.clone());
        self.entries.lock().unwrap().insert(name, value);
        Ok(())
    }

    fn delete(&self, name: String) -> Result<bool, SecretStoreError> {
        if self.fail || self.is_broken(&name) {
            return Err(locked());
        }
        Ok(self.entries.lock().unwrap().remove(&name).is_some())
    }
}

impl FakeSecrets {
    fn is_broken(&self, name: &str) -> bool {
        self.broken.lock().unwrap().iter().any(|n| n == name)
    }

    pub(crate) fn break_name(&self, name: &str) {
        self.broken.lock().unwrap().push(name.to_owned());
    }

    pub(crate) fn allow_writes(&self) {
        self.unwritable.lock().unwrap().clear();
    }

    pub(crate) fn refuse_writes(&self, name: &str) {
        self.unwritable.lock().unwrap().push(name.to_owned());
    }

    /// 저장된 값(시험이 토큰이 어디에 있는지 본다).
    pub(crate) fn value(&self, name: &str) -> Option<String> {
        self.entries.lock().unwrap().get(name).cloned()
    }

    /// `set` 을 부른 이름(넣었다 지운 것 포함).
    pub(crate) fn set_calls(&self) -> Vec<String> {
        self.sets.lock().unwrap().clone()
    }

    pub(crate) fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.entries.lock().unwrap().keys().cloned().collect();
        names.sort();
        names
    }
}

fn locked() -> SecretStoreError {
    SecretStoreError::Failed {
        reason: "keystore locked".into(),
    }
}

struct FakeHost;

impl HostInfo for FakeHost {
    fn device_name(&self) -> String {
        "Pixel Test".into()
    }

    fn platform_name(&self) -> String {
        "android".into()
    }
}

pub(crate) struct Opened {
    _dir: tempfile::TempDir,
    pub(crate) data_dir: String,
    pub(crate) secrets: Arc<FakeSecrets>,
    pub(crate) core: Arc<TalkloftCore>,
}

async fn open_with(secrets: FakeSecrets) -> Opened {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("talkloft/data").display().to_string();
    let secrets = Arc::new(secrets);
    let core = open_core(
        data_dir.clone(),
        Box::new(Arc::clone(&secrets)),
        Box::new(FakeHost),
    )
    .await
    .unwrap();
    Opened {
        _dir: dir,
        data_dir,
        secrets,
        core,
    }
}

pub(crate) async fn open() -> Opened {
    open_with(FakeSecrets::default()).await
}

fn config_error(code: &str, key_path: &str) -> TalkloftError {
    TalkloftError::Config {
        code: code.into(),
        key_path: key_path.into(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn open_creates_the_data_folder_and_keeps_the_device_id() {
    let opened = open().await;
    let startup = opened.core.startup();
    assert!(startup.settings_created);
    let first_id = opened.core.device_id();
    assert!(
        std::path::Path::new(&opened.data_dir)
            .join("talkloft.db")
            .exists()
    );
    assert!(
        std::path::Path::new(&opened.data_dir)
            .join("settings.db")
            .exists()
    );
    assert!(
        std::path::Path::new(&opened.data_dir)
            .join("device_id")
            .exists()
    );

    // 같은 폴더를 다시 열면 처음 값을 다시 넣지 않고 같은 기기 ID 다.
    let again = open_core(
        opened.data_dir.clone(),
        Box::new(Arc::clone(&opened.secrets)),
        Box::new(FakeHost),
    )
    .await
    .unwrap();
    assert!(!again.startup().settings_created);
    assert_eq!(again.device_id(), first_id);
}

#[tokio::test(flavor = "multi_thread")]
async fn open_registers_the_device_under_the_host_info_name() {
    let opened = open().await;
    let store = opened.core.host().store().lock().unwrap();
    let this = store
        .get_device(&opened.core.host().device_id())
        .unwrap()
        .expect("이 기기 행");
    assert_eq!(this.name, "Pixel Test");
}

#[tokio::test(flavor = "multi_thread")]
async fn reads_default_profiles_dictionary_and_device_settings() {
    let opened = open().await;
    let profiles = opened.core.profiles().unwrap();
    let ids: Vec<_> = profiles.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["ai_coding", "messenger", "document"]);
    let defaults: Vec<_> = profiles.iter().filter(|p| p.is_default).collect();
    assert_eq!(defaults.len(), 1);
    assert_eq!(defaults[0].id, "messenger");

    let device = opened.core.device_settings().unwrap();
    assert_eq!(device.stt_language.as_deref(), Some("ko"));
    // Android 기본 설정(D-72): STT 는 원격뿐이고 첫 실행에는 원격 서버가 없다.
    assert_eq!(device.stt_mode, "remote_only");
    assert_eq!(device.stt_remote, None);
    assert_eq!(device.llm_chain, ["anthropic-fast", "local"]);
    assert_eq!(device.ui_language, "system");
    // 실행 중 구성에도 전역 단축키와 이 기기 STT 모델 칸이 없다.
    let assembly = opened.core.host().assembly();
    let config = &assembly.config().config;
    assert_eq!(config.hotkeys.registered(), []);
    assert!(
        config.stt.providers.is_empty(),
        "{:?}",
        config.stt.providers
    );

    // 사전 화면은 내 사전(사용자 행)이다. 새 설정 DB 의 처음 사전은 비고 용어는 언어 팩이 채운다(D-76).
    let dictionary = opened.core.dictionary().unwrap();
    assert!(dictionary.terms.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn writes_go_through_the_write_path_and_replace_the_running_assembly() {
    let opened = open().await;
    let core = &opened.core;

    let written = core.add_term("UniFFI".into()).await.unwrap();
    assert!(written.applied);
    assert!(core.dictionary().unwrap().terms.contains(&"UniFFI".into()));
    // 실행 중 구성도 바뀌었다(다음 발화부터 새 사전을 쓴다).
    assert!(
        core.host()
            .assembly()
            .config()
            .dictionary
            .vocabulary
            .contains(&"UniFFI".into())
    );
    core.remove_term("UniFFI".into()).await.unwrap();
    assert!(!core.dictionary().unwrap().terms.contains(&"UniFFI".into()));

    core.put_replacement(ReplacementInput {
        pattern: "유니에프에프아이".into(),
        to: "UniFFI".into(),
        regex: false,
        particles: true,
    })
    .await
    .unwrap();
    let rule = core
        .dictionary()
        .unwrap()
        .replacements
        .into_iter()
        .find(|r| r.pattern == "유니에프에프아이")
        .expect("더한 규칙");
    assert_eq!(rule.to, "UniFFI");
    assert!(rule.particles);
    core.remove_replacement("유니에프에프아이".into())
        .await
        .unwrap();

    core.set_setting(
        "stt.language".into(),
        SettingValue::Text { value: "en".into() },
    )
    .await
    .unwrap();
    assert_eq!(
        core.device_settings().unwrap().stt_language.as_deref(),
        Some("en")
    );
    core.set_setting("stt.language".into(), SettingValue::Null)
        .await
        .unwrap();
    assert_eq!(core.device_settings().unwrap().stt_language, None);
    core.remove_setting("stt.language".into()).await.unwrap();
    assert_eq!(
        core.device_settings().unwrap().stt_language.as_deref(),
        Some("ko")
    );

    core.add_profile("android_chat".into(), Some("채팅".into()))
        .await
        .unwrap();
    core.set_profile_key(
        "android_chat".into(),
        "llm.style".into(),
        SettingValue::Text {
            value: "casual".into(),
        },
    )
    .await
    .unwrap();
    core.set_default_profile(Some("android_chat".into()))
        .await
        .unwrap();
    let added = core
        .profiles()
        .unwrap()
        .into_iter()
        .find(|p| p.id == "android_chat")
        .expect("더한 프로필");
    assert_eq!(added.name, "채팅");
    assert_eq!(added.style.as_deref(), Some("casual"));
    assert!(added.is_default);
    core.remove_profile_key("android_chat".into(), "llm.style".into())
        .await
        .unwrap();
    core.remove_profile("android_chat".into()).await.unwrap();
    assert!(
        core.profiles()
            .unwrap()
            .iter()
            .all(|p| p.id != "android_chat")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn refusals_carry_a_code_and_key_path_and_write_nothing() {
    let opened = open().await;
    let core = &opened.core;
    let before = core.device_settings().unwrap();

    assert_eq!(
        core.set_setting(
            "stt.mode".into(),
            SettingValue::Text {
                value: "nope".into()
            }
        )
        .await
        .unwrap_err(),
        config_error("invalid", "stt.mode")
    );
    assert_eq!(
        core.add_profile("messenger".into(), None)
            .await
            .unwrap_err(),
        config_error("profile_exists", "")
    );
    assert_eq!(
        core.set_profile_key(
            "없는-프로필".into(),
            "llm.style".into(),
            SettingValue::Text {
                value: "casual".into()
            }
        )
        .await
        .unwrap_err(),
        config_error("no_profile", "")
    );
    assert_eq!(core.device_settings().unwrap(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn desktop_only_and_content_keys_are_refused() {
    let opened = open().await;
    let core = &opened.core;
    let on = SettingValue::Text {
        value: "right_option".into(),
    };

    for (path, shown) in [
        ("hotkeys.record.keys", "hotkeys.record.keys"),
        ("hotkeys", "hotkeys"),
        ("logging.content_debug_until", "logging.content_debug_until"),
        ("history.keep_recent_audio", "history.keep_recent_audio"),
        ("history.keep_audio", "history.keep_audio"),
    ] {
        assert_eq!(
            core.set_setting(path.into(), on.clone()).await.unwrap_err(),
            config_error("desktop_only", shown),
            "{path}"
        );
        assert_eq!(
            core.remove_setting(path.into()).await.unwrap_err(),
            config_error("desktop_only", shown),
            "{path}"
        );
    }
    for path in ["hotkey", "hotkey.keys", "output.mode"] {
        assert_eq!(
            core.set_profile_key("messenger".into(), path.into(), on.clone())
                .await
                .unwrap_err(),
            config_error("desktop_only", path),
        );
    }
    assert_eq!(
        core.set_profile_key(
            "messenger".into(),
            "llm.instructions".into(),
            SettingValue::Text {
                value: "지시문".into()
            }
        )
        .await
        .unwrap_err(),
        config_error("content_field", "llm.instructions"),
    );
    // 이름이 겹칠 뿐인 다른 키는 거절하지 않는다.
    // 데스크톱 전용 칸의 조상을 통째로 쓰거나 지우면 그 칸도 바뀌므로 거절한다.
    for path in ["history", "logging"] {
        assert_eq!(
            core.remove_setting(path.into()).await.unwrap_err(),
            config_error("desktop_only", path),
        );
        assert_eq!(
            core.set_setting(path.into(), SettingValue::Null)
                .await
                .unwrap_err(),
            config_error("desktop_only", path),
        );
    }
    assert_eq!(
        core.remove_profile_key("messenger".into(), "llm".into())
            .await
            .unwrap_err(),
        config_error("content_field", "llm"),
    );
    // 빈 경로는 쓰기 경로가 거절한다(파일 최상위는 칸이 아니다).
    assert_eq!(
        core.remove_setting("".into()).await.unwrap_err(),
        config_error("not_a_key", ""),
    );
    core.set_setting(
        "history.retention_days".into(),
        SettingValue::Integer { value: 30 },
    )
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn api_keys_are_put_reported_and_deleted_through_the_secret_store() {
    let opened = open().await;
    let core = &opened.core;
    let state = |keys: &[ApiKeyView], name: &str| {
        keys.iter()
            .find(|k| k.name == name)
            .map(|k| (k.source, k.state))
    };

    let keys = core.api_keys().await.unwrap();
    assert_eq!(
        state(&keys, "anthropic"),
        Some((KeySource::Keychain, KeyState::Missing))
    );
    assert!(
        core.startup()
            .key_problem_providers
            .contains(&"anthropic-fast".into())
    );

    let written = core
        .set_api_key(" anthropic ".into(), format!("  {CANARY}\n"))
        .await
        .unwrap();
    assert!(written.applied);
    assert!(
        !written
            .key_problem_providers
            .contains(&"anthropic-fast".into())
    );
    // 공백을 떼고 Kotlin 저장소에 쓴다.
    assert_eq!(
        opened
            .secrets
            .entries
            .lock()
            .unwrap()
            .get("anthropic")
            .map(String::as_str),
        Some(CANARY)
    );
    let keys = core.api_keys().await.unwrap();
    assert_eq!(
        state(&keys, "anthropic"),
        Some((KeySource::Keychain, KeyState::Present))
    );
    // 상태 어디에도 값이 없다.
    assert!(!format!("{keys:?} {written:?}").contains("CANARY"));

    let removed = core.delete_api_key("anthropic".into()).await.unwrap();
    assert!(removed.deleted);
    // 다시 만든 구성이 함께 온다: 키를 잃은 제공자가 키 문제로 보인다.
    assert!(removed.write.applied);
    assert!(
        removed
            .write
            .key_problem_providers
            .contains(&"anthropic-fast".into())
    );
    assert!(
        !core
            .delete_api_key("anthropic".into())
            .await
            .unwrap()
            .deleted
    );
    let keys = core.api_keys().await.unwrap();
    assert_eq!(
        state(&keys, "anthropic").map(|s| s.1),
        Some(KeyState::Missing)
    );

    assert_eq!(
        core.set_api_key("anthropic".into(), " \n".into())
            .await
            .unwrap_err(),
        config_error("empty_key", "")
    );
    assert_eq!(
        core.set_api_key("  ".into(), CANARY.into())
            .await
            .unwrap_err(),
        config_error("empty_key_name", "")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unreadable_secret_store_is_not_reported_as_missing() {
    let opened = open_with(FakeSecrets {
        fail: true,
        ..FakeSecrets::default()
    })
    .await;
    let core = &opened.core;
    let keys = core.api_keys().await.unwrap();
    let anthropic = keys.iter().find(|k| k.name == "anthropic").unwrap();
    assert_eq!(anthropic.state, KeyState::Unreadable);

    let error = core
        .set_api_key("anthropic".into(), CANARY.into())
        .await
        .unwrap_err();
    assert_eq!(
        error,
        TalkloftError::Auth {
            reference: "keychain:anthropic".into()
        }
    );
    assert!(!format!("{error} {error:?}").contains("CANARY"));
}

#[test]
fn sensitive_text_hides_its_content_from_debug() {
    let text = SensitiveText::new("안녕하세요 UniFFI".into());
    assert_eq!(text.expose(), "안녕하세요 UniFFI");
    assert_eq!(text.char_len(), 12);
    assert!(!text.is_empty());
    assert_eq!(format!("{text:?}"), "<redacted len=12>");

    let wrapped = SensitiveText::wrap(Sensitive::new(String::new()));
    assert!(wrapped.is_empty());
    assert_eq!(wrapped.to_sensitive().expose(), "");
}

pub(crate) struct Captured(pub(crate) Arc<Mutex<Vec<(LogLevel, String, String)>>>);

impl LogSink for Captured {
    fn log(&self, level: LogLevel, target: String, message: String) -> Result<(), LogSinkError> {
        self.0.lock().unwrap().push((level, target, message));
        Ok(())
    }
}

/// Kotlin 구현이 예외를 던지는 로그 출구. UniFFI 는 그 예외를 `From<UnexpectedUniFFICallbackError>` 로 옮긴다.
struct Throwing;

impl LogSink for Throwing {
    fn log(&self, _: LogLevel, _: String, _: String) -> Result<(), LogSinkError> {
        Err(LogSinkError::from(
            uniffi::UnexpectedUniFFICallbackError::new("java.lang.IllegalStateException"),
        ))
    }
}

/// 로그 출구가 실패해도 로그를 낸 쪽이 패닉하지 않는다. 예전 꼴(반환 없는 `log`)이면 UniFFI 가 Kotlin 예외를
/// 패닉으로 바꿨다 — 아래 둘째 단언이 그 변환을 직접 본다.
#[test]
fn a_failing_log_sink_does_not_panic_the_caller() {
    use tracing_subscriber::layer::SubscriberExt;
    use uniffi::{LiftReturn, UnexpectedUniFFICallbackError};

    let subscriber = tracing_subscriber::registry().with(SinkLayer(Arc::new(Throwing)));
    tracing::subscriber::with_default(subscriber, || {
        tracing::warn!("출구가 실패해도 이어간다");
    });

    // UniFFI 가 Kotlin 예외(UNEXPECTED_ERROR)를 옮기는 길: `Result` 반환이면 `Err`, 반환이 없으면 패닉이다.
    let lifted = <Result<(), LogSinkError> as LiftReturn<crate::UniFfiTag>>::handle_callback_unexpected_error(
        UnexpectedUniFFICallbackError::new("boom"),
    );
    assert_eq!(lifted, Err(LogSinkError::Failed));
    let unit = std::panic::catch_unwind(|| {
        <() as LiftReturn<crate::UniFfiTag>>::handle_callback_unexpected_error(
            UnexpectedUniFFICallbackError::new("boom"),
        )
    });
    assert!(unit.is_err(), "반환 없는 콜백은 패닉한다");
}

#[test]
fn the_log_sink_gets_redacted_lines() {
    use tracing_subscriber::layer::SubscriberExt;

    let lines = Arc::new(Mutex::new(Vec::new()));
    let subscriber =
        tracing_subscriber::registry().with(SinkLayer(Arc::new(Captured(Arc::clone(&lines)))));
    tracing::subscriber::with_default(subscriber, || {
        let transcript = Sensitive::new("받아쓴 비밀 문장".to_owned());
        tracing::warn!(text = ?transcript, chunks = 3, "전사가 끝났다");
        tracing::info!(target: "talkloft_host::assembly", "준비 운전");
    });

    let lines = lines.lock().unwrap();
    assert_eq!(lines.len(), 2);
    let (level, target, message) = &lines[0];
    assert_eq!(*level, LogLevel::Warn);
    assert_eq!(target, "talkloft_ffi::tests");
    assert_eq!(message, "전사가 끝났다 text=<redacted len=9> chunks=3");
    assert!(!message.contains("비밀"));
    assert_eq!(lines[1].1, "talkloft_host::assembly");
    assert_eq!(lines[1].2, "준비 운전");
}

#[test]
fn ffi_version_is_the_crate_version() {
    assert_eq!(ffi_version(), env!("CARGO_PKG_VERSION"));
}

/// Android 기본 YAML(`crates/config/defaults/config.android.yaml`)은 Android 규칙으로 경고 없이 읽힌다. 데스크톱 규칙으로
/// 읽으면 Android 가 보지 않는 세 자리(이 기기 STT 모델 `stt.default`, 원격 방식의 `stt.remote` 필수, 기본 프로필
/// `ai_coding` 의 `stt.provider: local`)에서만 걸린다 — 데스크톱 검증은 그대로이고, Android 가 빼는 것이 그 셋뿐임을
/// 고정한다(오타나 없는 키는 두 쪽 모두에서 잡힌다).
#[test]
fn android_defaults_pass_only_under_android_rules() {
    use talkloft_config::defaults::default_text;
    use talkloft_config::{ConfigSet, FileKind, Platform, Sources};

    let sources = [FileKind::Config, FileKind::Profiles, FileKind::Dictionary]
        .into_iter()
        .fold(Sources::new("/defaults"), |sources, kind| {
            sources.with(kind, default_text(kind, Platform::Android).unwrap())
        });
    let loaded = ConfigSet::from_sources(&sources, Platform::Android).unwrap();
    assert_eq!(loaded.warnings, []);

    let errors = match ConfigSet::from_sources(&sources, Platform::MacOs) {
        Ok(loaded) => panic!(
            "데스크톱 규칙으로는 걸려야 한다(경고 {:?})",
            loaded.warnings
        ),
        Err(diagnostics) => diagnostics,
    };
    let paths: Vec<String> = errors.errors().map(|d| d.path.to_string()).collect();
    assert_eq!(
        paths,
        ["stt.default", "stt.mode", "profiles[0].stt.provider"],
        "{errors}"
    );
    assert!(errors.0.iter().all(|d| d.is_error()), "{errors}");
}

/// 키 상태는 데스크톱 설정 화면과 같은 규칙이다(D-73): 기기 `stt.remote` 가 없어도 프로필 `stt.remote` 가 가리키는
/// 원격 STT 의 키를 보인다. 어떤 경로도 쓰지 않는 원격 제공자의 키는 보이지 않는다.
#[tokio::test(flavor = "multi_thread")]
async fn api_keys_include_remotes_routed_by_a_profile() {
    use serde_json::json;
    use talkloft_config::KeyPath;
    use talkloft_config::settings::Change;
    use talkloft_host::settings::Edit;

    let opened = open().await;
    let core = &opened.core;
    let provider = |key: &str| {
        json!({
            "type": "openai_compatible",
            "base_url": "http://100.64.0.10:8080/v1",
            "model": "whisper-large-v3-turbo",
            "api_key": format!("keychain:{key}"),
        })
    };
    for (id, key) in [("home", "home-stt"), ("unused", "unused-stt")] {
        core.host()
            .write_settings(Edit::Import(Change::SetKey {
                path: KeyPath::parse(&format!("stt.providers.{id}")),
                value: provider(key),
            }))
            .unwrap();
    }
    for (path, value) in [("stt.remote", "home"), ("stt.mode", "remote_only")] {
        core.set_profile_key(
            "messenger".into(),
            path.into(),
            SettingValue::Text {
                value: value.into(),
            },
        )
        .await
        .unwrap();
    }

    let keys = core.api_keys().await.unwrap();
    let home = keys
        .iter()
        .find(|k| k.name == "home-stt")
        .expect("프로필이 쓰는 원격의 키");
    assert_eq!(home.providers, ["home"]);
    assert_eq!(home.state, KeyState::Missing);
    assert!(keys.iter().all(|k| k.name != "unused-stt"));
}

/// 전송 표시는 host `SttDisclosure` 그대로다(D-73): 그 프로필의 원격(프로필 `stt.remote` 가 먼저)으로 고르고, 클라우드면
/// 회사와 보존이 실린다. 없는 프로필은 `no_profile` 이다.
#[tokio::test(flavor = "multi_thread")]
async fn stt_disclosure_follows_the_profile_remote() {
    use serde_json::json;
    use talkloft_config::KeyPath;
    use talkloft_config::settings::Change;
    use talkloft_host::settings::Edit;

    let opened = open().await;
    let core = &opened.core;
    let providers = [
        (
            "home",
            json!({"type": "openai_compatible", "base_url": "http://100.64.0.10:8080/v1", "model": "whisper-large-v3-turbo"}),
        ),
        (
            "dg",
            json!({"type": "deepgram", "api_key": "keychain:dg", "vocabulary": true}),
        ),
    ];
    for (id, value) in providers {
        core.host()
            .write_settings(Edit::Import(Change::SetKey {
                path: KeyPath::parse(&format!("stt.providers.{id}")),
                value,
            }))
            .unwrap();
    }
    core.set_setting(
        "stt.remote".into(),
        SettingValue::Text {
            value: "home".into(),
        },
    )
    .await
    .unwrap();
    core.set_profile_key(
        "messenger".into(),
        "stt.remote".into(),
        SettingValue::Text { value: "dg".into() },
    )
    .await
    .unwrap();

    let device = core
        .stt_disclosure(None)
        .unwrap()
        .expect("기본 방식이 원격");
    assert_eq!(device.provider, "home");
    assert_eq!(device.destination, SttDestinationView::OwnServer);
    assert_eq!(device.host.as_deref(), Some("100.64.0.10"));
    assert_eq!(device.retention, RetentionView::Unknown);
    assert!(device.audio && device.context && !device.vocabulary);

    let cloud = core
        .stt_disclosure(Some("messenger".into()))
        .unwrap()
        .expect("프로필 원격");
    assert_eq!(cloud.provider, "dg");
    assert_eq!(
        cloud.destination,
        SttDestinationView::Cloud {
            vendor: "deepgram".into()
        }
    );
    assert_eq!(cloud.host.as_deref(), Some("api.deepgram.com"));
    assert_eq!(cloud.retention, RetentionView::NotStored);
    assert!(cloud.vocabulary && !cloud.context);

    assert!(matches!(
        core.stt_disclosure(Some("nope".into())),
        Err(TalkloftError::Config { code, .. }) if code == "no_profile"
    ));
}
