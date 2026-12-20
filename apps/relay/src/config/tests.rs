use std::path::Path;

use talkloft_relay_proto::{Destination, Retention};

use super::*;

fn parse(text: &str) -> Result<RelayConfig, ConfigError> {
    RelayConfig::parse(Path::new("relay.yaml"), text)
}

fn errors(text: &str) -> String {
    parse(text).unwrap_err().to_string()
}

#[test]
fn the_example_file_parses() {
    let text = include_str!("../../../server/relay.example.yaml");
    let config = parse(text).unwrap();
    assert_eq!(config.stt.len(), 1);
    assert_eq!(config.llm.len(), 1);
    assert_eq!(config.stt[0].place.destination, Destination::OwnServer);
    assert_eq!(config.stt[0].place.host, "192.168.0.10:8080");
    assert_eq!(
        config.stt[0].place.health_url.as_deref(),
        Some("http://192.168.0.10:8080/v1/models")
    );
    assert_eq!(config.stt[0].place.retention, Retention::Unknown);
}

#[test]
fn cloud_upstreams_need_allow_cloud() {
    for entry in [
        "llm:\n  - id: c\n    type: anthropic\n    model: m\n    api_key: env:K\n",
        "stt:\n  - id: c\n    type: deepgram\n    api_key: env:K\n",
        "stt:\n  - id: c\n    type: elevenlabs\n    api_key: env:K\n",
        "llm:\n  - id: c\n    type: openai_compatible\n    base_url: https://api.openai.com/v1\n    model: m\n    api_key: env:K\n",
        // 이름 주소는 가리키는 IP 를 알 수 없어 사설망으로 보지 않는다.
        "llm:\n  - id: c\n    type: openai_compatible\n    base_url: http://ollama:11434/v1\n    model: m\n",
        "stt:\n  - id: c\n    type: openai_compatible\n    base_url: http://8.8.8.8/v1\n    model: m\n",
    ] {
        let shown = errors(entry);
        assert!(shown.contains("allow_cloud: true"), "{entry}: {shown}");
        let allowed = format!("{entry}    allow_cloud: true\n");
        let config = parse(&allowed).unwrap_or_else(|e| panic!("{allowed}: {e}"));
        let place = config
            .stt
            .first()
            .map(|u| &u.place)
            .or_else(|| config.llm.first().map(|u| &u.place))
            .unwrap();
        assert!(place.is_cloud(), "{entry}");
        assert_eq!(place.health_url, None, "cloud upstreams are not checked");
    }
}

#[test]
fn private_addresses_are_own_servers() {
    for url in [
        "http://localhost:8080/v1",
        "http://127.0.0.1:8080/v1",
        "http://10.1.2.3/v1",
        "http://172.20.0.5:8080/v1",
        "http://192.168.1.9/v1",
        "http://100.101.102.103:8080/v1",
        "http://[::1]:8080/v1",
        "http://[fd7a:115c:a1e0::1]/v1",
    ] {
        let text = format!(
            "stt:\n  - id: s\n    type: openai_compatible\n    base_url: {url}\n    model: m\n"
        );
        let config = parse(&text).unwrap_or_else(|e| panic!("{url}: {e}"));
        assert_eq!(
            config.stt[0].place.destination,
            Destination::OwnServer,
            "{url}"
        );
    }
}

#[test]
fn retention_follows_the_vendor() {
    let config = parse(
        "stt:\n  - id: d\n    type: deepgram\n    api_key: env:K\n    allow_cloud: true\n  - id: e\n    type: elevenlabs\n    api_key: env:K\n    allow_cloud: true\n  - id: z\n    type: elevenlabs\n    api_key: env:K\n    zero_retention: true\n    allow_cloud: true\n",
    )
    .unwrap();
    let kept: Vec<_> = config.stt.iter().map(|u| u.place.retention).collect();
    assert_eq!(
        kept,
        [
            Retention::NotStored,
            Retention::VendorPolicy,
            Retention::NotStored
        ]
    );
    assert_eq!(config.stt[0].place.host, "api.deepgram.com");
}

#[test]
fn keys_are_env_or_file_references_and_plain_keys_are_not_echoed() {
    let ok = parse(
        "llm:\n  - id: a\n    type: anthropic\n    model: m\n    api_key: file:/run/secrets/anthropic\n    allow_cloud: true\n",
    )
    .unwrap();
    assert_eq!(
        ok.llm[0].api_key,
        Some(KeyRef::File("/run/secrets/anthropic".into()))
    );
    assert_eq!(ok.llm[0].provider.api_key, None);
    let plain = errors(
        "llm:\n  - id: a\n    type: anthropic\n    model: m\n    api_key: sk-ant-PLAINTEXTKEY\n    allow_cloud: true\n",
    );
    assert!(plain.contains("llm[0].api_key"), "{plain}");
    assert!(!plain.contains("PLAINTEXTKEY"), "{plain}");
    let keychain = errors(
        "llm:\n  - id: a\n    type: anthropic\n    model: m\n    api_key: keychain:anthropic\n    allow_cloud: true\n",
    );
    assert!(keychain.contains("keychain"), "{keychain}");
}

#[test]
fn entries_are_checked() {
    let cases = [
        (
            "stt:\n  - id: local\n    type: transcribe_cpp\n    model: x\n",
            "runs no models",
        ),
        (
            "stt:\n  - type: openai_compatible\n    base_url: http://127.0.0.1/v1\n    model: m\n",
            "id: required",
        ),
        (
            "llm:\n  - id: raw\n    type: openai_compatible\n    base_url: http://127.0.0.1/v1\n    model: m\n",
            "reserved",
        ),
        (
            "stt:\n  - id: x\n    type: openai_compatible\n    base_url: http://127.0.0.1/v1\n    model: m\nllm:\n  - id: x\n    type: openai_compatible\n    base_url: http://127.0.0.1/v1\n    model: m\n",
            "used twice",
        ),
        (
            "stt:\n  - id: x\n    type: openai_compatible\n    model: m\n",
            "base_url: required",
        ),
        (
            "stt:\n  - id: x\n    type: openai_compatible\n    base_url: http://127.0.0.1/v1\n",
            "model: required",
        ),
        (
            "stt:\n  - id: x\n    type: openai_compatible\n    base_url: http://127.0.0.1/v1\n    model: m\n    modle: typo\n",
            "modle: unknown key",
        ),
        (
            "stt:\n  - id: x\n    type: openai_compatible\n    base_url: http://user:SECRETPW@127.0.0.1/v1\n    model: m\n",
            "no user name",
        ),
        (
            "stt:\n  - id: x\n    type: openai_compatible\n    base_url: http://127.0.0.1/v1?key=SECRETQ\n    model: m\n",
            "no query",
        ),
        (
            "llm:\n  - id: x\n    type: openai_compatible\n    base_url: http://127.0.0.1/v1\n    model: m\n    timeout_ms: 0\n",
            "timeout_ms",
        ),
        ("upstreams: []\n", "upstreams"),
    ];
    for (text, expected) in cases {
        let shown = errors(text);
        assert!(shown.contains(expected), "{text}\n→ {shown}");
        assert!(!shown.contains("SECRET"), "{shown}");
    }
}

#[test]
fn missing_keys_stop_the_relay_from_starting() {
    let config = parse(
        "llm:\n  - id: a\n    type: anthropic\n    model: m\n    api_key: env:TALKLOFT_RELAY_SURELY_UNSET_KEY\n    allow_cloud: true\n",
    )
    .unwrap();
    let Err(e) = crate::Upstreams::build(&config) else {
        panic!("built without its key");
    };
    assert!(
        e.to_string().contains("TALKLOFT_RELAY_SURELY_UNSET_KEY"),
        "{e}"
    );
}

#[test]
fn a_missing_empty_or_comment_only_file_is_an_empty_config() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        RelayConfig::load(&dir.path().join("none.yaml")).unwrap(),
        RelayConfig::empty()
    );
    for text in ["", "# 주석만\n", "stt:\nllm:\n", "stt: []\n"] {
        assert_eq!(parse(text).unwrap(), RelayConfig::empty(), "{text:?}");
    }
}

#[test]
fn a_file_that_cannot_be_read_is_an_error() {
    // 폴더를 파일로 읽으면 「없는 파일」이 아닌 읽기 오류다.
    let dir = tempfile::tempdir().unwrap();
    let error = RelayConfig::load(dir.path()).unwrap_err().to_string();
    assert!(error.contains("cannot read"), "{error}");
}

#[test]
fn missing_keys_are_listed_by_their_place() {
    let entry = |id: &str, key: &str| {
        format!(
            "  - id: {id}\n    type: anthropic\n    model: m\n    allow_cloud: true\n    api_key: {key}\n"
        )
    };
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("key");
    std::fs::write(&file, "value\n").unwrap();
    let text = format!(
        "stt:\n  - id: s\n    type: deepgram\n    allow_cloud: true\n    api_key: env:TALKLOFT_RELAY_SURELY_UNSET_STT\nllm:\n{}{}",
        entry("a", &format!("file:{}", file.display())),
        entry("b", "env:TALKLOFT_RELAY_SURELY_UNSET_KEY")
    );
    let missing = parse(&text).unwrap().missing_keys();
    assert_eq!(missing.len(), 2, "{missing:?}");
    assert!(missing[0].starts_with("stt[0].api_key: "), "{missing:?}");
    assert!(missing[1].starts_with("llm[1].api_key: "), "{missing:?}");
    assert!(
        missing[1].contains("TALKLOFT_RELAY_SURELY_UNSET_KEY"),
        "{missing:?}"
    );
}

/// 까닭은 줄마다 로그에 남는다. 자리와 종류만 싣고 주소·비밀번호·적은 값은 싣지 않는다.
#[test]
fn reasons_name_the_place_but_never_the_value() {
    let llm =
        |rest: &str| format!("llm:\n  - id: c\n    type: openai_compatible\n    model: m\n{rest}");
    let cases = [
        (
            llm("    base_url: http://HOSTCANARY.example/v1\n"),
            "llm[0]",
        ),
        (
            llm("    base_url: ftp://HOSTCANARY.example/v1\n"),
            "llm[0].base_url",
        ),
        (llm("    base_url: HOSTCANARY nowhere\n"), "llm[0].base_url"),
        (
            llm("    base_url: http://u:PWCANARY@HOSTCANARY/v1\n"),
            "llm[0].base_url",
        ),
        (
            llm("    base_url: http://127.0.0.1/v1\n    modle: http://HOSTCANARY\n"),
            "llm[0].modle",
        ),
        (
            "llm:\n  - id: c\n    type: http://HOSTCANARY\n".to_owned(),
            "llm[0]",
        ),
        ("stt: http://u:PWCANARY@HOSTCANARY/v1\n".to_owned(), "stt"),
        ("http://HOSTCANARY/v1\n".to_owned(), "relay.yaml"),
    ];
    for (text, place) in cases {
        let shown = errors(&text);
        assert!(shown.contains(place), "{text}\n→ {shown}");
        // URL 을 읽으면 호스트가 소문자가 된다.
        let lower = shown.to_ascii_lowercase();
        assert!(!lower.contains("canary"), "{text}\n→ {shown}");
    }
}

/// 고르는 칸이 여럿이라 틀린 칸을 가리켜야 한다. 적은 값은 싣지 않는다.
#[test]
fn a_wrong_choice_names_the_wrong_field() {
    let entry = |kind: &str, rest: &str| {
        format!(
            "llm:\n  - id: c\n    type: {kind}\n    base_url: http://127.0.0.1/v1\n    model: m\n{rest}"
        )
    };
    let stt = "stt:\n  - id: s\n    type: openai_compatible\n    base_url: http://127.0.0.1/v1\n    model: m\n    device: http://HOSTCANARY\n".to_owned();
    let cases = [
        (stt, "stt[0].device"),
        (
            entry("openai_compatible", "    reasoning_effort: CANARY\n"),
            "llm[0].reasoning_effort",
        ),
        (entry("anthropic", "    effort: CANARY\n"), "llm[0].effort"),
        (entry("CANARY", ""), "llm[0].type"),
    ];
    for (text, place) in cases {
        let shown = errors(&text);
        assert!(shown.contains(place), "{text}\n→ {shown}");
        assert!(!shown.to_ascii_lowercase().contains("canary"), "{shown}");
    }
}

/// 칸 이름 자리에 주소나 키를 붙여 넣으면 이름을 싣지 않고 자리만 알린다.
#[test]
fn a_pasted_secret_in_a_key_place_is_not_repeated() {
    const KEY: &str = "sk-ant-api03-CANARYCANARYCANARY";
    let llm = "llm:\n  - id: c\n    type: openai_compatible\n    base_url: http://127.0.0.1/v1\n    model: m\n";
    let cases = [
        (format!("{llm}    http://HOSTCANARY/v1: 1\n"), "llm[0]"),
        (format!("{llm}    {KEY}: 1\n"), "llm[0]"),
        (
            format!("{llm}    http://HOSTCANARY/v1: 1\n    http://HOSTCANARY/v1: 2\n"),
            "relay.yaml",
        ),
        ("http://HOSTCANARY/v1: 1\n".to_owned(), "relay.yaml"),
        (format!("{KEY}: 1\n"), "relay.yaml"),
    ];
    for (text, place) in cases {
        let shown = errors(&text);
        assert!(shown.contains(place), "{text}\n→ {shown}");
        assert!(
            !shown.to_ascii_lowercase().contains("canary"),
            "{text}\n→ {shown}"
        );
    }
}
