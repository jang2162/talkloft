use std::sync::Arc;

use talkloft_config::config_file::SttMode;
use talkloft_config::{ConfigSet, FileKind, Platform, Sources};

use super::*;
use crate::Secrets;
use crate::secrets::MemorySecretStore;

const PROVIDERS: &str = "  providers:\n    local: { type: transcribe_cpp, model: qwen3-asr-1.7b }\n    local-whisper: { type: transcribe_cpp, model: whisper-large-v3-turbo }\n    remote: { type: openai_compatible, base_url: 'http://127.0.0.1:18178/v1', model: whisper-large-v3-turbo }\n    dg: { type: deepgram, api_key: 'keychain:dg' }\n";

fn build(stt_head: &str, profiles: &str) -> Assembly {
    let config = format!("version: 1\nstt:\n{stt_head}{PROVIDERS}llm:\n  chain: []\n");
    let set = ConfigSet::from_sources(
        &Sources::new("/cfg")
            .with(FileKind::Config, config)
            .with(
                FileKind::Profiles,
                format!("version: 1\nprofiles:\n{profiles}"),
            )
            .with(FileKind::Dictionary, "version: 1\n"),
        Platform::MacOs,
    )
    .expect("시험 설정이 검증을 지난다")
    .value;
    let secrets = Secrets::new(Arc::new(MemorySecretStore::new()), |_| None);
    Assembly::build(Arc::new(set), &secrets).unwrap()
}

fn shape(slots: &SttSlots) -> (SttMode, Option<String>, Option<String>) {
    (
        slots.mode,
        slots.remote.as_ref().map(|p| p.id().to_owned()),
        slots.local.clone(),
    )
}

/// 경로 이름 셋이 칸으로 풀린다: 이 기기만은 이름뿐, 원격 먼저는 원격 제공자 + 이름, 원격만은 원격 제공자뿐.
#[test]
fn route_names_resolve_to_a_remote_provider_and_a_local_name() {
    let a = build("  remote: remote\n", "  - id: plain\n");
    let s = |name| shape(&a.stt_slots(name).unwrap());
    assert_eq!(s("local"), (SttMode::Local, None, Some("local".into())));
    assert_eq!(
        s("remote>local-whisper"),
        (
            SttMode::RemoteFirst,
            Some("remote".into()),
            Some("local-whisper".into())
        )
    );
    assert_eq!(
        s("remote"),
        (SttMode::RemoteOnly, Some("remote".into()), None)
    );
    // 미리 만들지 않은 클라우드도 그때 만든다(키를 얻지 못하면 키 없이).
    assert_eq!(s("dg"), (SttMode::RemoteOnly, Some("dg".into()), None));
}

/// 풀리지 않는 이름은 데스크톱이 「없는 제공자」로 보이는 문구다(셸의 예전 문구 그대로).
#[test]
fn an_unknown_route_is_an_error_naming_it() {
    let a = build("  remote: remote\n", "  - id: plain\n");
    let error = a.stt_slots("nope").unwrap_err();
    assert!(matches!(&error, SttSlotsError::UnknownRoute(name) if name == "nope"));
    assert_eq!(error.to_string(), "`stt.providers` 에 `nope` 가 없다");
    assert!(a.stt_slots("remote>nope").is_err());
}

/// 방식·원격 ID 는 프로필이 먼저, 없으면 기기다.
#[test]
fn mode_and_remote_follow_the_profile_then_the_device() {
    let a = build(
        "  mode: remote_first\n  remote: remote\n",
        "  - id: plain\n  - id: cloud\n    stt: { mode: remote_only, remote: dg }\n",
    );
    let profile = |id| a.config().profiles.get(id);
    assert_eq!(a.stt_mode(None), SttMode::RemoteFirst);
    assert_eq!(a.stt_remote_id(None), Some("remote"));
    assert_eq!(a.stt_mode(profile("plain")), SttMode::RemoteFirst);
    assert_eq!(a.stt_remote_id(profile("plain")), Some("remote"));
    assert_eq!(a.stt_mode(profile("cloud")), SttMode::RemoteOnly);
    assert_eq!(a.stt_remote_id(profile("cloud")), Some("dg"));
    // 프로필의 경로 이름도 칸으로 풀린다.
    let name = a.stt_provider_name(profile("cloud")).to_owned();
    assert_eq!(
        shape(&a.stt_slots(&name).unwrap()),
        (SttMode::RemoteOnly, Some("dg".into()), None)
    );
}
