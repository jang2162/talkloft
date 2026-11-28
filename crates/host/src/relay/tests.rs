//! 통합 처리의 기기 쪽 조립 시험. 설정은 그 OS 처음 값(임시 데이터 폴더)에 시험마다 값을 얹어 만들고, 토큰은 메모리 저장소다.
//! 네트워크는 듣지 않는 루프백 주소(연결 거부)만 쓴다. 실제 릴레이와 맞물리는 것은 `tests/relay_parity.rs` 다.

use std::ffi::OsString;
use std::sync::Arc;

use serde_json::json;
use talkloft_config::pipeline::{PipelineMode, RelayConfig};
use talkloft_config::{ConfigSet, Platform, SecretRef};
use talkloft_core::{CancelToken, ProviderError};
use talkloft_llm::relay_proto::{RelayInfo, UpstreamInfo};

use super::*;
use crate::secrets::{MemorySecretStore, SecretStore};
use crate::{Host, HostOptions, Secrets, SettingsSource};

const TOKEN: &str = "relay-token-CANARY-0123456789";

/// 그 OS 처음 값으로 연 구성의 설정.
fn base_config() -> ConfigSet {
    let dir = tempfile::tempdir().unwrap();
    let (host, _) = Host::open(HostOptions {
        data_dir: dir.path().join("data"),
        platform: Platform::MacOs,
        secrets: secrets(false),
        device_name: "test-host".to_owned(),
        settings: SettingsSource::Fixed(Box::new(talkloft_config::settings::initial_settings(
            Platform::MacOs,
        ))),
    })
    .unwrap();
    host.assembly().config().as_ref().clone()
}

fn secrets(with_token: bool) -> Secrets {
    let store = Arc::new(MemorySecretStore::new());
    if with_token {
        store.set("relay-home", &SecretString::from(TOKEN)).unwrap();
    }
    Secrets::new(store, |_| None::<OsString>)
}

/// 릴레이 `home` 을 둔 설정. 기기 방식은 `device_mode`.
fn with_relay(mut config: ConfigSet, device_mode: PipelineMode) -> ConfigSet {
    let pipeline = &mut config.config.pipeline;
    pipeline.mode = device_mode;
    pipeline.relay = Some("home".into());
    pipeline.relays.insert(
        "home".into(),
        RelayConfig {
            base_url: "http://127.0.0.1:1/relay".into(),
            token: SecretRef::Keychain("relay-home".into()),
            timeout_ms: Some(4000),
            finish_timeout_ms: None,
            opus_kbps: Some(32),
        },
    );
    config
}

fn assembly(config: ConfigSet, with_token: bool) -> Assembly {
    Assembly::build(Arc::new(config), &secrets(with_token)).unwrap()
}

/// 묶음 스키마 판은 설정 DB 스키마 판이다(config 는 store 를 모르므로 값을 옮겨 적었다).
#[test]
fn the_bundle_schema_is_the_settings_db_schema() {
    assert_eq!(BUNDLE_SCHEMA, talkloft_store::SETTINGS_SCHEMA_VERSION);
}

/// 묶음은 기기가 해석한 값 그대로다: 프로필·사전·프롬프트 층·용어 쓰기·예산. 선택 텍스트는 그 프로필이 맥락을 쓸 때만.
/// 릴레이가 읽는 함수로 되읽힌다.
#[test]
fn the_bundle_carries_the_resolved_values() {
    let mut config = base_config();
    config.config.stt.use_vocabulary = false;
    config.config.llm.budget_ms = 4200;
    config.prompts.rules = Some("RULES-CANARY".into());
    let profile = config.profiles.get("ai_coding").unwrap().clone();
    let selected = Sensitive::from("SELECTED-CANARY");

    let b = bundle(&config, Some(&profile), Some(&selected));
    assert_eq!(b.profile, profile);
    // 사전과 언어 층은 그 프로필의 언어 고르기로 해석한 것이다(D-76): 사용자 사전 위에 팩 사전을 얹었다.
    let resolved = config.resolve_language(Some(&profile));
    assert_eq!(b.dictionary, resolved.dictionary);
    assert_eq!(b.language, resolved.layer);
    assert!(
        !b.dictionary.vocabulary.is_empty(),
        "사전은 용어 쓰기와 상관없이 간다"
    );
    assert!(!b.stt.use_vocabulary);
    assert_eq!(b.llm.budget_ms, 4200);
    assert_eq!(b.prompts.rules.as_deref(), Some("RULES-CANARY"));
    assert_eq!(b.selected_text.as_deref(), Some("SELECTED-CANARY"));
    let wire = pipeline_bundle(&b);
    assert_eq!(wire.schema, BUNDLE_SCHEMA);
    assert_eq!(
        Bundle::from_json(wire.schema, wire.value.expose()).unwrap(),
        b
    );
    assert!(!format!("{wire:?}").contains("CANARY"));

    let mut no_context = profile.clone();
    no_context.context.selected_text = false;
    assert_eq!(
        bundle(&config, Some(&no_context), Some(&selected)).selected_text,
        None
    );
    assert_eq!(
        bundle(&config, Some(&profile), Some(&Sensitive::from("  "))).selected_text,
        None
    );
    assert_eq!(bundle(&config, None, None).profile.id, "");
}

/// 기기가 묶음으로 만든 정리기의 프롬프트는 데스크톱 받아쓰기가 설정에서 바로 만드는 것(`Assembly::cleaner`)과 같다 —
/// 묶음이 프롬프트에 드는 것(언어 층 포함, D-76)을 빠짐없이 싣는다는 뜻이다. `messenger` 는 기본과 다른 언어 층이다.
#[test]
fn the_device_cleaner_matches_the_steps_cleaner() {
    let mut config = base_config();
    config.prompts.rules = Some("공통 지침".into());
    config
        .profiles
        .profiles
        .iter_mut()
        .find(|p| p.id == "messenger")
        .unwrap()
        .language
        .mixed = Some(Vec::new());
    let a = assembly(config.clone(), false);
    for id in ["ai_coding", "messenger"] {
        let profile = config.profiles.get(id).unwrap().clone();
        let steps = a.cleaner(&profile, PromptVersionSource::UserEdit);
        let device = device_cleaner(
            &bundle(&config, Some(&profile), None),
            PromptVersionSource::UserEdit,
        );
        assert_eq!(
            device.prompt().version_id(),
            steps.prompt().version_id(),
            "{id}"
        );
        assert_eq!(device.prompt().system(), steps.prompt().system(), "{id}");
    }
}

/// 고르기: 방식은 프로필 `pipeline.mode`, 없으면 기기 값. 릴레이가 없는 기기는 늘 단계별이다.
#[test]
fn integrated_is_chosen_by_profile_then_device_and_needs_a_relay() {
    let mut steps_device = with_relay(base_config(), PipelineMode::Steps);
    steps_device
        .profiles
        .profiles
        .iter_mut()
        .find(|p| p.id == "messenger")
        .unwrap()
        .pipeline
        .mode = Some(PipelineMode::Integrated);
    let a = assembly(steps_device.clone(), true);
    let messenger = a.config().profiles.get("messenger").cloned();
    let coding = a.config().profiles.get("ai_coding").cloned();
    assert_eq!(a.integrated_relay(messenger.as_ref()), Some("home"));
    assert_eq!(a.integrated_relay(coding.as_ref()), None);
    assert_eq!(a.integrated_relay(None), None);

    let a = assembly(with_relay(base_config(), PipelineMode::Integrated), true);
    assert_eq!(a.integrated_relay(None), Some("home"));

    // 프로필은 `integrated` 인데 이 기기에 릴레이가 없다(동기화로 온 프로필) — 단계별, 오류 아님.
    let mut no_relay = steps_device;
    no_relay.config.pipeline = Default::default();
    let a = assembly(no_relay, true);
    assert_eq!(a.integrated_relay(messenger.as_ref()), None);
    assert!(
        a.integrated_pipeline(messenger.as_ref(), None, UtteranceMeta::default())
            .unwrap()
            .is_none()
    );
}

/// 통합 처리 시작 값: 설정 묶음, 프로필 ID·앱 ID·STT 언어·시작 시각, 릴레이의 시간 제한.
#[test]
fn the_integrated_start_carries_the_bundle_meta_and_timeouts() {
    let a = assembly(with_relay(base_config(), PipelineMode::Integrated), true);
    let profile = a.config().profiles.get("ai_coding").cloned();
    let start = a
        .integrated_pipeline(
            profile.as_ref(),
            None,
            UtteranceMeta {
                app_id: Some("com.example.editor".into()),
                started_at_ms: 42,
            },
        )
        .unwrap()
        .expect("통합 처리");
    let s = &start.pipeline.start;
    assert_eq!(s.profile_id.as_deref(), Some("ai_coding"));
    assert_eq!(s.app_id.as_deref(), Some("com.example.editor"));
    assert_eq!(s.language, a.stt_settings(profile.as_ref()).language);
    assert_eq!(s.started_at_ms, 42);
    assert_eq!(start.pipeline.provider.id(), "home");
    assert_eq!(start.pipeline.timeouts.request, Duration::from_millis(4000));
    assert_eq!(start.pipeline.timeouts.finish, Duration::from_secs(30));
    assert_eq!(
        Bundle::from_json(s.bundle.schema, s.bundle.value.expose()).unwrap(),
        start.bundle
    );
    let none = a
        .integrated_pipeline(None, None, UtteranceMeta::default())
        .unwrap()
        .unwrap();
    assert_eq!(
        none.pipeline.start.profile_id, None,
        "프로필 없음은 빈 ID 를 싣지 않는다"
    );
}

/// 토큰을 읽지 못하면 릴레이를 토큰 없이 만든다 — 세션 열기가 보내지 않고 `Auth` 로 실패해 core 가 단계별로 한다. 연결
/// 확인은 묻지 않고 `missing_token` 이다.
#[tokio::test]
async fn a_missing_token_fails_open_as_auth_and_the_check_as_missing_token() {
    let a = assembly(with_relay(base_config(), PipelineMode::Integrated), false);
    let start = a
        .integrated_pipeline(None, None, UtteranceMeta::default())
        .unwrap()
        .unwrap();
    let error = start
        .pipeline
        .provider
        .open(start.pipeline.start.clone(), CancelToken::new())
        .await
        .err()
        .unwrap();
    assert!(matches!(error, ProviderError::Auth { .. }), "{error:?}");
    let failure = a.check_relay("home").await.unwrap_err();
    assert_eq!(failure.code(), "missing_token");
    assert_eq!(
        a.check_relay("nowhere").await.unwrap_err().code(),
        "unknown_relay"
    );
    // 토큰이 있으면 실제로 묻는다(여기는 듣지 않는 주소).
    let a = assembly(with_relay(base_config(), PipelineMode::Integrated), true);
    assert_eq!(a.check_relay("home").await.unwrap_err().code(), "connect");
}

/// 전송 표시: 릴레이 호스트, 나가는 것(선택 텍스트는 그 프로필이 쓸 때), 릴레이가 신고한 업스트림과 클라우드 회사.
#[test]
fn the_disclosure_names_the_relay_what_is_sent_and_the_upstreams() {
    let a = assembly(with_relay(base_config(), PipelineMode::Integrated), true);
    let mut profile = a.config().profiles.get("ai_coding").cloned().unwrap();
    let shown = a.pipeline_disclosure(Some(&profile), None).unwrap();
    assert_eq!(shown.relay, "home");
    assert_eq!(shown.relay_host, "127.0.0.1");
    assert!(shown.sends.audio && shown.sends.dictionary && shown.sends.style_and_instructions);
    assert_eq!(shown.sends.selected_text, profile.context.selected_text);
    assert_eq!(shown.upstreams, None);
    profile.context.selected_text = false;
    assert!(
        !a.pipeline_disclosure(Some(&profile), None)
            .unwrap()
            .sends
            .selected_text
    );

    let info: RelayInfo = serde_json::from_value(json!({
        "protocol": 1, "relay_version": "0.1.0", "bundle_schema": 2,
        "upstreams": [
            { "id": "gpu", "role": "stt", "destination": { "kind": "own_server" },
              "host": "10.0.0.5:8080", "retention": "not_stored", "status": "up" },
            { "id": "claude", "role": "llm", "destination": { "kind": "cloud", "vendor": "anthropic" },
              "host": "api.anthropic.com", "retention": "vendor_policy", "status": "unchecked" },
            { "id": "claude-2", "role": "llm", "destination": { "kind": "cloud", "vendor": "anthropic" },
              "host": "api.anthropic.com", "retention": "vendor_policy", "status": "unchecked" }
        ]
    }))
    .unwrap();
    let shown = a.pipeline_disclosure(None, Some(&info)).unwrap();
    let upstreams = shown.upstreams.as_ref().unwrap();
    assert_eq!(upstreams.len(), 3);
    assert_eq!(upstreams[0].host, "10.0.0.5:8080");
    let _: &UpstreamInfo = &info.upstreams[0];
    assert_eq!(shown.cloud_vendors(), vec!["anthropic"]);
    // 단계별이면 표시할 것이 없다.
    let steps = assembly(base_config(), true);
    assert_eq!(steps.pipeline_disclosure(None, Some(&info)), None);
}
