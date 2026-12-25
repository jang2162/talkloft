use serde_json::json;

use super::*;

const TOKEN: &str = "AbCdEf0123456789_-xyz";

#[test]
fn open_session_json_shape_is_stable() {
    let open = OpenSession {
        protocol: PROTOCOL_VERSION,
        bundle: ConfigBundle {
            schema: 3,
            value: json!({ "profile": { "id": "slack" } }),
        },
        utterance: UtteranceMeta {
            profile_id: Some("slack".into()),
            app_id: Some("com.tinyspeck.slackmacgap".into()),
            language: Some("ko".into()),
            started_at_ms: 1_700_000_000_000,
        },
    };
    let value = serde_json::to_value(&open).unwrap();
    assert_eq!(
        value,
        json!({
            "protocol": 1,
            "bundle": { "schema": 3, "value": { "profile": { "id": "slack" } } },
            "utterance": {
                "profile_id": "slack",
                "app_id": "com.tinyspeck.slackmacgap",
                "language": "ko",
                "started_at_ms": 1_700_000_000_000_u64,
            },
        })
    );
    let back: OpenSession = serde_json::from_value(value).unwrap();
    assert_eq!(back, open);
}

#[test]
fn outcome_json_shape_is_stable() {
    let outcome = PipelineOutcome {
        protocol: 1,
        raw_text: "리액트".into(),
        replaced_text: "React".into(),
        final_text: "React.".into(),
        status: OutcomeStatus::Fallback,
        trace: OutcomeTrace {
            chunks: vec![ChunkRecord {
                upstream: "home".into(),
                model: "whisper".into(),
                stt_ms: 300,
                vocabulary_sent: 2,
                text: "리액트".into(),
            }],
            stt_failed_attempts: vec![AttemptRecord {
                chunk: Some(0),
                upstream: "gpu2".into(),
                outcome: "skipped_down".into(),
                elapsed_ms: 0,
            }],
            llm_skipped_reason: Some("fallback_timeout".into()),
            ..OutcomeTrace::default()
        },
    };
    let value = serde_json::to_value(&outcome).unwrap();
    assert_eq!(value["status"], "fallback");
    assert_eq!(value["trace"]["chunks"][0]["vocabulary_sent"], 2);
    assert_eq!(
        value["trace"]["stt_failed_attempts"][0]["outcome"],
        "skipped_down"
    );
    let back: PipelineOutcome = serde_json::from_value(value).unwrap();
    assert_eq!(back, outcome);
}

#[test]
fn unknown_fields_are_refused() {
    let err = serde_json::from_value::<ChunkAck>(
        json!({ "protocol": 1, "transcribed": 1, "warming": false, "text": "x" }),
    );
    assert!(err.is_err());
}

#[test]
fn debug_hides_content() {
    const CANARY: &str = "카나리아-canary";
    let bundle = ConfigBundle {
        schema: 1,
        value: json!({ "instructions": CANARY }),
    };
    let outcome = PipelineOutcome {
        protocol: 1,
        raw_text: CANARY.into(),
        replaced_text: CANARY.into(),
        final_text: CANARY.into(),
        status: OutcomeStatus::Ok,
        trace: OutcomeTrace {
            chunks: vec![ChunkRecord {
                upstream: "u".into(),
                model: "m".into(),
                stt_ms: 1,
                vocabulary_sent: 0,
                text: CANARY.into(),
            }],
            ..OutcomeTrace::default()
        },
    };
    let open = OpenSession {
        protocol: 1,
        bundle: bundle.clone(),
        utterance: UtteranceMeta {
            profile_id: None,
            app_id: None,
            language: None,
            started_at_ms: 0,
        },
    };
    let uri = ConnectUri {
        base_url: "https://relay.example".into(),
        token: TOKEN.into(),
    };
    for debug in [
        format!("{bundle:?}"),
        format!("{outcome:?}"),
        format!("{outcome:#?}"),
        format!("{open:?}"),
    ] {
        assert!(!debug.contains("canary"), "{debug}");
    }
    let debug = format!("{uri:?}");
    assert!(!debug.contains(TOKEN), "{debug}");
}

#[test]
fn connect_uri_round_trips() {
    let uri = ConnectUri::parse(&format!(
        "  talkloft-relay:1:{TOKEN}:https://relay.home.ts.net:8443/base/  "
    ))
    .unwrap();
    assert_eq!(uri.token, TOKEN);
    assert_eq!(uri.base_url, "https://relay.home.ts.net:8443/base");
    assert_eq!(
        uri.to_uri(),
        format!("talkloft-relay:1:{TOKEN}:https://relay.home.ts.net:8443/base")
    );
    assert_eq!(ConnectUri::parse(&uri.to_uri()).unwrap(), uri);
}

#[test]
fn connect_uri_refusals_are_classified() {
    let cases = [
        (
            format!("talkloft-sync:1:{TOKEN}:https://r"),
            UriError::Scheme,
        ),
        (
            format!("talkloft-relay:{TOKEN}:https://r"),
            UriError::Version,
        ),
        (
            format!("talkloft-relay:0:{TOKEN}:https://r"),
            UriError::Version,
        ),
        (
            format!("talkloft-relay:2:{TOKEN}:https://r"),
            UriError::NewerVersion(2),
        ),
        (
            "talkloft-relay:1:short:https://r".to_owned(),
            UriError::Token,
        ),
        (
            "talkloft-relay:1:has+plus/slash0123456:https://r".to_owned(),
            UriError::Token,
        ),
        (format!("talkloft-relay:1:{TOKEN}"), UriError::Token),
        (
            format!("talkloft-relay:1:{TOKEN}:ftp://r"),
            UriError::BaseUrl,
        ),
        (
            format!("talkloft-relay:1:{TOKEN}:https://"),
            UriError::BaseUrl,
        ),
        (
            format!("talkloft-relay:1:{TOKEN}:https://user:pw@r"),
            UriError::BaseUrl,
        ),
    ];
    for (text, want) in cases {
        let got = ConnectUri::parse(&text).unwrap_err();
        assert_eq!(got, want, "{text}");
        assert!(!got.to_string().contains(TOKEN));
    }
}

#[test]
fn error_codes_map_to_device_classes() {
    use DeviceErrorClass::*;
    assert_eq!(
        ErrorCode::NoUpstream.device_class(),
        Unavailable {
            detail: "no_upstream"
        }
    );
    assert_eq!(
        ErrorCode::Protocol.device_class(),
        Unavailable { detail: "protocol" }
    );
    assert_eq!(
        ErrorCode::Schema.device_class(),
        Unavailable { detail: "schema" }
    );
    assert_eq!(ErrorCode::Unauthorized.device_class(), Auth);
    // 한도는 다시 연결할 일이 아니다: 토큰 거절(`Auth`)로 옮기지 않는다.
    assert_eq!(
        ErrorCode::LimitExceeded.device_class(),
        Unavailable {
            detail: "limit_exceeded"
        }
    );
    assert_eq!(
        ErrorCode::RateLimited.device_class(),
        Unavailable {
            detail: "rate_limited"
        }
    );
    assert_eq!(
        ErrorCode::BadRequest.device_class(),
        Unavailable {
            detail: "bad_request"
        }
    );
    assert_eq!(
        ErrorCode::TooLarge.device_class(),
        Unavailable {
            detail: "too_large"
        }
    );
    assert_eq!(
        serde_json::to_value(ErrorCode::NoUpstream).unwrap(),
        "no_upstream"
    );
}

#[test]
fn paths_are_built_under_the_sessions_path() {
    assert_eq!(path::chunk("s1", 3), "/v1/pipeline/sessions/s1/chunks/3");
    assert_eq!(path::finish("s1"), "/v1/pipeline/sessions/s1/finish");
    assert_eq!(path::cancel("s1"), "/v1/pipeline/sessions/s1/cancel");
}
