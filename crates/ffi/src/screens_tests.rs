//! 설정 화면 겉면(D-75 작업 D, `screens.rs`)의 시험. 임시 데이터 폴더와 가짜 콜백, 연결 확인은 wiremock 이다.

use std::sync::PoisonError;

use talkloft_store::{
    NewUtterance, SensitiveText as StoredText, UtteranceFields, UtteranceId, UtteranceStatus,
};

use crate::tests::{Opened, open};
use crate::*;

fn text(value: &str) -> SettingValue {
    SettingValue::Text {
        value: value.into(),
    }
}

fn entry(key: &str, value: SettingValue) -> SettingEntry {
    SettingEntry {
        key: key.into(),
        value,
    }
}

fn record(opened: &Opened, final_text: Option<&str>, status: UtteranceStatus) -> String {
    let id = UtteranceId::new();
    let mut fields = UtteranceFields::new(status);
    fields.app_id = Some("com.example.chat".into());
    fields.raw_text = Some(StoredText::new("raw words"));
    fields.replaced_text = Some(StoredText::new("replaced words"));
    fields.final_text = final_text.map(StoredText::new);
    fields.stt_provider = Some("home".into());
    let store = opened
        .core
        .host()
        .store()
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    store
        .insert_utterance(&NewUtterance {
            id,
            device_id: opened.core.host().device_id(),
            fields,
        })
        .unwrap();
    id.to_string()
}

fn exposed(t: &Option<std::sync::Arc<SensitiveText>>) -> Option<String> {
    t.as_ref().map(|t| t.expose())
}

/// 화면이 원격 STT 제공자를 맵 값 하나로 만들고(`SettingValue::Map`), 그 제공자를 `stt.remote` 로 고른다. 읽기 겉면은
/// 키 값 없이 참조 이름만 보인다.
#[tokio::test(flavor = "multi_thread")]
async fn a_remote_stt_provider_is_written_as_one_map_and_read_back() {
    let opened = open().await;
    let core = &opened.core;
    core.set_setting(
        "stt.providers.home".into(),
        SettingValue::Map {
            entries: vec![
                entry("type", text("openai_compatible")),
                entry("base_url", text("http://100.64.0.10:8080/v1")),
                entry("model", text("whisper-large-v3-turbo")),
                entry("api_key", text("keychain:stt-home")),
                entry("vocabulary", SettingValue::Bool { value: true }),
            ],
        },
    )
    .await
    .unwrap();
    core.set_setting("stt.remote".into(), text("home"))
        .await
        .unwrap();

    let device = core.device_settings().unwrap();
    assert_eq!(device.stt_remote.as_deref(), Some("home"));
    assert_eq!(
        device.stt_providers,
        [SttProviderView {
            id: "home".into(),
            kind: "openai_compatible".into(),
            base_url: Some("http://100.64.0.10:8080/v1".into()),
            model: Some("whisper-large-v3-turbo".into()),
            key_name: Some("stt-home".into()),
            vocabulary: true,
            zero_retention: false,
        }]
    );
    let llm = device
        .llm_providers
        .iter()
        .find(|p| p.id == "anthropic-fast")
        .expect("기본 LLM 제공자");
    assert_eq!(llm.kind, "anthropic");
    assert_eq!(llm.key_name.as_deref(), Some("anthropic"));
    assert!(device.history_enabled);
    assert_eq!(device.history_retention_days, None);

    // 평문 키는 맵 안에서도 검증이 거절한다.
    let refused = core
        .set_setting(
            "stt.providers.leak".into(),
            SettingValue::Map {
                entries: vec![
                    entry("type", text("deepgram")),
                    entry("api_key", text("plaintext-key-value")),
                ],
            },
        )
        .await;
    assert!(
        matches!(refused, Err(TalkloftError::Config { .. })),
        "{refused:?}"
    );
    assert!(
        core.device_settings()
            .unwrap()
            .stt_providers
            .iter()
            .all(|p| p.id != "leak")
    );
}

/// 프로필 목록이 Android 화면의 표시(대상 앱, 창 제목, 이 기기에서 받아쓸 수 없음, 릴레이 없는 통합 처리)를 싣는다.
#[tokio::test(flavor = "multi_thread")]
async fn profiles_carry_the_android_screen_flags() {
    let opened = open().await;
    let core = &opened.core;
    core.set_profile_key(
        "messenger".into(),
        "match.android_package".into(),
        SettingValue::TextList {
            values: vec!["com.kakao.talk".into(), "com.Slack".into()],
        },
    )
    .await
    .unwrap();
    core.set_profile_key(
        "document".into(),
        "pipeline.mode".into(),
        text("integrated"),
    )
    .await
    .unwrap();
    core.set_profile_key("ai_coding".into(), "stt.mode".into(), text("local"))
        .await
        .unwrap();

    let profiles = core.profiles().unwrap();
    let get = |id: &str| profiles.iter().find(|p| p.id == id).unwrap().clone();
    let messenger = get("messenger");
    assert_eq!(messenger.android_packages, ["com.kakao.talk", "com.Slack"]);
    assert!(!messenger.local_stt && !messenger.integrated);
    assert!(get("ai_coding").local_stt);
    let document = get("document");
    assert!(document.integrated && document.integrated_without_relay);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_stt_check_reports_a_code_and_not_configured_without_a_remote() {
    let opened = open().await;
    let core = &opened.core;
    assert_eq!(
        core.check_stt(None).await.unwrap(),
        SttCheckView {
            code: "not_configured".into(),
            status: None
        }
    );

    let server = wiremock::MockServer::start().await;
    wiremock::Mock::given(wiremock::matchers::method("POST"))
        .respond_with(wiremock::ResponseTemplate::new(401))
        .mount(&server)
        .await;
    core.set_setting(
        "stt.providers.home".into(),
        SettingValue::Map {
            entries: vec![
                entry("type", text("openai_compatible")),
                entry("base_url", text(&format!("{}/v1", server.uri()))),
                entry("model", text("whisper")),
            ],
        },
    )
    .await
    .unwrap();
    let check = core.check_stt(Some("home".into())).await.unwrap();
    assert_eq!(check.code, "auth_failed");
    assert_eq!(check.status, Some(401));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_dictation_language_switches_primary_and_mixed_in_a_valid_order() {
    let opened = open().await;
    let core = &opened.core;
    let start = core.language_settings().unwrap();
    assert_eq!(start.primary, "ko");
    assert_eq!(start.mixed, ["en"]);
    let ko = start.packs.iter().find(|p| p.id == "ko").unwrap();
    assert!(ko.mixed_options.contains(&"en".to_owned()));
    assert!(!ko.imported);

    core.set_dictation_language("ko".into(), vec![])
        .await
        .unwrap();
    assert!(core.language_settings().unwrap().mixed.is_empty());
    core.set_dictation_language("ko".into(), vec!["en".into()])
        .await
        .unwrap();
    assert_eq!(core.language_settings().unwrap().mixed, ["en"]);

    // 이 기기에 없는 주 언어는 아무것도 쓰지 않는다(혼용을 비운 채 남기지 않는다).
    let missing = core.set_dictation_language("xx".into(), vec![]).await;
    assert!(
        matches!(
            &missing,
            Err(TalkloftError::Config { code, key_path }) if code == "invalid" && key_path == "language.primary"
        ),
        "{missing:?}"
    );
    let back = core.language_settings().unwrap();
    assert_eq!(
        (back.primary.as_str(), back.mixed.clone()),
        ("ko", vec!["en".to_owned()])
    );

    let refused = core
        .set_dictation_language("ko".into(), vec!["xx".into()])
        .await;
    assert!(
        matches!(refused, Err(TalkloftError::Config { .. })),
        "{refused:?}"
    );
    assert_eq!(core.language_settings().unwrap().mixed, ["en"]);
}

/// 기록 화면: 목록(새것부터), 보일 결과(수정 → 최종 → 치환 후), 한 발화, 고치기(같은 글이면 쓰지 않음), 지우기.
#[tokio::test(flavor = "multi_thread")]
async fn history_lists_shows_corrects_and_deletes() {
    let opened = open().await;
    let core = &opened.core;
    let failed = record(&opened, None, UtteranceStatus::Failed);
    let done = record(&opened, Some("final words"), UtteranceStatus::Inserted);

    let list = core.history(10).await.unwrap();
    assert_eq!(
        list.iter().map(|i| i.id.clone()).collect::<Vec<_>>(),
        [done.clone(), failed.clone()]
    );
    assert_eq!(exposed(&list[0].text).as_deref(), Some("final words"));
    assert_eq!(exposed(&list[1].text).as_deref(), Some("replaced words"));
    assert_eq!(list[0].status, "inserted");
    assert_eq!(list[0].app_id.as_deref(), Some("com.example.chat"));
    // 레코드의 Debug 에 내용이 없다.
    assert!(!format!("{list:?}").contains("words"));

    assert!(
        !core
            .save_correction(done.clone(), SensitiveText::new("final words".into()))
            .await
            .unwrap()
    );
    assert!(
        core.save_correction(done.clone(), SensitiveText::new("fixed words".into()))
            .await
            .unwrap()
    );
    let detail = core.history_detail(done.clone()).await.unwrap().unwrap();
    assert!(detail.item.corrected);
    assert_eq!(exposed(&detail.item.text).as_deref(), Some("fixed words"));
    assert_eq!(exposed(&detail.raw_text).as_deref(), Some("raw words"));
    assert_eq!(exposed(&detail.final_text).as_deref(), Some("final words"));
    assert_eq!(
        exposed(&detail.corrected_text).as_deref(),
        Some("fixed words")
    );
    assert_eq!(detail.stt_provider.as_deref(), Some("home"));

    assert!(matches!(
        core.save_correction(done.clone(), SensitiveText::new("  ".into())).await,
        Err(TalkloftError::Config { code, .. }) if code == "empty_text"
    ));
    assert!(matches!(
        core.history_detail("nope".into()).await,
        Err(TalkloftError::Internal { code }) if code == "utterance_id"
    ));

    assert!(core.delete_history(done.clone()).await.unwrap());
    assert!(!core.delete_history(done.clone()).await.unwrap());
    assert!(core.history_detail(done).await.unwrap().is_none());
    assert_eq!(core.history(10).await.unwrap().len(), 1);
}

/// 진단 정보의 설정 사본은 데스크톱과 같은 가림을 거친다: 키 자리의 평문은 없고(검증이 막지만, URL 쿼리의 키가 남을
/// 수 있다) URL 쿼리는 가려진다.
#[tokio::test(flavor = "multi_thread")]
async fn the_diagnostics_settings_copy_is_redacted() {
    let opened = open().await;
    let core = &opened.core;
    core.set_setting(
        "stt.providers.home".into(),
        SettingValue::Map {
            entries: vec![
                entry("type", text("openai_compatible")),
                entry(
                    "base_url",
                    text("https://stt.example.com/v1?key=QUERY-CANARY-1234"),
                ),
                entry("model", text("whisper")),
            ],
        },
    )
    .await
    .unwrap();
    let files = core.diagnostics_settings().await.unwrap();
    let names: Vec<_> = files.iter().map(|f| f.name.as_str()).collect();
    assert!(names.contains(&"config.yaml"), "{names:?}");
    assert!(names.contains(&"profiles.yaml"), "{names:?}");
    let config = files
        .iter()
        .find(|f| f.name == "config.yaml")
        .unwrap()
        .text
        .expose();
    assert!(config.contains("stt.example.com"));
    assert!(!config.contains("QUERY-CANARY-1234"), "{config}");
}
