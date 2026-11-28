use talkloft_config::{FileKind, Platform, Sources};

use super::*;

const PROVIDERS: &str = "  providers:\n    local: { type: transcribe_cpp, model: qwen3-asr-1.7b }\n    loop: { type: openai_compatible, base_url: 'http://127.0.0.1:18178/v1', model: whisper-large-v3-turbo, vocabulary: true }\n    home: { type: openai_compatible, base_url: 'http://user:pw@gpu.home.arpa:8080/v1?k=1', model: whisper-large-v3-turbo }\n    openai: { type: openai_compatible, base_url: 'https://api.openai.com/v1', model: whisper-1, api_key: 'keychain:openai' }\n    groq: { type: openai_compatible, base_url: 'https://api.groq.com/openai/v1', model: whisper-large-v3, api_key: 'keychain:groq' }\n    dg: { type: deepgram, api_key: 'keychain:dg', vocabulary: true }\n    el: { type: elevenlabs, api_key: 'keychain:el' }\n    el0: { type: elevenlabs, api_key: 'keychain:el', zero_retention: true }\n";

fn set(stt_head: &str, profiles: &str) -> ConfigSet {
    let config = format!("version: 1\nstt:\n{stt_head}{PROVIDERS}llm:\n  chain: []\n");
    ConfigSet::from_sources(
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
    .value
}

fn of(set: &ConfigSet, id: &str) -> SttDisclosure {
    SttDisclosure::of(id, &set.config.stt.providers[id], false).unwrap()
}

fn cloud(vendor: &str) -> SttDestination {
    SttDestination::Cloud {
        vendor: vendor.into(),
    }
}

/// D-73 표: 보내는 곳·호스트·오디오·보존. 클라우드 판정이 틀리면 화면이 내 서버로 보여 「기기를 떠난다」를 숨긴다.
#[test]
fn destination_host_and_retention_follow_the_provider() {
    let s = set("", "  - id: plain\n");
    let row = |id| {
        let d = of(&s, id);
        (d.destination, d.host, d.audio, d.retention)
    };
    let host = |h: &str| Some(h.to_owned());
    assert_eq!(
        row("loop"),
        (
            SttDestination::ThisDevice,
            host("127.0.0.1"),
            false,
            Retention::Unknown
        )
    );
    // userinfo·포트·쿼리는 호스트에 싣지 않는다.
    assert_eq!(
        row("home"),
        (
            SttDestination::OwnServer,
            host("gpu.home.arpa"),
            true,
            Retention::Unknown
        )
    );
    assert_eq!(
        row("openai"),
        (
            cloud("openai"),
            host("api.openai.com"),
            true,
            Retention::VendorPolicy
        )
    );
    assert_eq!(
        row("groq"),
        (
            cloud("groq"),
            host("api.groq.com"),
            true,
            Retention::VendorPolicy
        )
    );
    // 클라우드 둘은 주소를 생략하면 그 회사의 기본 주소다.
    assert_eq!(
        row("dg"),
        (
            cloud("deepgram"),
            host("api.deepgram.com"),
            true,
            Retention::NotStored
        )
    );
    assert_eq!(
        row("el"),
        (
            cloud("elevenlabs"),
            host("api.elevenlabs.io"),
            true,
            Retention::VendorPolicy
        )
    );
    assert_eq!(row("el0").3, Retention::NotStored, "무보존 모드");
    assert!(SttDisclosure::of("local", &s.config.stt.providers["local"], false).is_none());
}

/// 사전 용어는 제공자의 `vocabulary`, 앞 문장은 `openai_compatible` 만, 선택 텍스트 용어는 용어를 싣고 프로필이 선택
/// 텍스트 맥락을 쓸 때만이다.
#[test]
fn what_is_sent_follows_vocabulary_context_and_the_profile() {
    let s = set("", "  - id: plain\n");
    let sends = |id: &str, selected: bool| {
        let d = SttDisclosure::of(id, &s.config.stt.providers[id], selected).unwrap();
        (d.vocabulary, d.selection_terms, d.context)
    };
    assert_eq!(sends("loop", false), (true, false, true));
    assert_eq!(sends("loop", true), (true, true, true));
    assert_eq!(sends("home", true), (false, false, true));
    assert_eq!(sends("dg", true), (true, true, false));
    assert_eq!(sends("el", true), (false, false, false));
}

/// 방식이 원격을 쓸 때만 있고, 원격은 프로필 `stt.remote` 가 먼저다. 선택 텍스트 맥락은 그 프로필의 것이다.
#[test]
fn the_disclosure_follows_the_mode_and_the_profile_remote() {
    let profiles = "  - id: plain\n  - id: local\n    stt: { mode: local }\n  - id: cloud\n    stt: { remote: dg }\n    context: { selected_text: true }\n  - id: quiet\n    stt: { remote: dg }\n    context: { selected_text: false }\n";
    let s = set("  remote: loop\n", profiles);
    let p = |id| s.profiles.get(id);
    assert_eq!(stt_disclosure(&s, None), None, "기본 방식 local");
    assert_eq!(
        stt_disclosure(&s, p("cloud")),
        None,
        "프로필도 기본 방식을 따른다"
    );

    let s = set("  mode: remote_first\n  remote: loop\n", profiles);
    let p = |id| s.profiles.get(id);
    assert_eq!(stt_disclosure(&s, None).unwrap().provider, "loop");
    assert_eq!(stt_disclosure(&s, p("plain")).unwrap().provider, "loop");
    assert_eq!(stt_disclosure(&s, p("local")), None);
    let cloud = stt_disclosure(&s, p("cloud")).unwrap();
    assert_eq!(
        (cloud.provider.as_str(), cloud.selection_terms),
        ("dg", true)
    );
    assert!(!stt_disclosure(&s, p("quiet")).unwrap().selection_terms);
}

/// 화면·ffi 가 읽는 꼴(serde 이름).
#[test]
fn it_serializes_with_snake_case_names() {
    let s = set("", "  - id: plain\n");
    let json = serde_json::to_value(of(&s, "dg")).unwrap();
    assert_eq!(
        json["destination"],
        serde_json::json!({"kind": "cloud", "vendor": "deepgram"})
    );
    assert_eq!(json["retention"], "not_stored");
    assert_eq!(json["selection_terms"], false);
}

/// 기기 `stt.use_vocabulary: false` 면 사전 용어는 나가지 않는다(요청의 용어 목록이 비어 있다). 화면이 「사전 용어」를
/// 과대 표시하지 않게 한다. 선택 텍스트 용어는 그래도 실린다(D-65).
#[test]
fn the_device_vocabulary_switch_turns_off_dictionary_terms_only() {
    let profiles = "  - id: cloud\n    stt: { remote: dg }\n    context: { selected_text: true }\n";
    let s = set("  mode: remote_only\n  remote: dg\n", profiles);
    let on = stt_disclosure(&s, s.profiles.get("cloud")).unwrap();
    assert_eq!((on.vocabulary, on.selection_terms), (true, true));

    let s = set(
        "  mode: remote_only\n  remote: dg\n  use_vocabulary: false\n",
        profiles,
    );
    let off = stt_disclosure(&s, s.profiles.get("cloud")).unwrap();
    assert_eq!((off.vocabulary, off.selection_terms), (false, true));
    assert!(!stt_disclosure(&s, None).unwrap().vocabulary);
}
