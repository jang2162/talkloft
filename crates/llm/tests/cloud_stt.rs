//! 클라우드 STT(D-73): `DeepgramStt`·`ElevenLabsStt` 의 요청 모양, 용어 한도, 응답 파싱, 오류 분류, 키, 연결 확인.
//! 실제 API 는 부르지 않는다 — 가짜 HTTP 서버(wiremock)로만 본다.

mod common;

use std::sync::Arc;

use common::multipart::*;
use common::*;
use secrecy::SecretString;
use serde_json::json;
use talkloft_config::config_file::{SttProviderConfig, SttProviderType};
use talkloft_config::secret::SecretRef;
use talkloft_core::{
    CancelToken, ChainEntry, ErrorKind, ProviderError, Sensitive, SttChain, SttOutput, SttProvider,
    SttRequest,
};
use talkloft_llm::{
    DEEPGRAM_BASE_URL, DEEPGRAM_MODEL, DeepgramStt, ELEVENLABS_BASE_URL, ELEVENLABS_MODEL,
    ElevenLabsStt, SttCheck, check_connection, encode_pcm16, encode_wav,
};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

fn base(server: &MockServer) -> String {
    format!("{}/v1", server.uri())
}

fn request(vocabulary: &[&str], context: Option<&str>, language: Option<&str>) -> SttRequest {
    SttRequest {
        pcm: Arc::from(vec![0.25f32; 1600]),
        language: language.map(str::to_owned),
        vocabulary: vocabulary.iter().map(|t| (*t).to_owned()).collect(),
        context_terms: 0,
        context_prompt: context.map(|c| Sensitive::new(c.to_owned())),
    }
}

async fn only_request(server: &MockServer) -> Request {
    let mut requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    requests.remove(0)
}

/// 받은 요청의 쿼리 쌍(디코딩한 값, 순서 그대로).
fn query(request: &Request) -> Vec<(String, String)> {
    request
        .url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

fn values(pairs: &[(String, String)], key: &str) -> Vec<String> {
    pairs
        .iter()
        .filter(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
        .collect()
}

fn one(pairs: &[(String, String)], key: &str) -> Option<String> {
    let found = values(pairs, key);
    assert!(found.len() <= 1, "{key}: {found:?}");
    found.into_iter().next()
}

/// 오류 본문에 요청 내용과 키를 되돌려 주는 서버. 그래도 오류에 실리면 안 된다.
async fn mount_status(server: &MockServer, status: u16) {
    let echo = format!("{{\"error\":\"{KEY_CANARY} {USER_CANARY}\"}}");
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(status).set_body_string(echo))
        .mount(server)
        .await;
}

// --- 두 종류에 같이 쓰는 꼴 --------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
enum Kind {
    Deepgram,
    ElevenLabs,
}

const KINDS: [Kind; 2] = [Kind::Deepgram, Kind::ElevenLabs];

impl Kind {
    fn path(self) -> &'static str {
        match self {
            Self::Deepgram => "/v1/listen",
            Self::ElevenLabs => "/v1/speech-to-text",
        }
    }

    fn body(self, text: &str) -> serde_json::Value {
        match self {
            Self::Deepgram => deepgram_body(text),
            Self::ElevenLabs => json!({ "language_code": "kor", "text": text, "words": [] }),
        }
    }

    fn provider(self, base_url: &str, key: Option<SecretString>) -> Arc<dyn SttProvider> {
        match self {
            Self::Deepgram => {
                Arc::new(DeepgramStt::new("cloud", base_url, "nova-3", key, None, true).unwrap())
            }
            Self::ElevenLabs => Arc::new(
                ElevenLabsStt::new("cloud", base_url, "scribe_v2", key, None, true, false).unwrap(),
            ),
        }
    }

    fn config(self, base_url: &str) -> SttProviderConfig {
        let kind = match self {
            Self::Deepgram => SttProviderType::Deepgram,
            Self::ElevenLabs => SttProviderType::Elevenlabs,
        };
        SttProviderConfig {
            base_url: Some(base_url.to_owned()),
            ..SttProviderConfig::cloud(kind, SecretRef::Keychain("cloud".into()))
        }
    }

    async fn mount_text(self, server: &MockServer, text: &str) {
        Mock::given(method("POST"))
            .and(path(self.path()))
            .respond_with(ResponseTemplate::new(200).set_body_json(self.body(text)))
            .mount(server)
            .await;
    }
}

fn deepgram_body(transcript: &str) -> serde_json::Value {
    json!({
        "metadata": { "request_id": "x" },
        "results": { "channels": [ { "alternatives": [ { "transcript": transcript, "confidence": 0.9 } ] } ] }
    })
}

// --- Deepgram: 요청 모양 ------------------------------------------------------------

fn deepgram(server: &MockServer, language: Option<&str>) -> DeepgramStt {
    DeepgramStt::new(
        "deepgram",
        &base(server),
        "nova-3",
        key(),
        language.map(str::to_owned),
        true,
    )
    .unwrap()
}

#[tokio::test]
async fn deepgram_sends_the_wav_as_the_body_with_fixed_query_values() {
    let server = MockServer::start().await;
    Kind::Deepgram.mount_text(&server, "배포 스크립트").await;
    let result = deepgram(&server, None)
        .transcribe(
            request(
                &["React", "use Effect", "C++ & Rust", "한국어 용어"],
                Some(USER_CANARY),
                Some("ko"),
            ),
            CancelToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(result.text.expose(), "배포 스크립트");
    assert_eq!(result.model, "nova-3");
    assert_eq!(result.language.as_deref(), Some("ko"));
    assert!(!result.vocabulary_echo_removed);

    let received = only_request(&server).await;
    assert_eq!(received.method.as_str(), "POST");
    assert_eq!(received.url.path(), "/v1/listen");
    assert_eq!(
        received.headers.get("authorization").unwrap(),
        &format!("Token {KEY_CANARY}")
    );
    assert_eq!(received.headers.get("content-type").unwrap(), "audio/wav");
    assert_eq!(
        received.body,
        encode_wav(&[0.25f32; 1600]),
        "본문은 WAV 바이트 그대로"
    );

    let pairs = query(&received);
    assert_eq!(one(&pairs, "model").as_deref(), Some("nova-3"));
    assert_eq!(one(&pairs, "language").as_deref(), Some("ko"));
    assert_eq!(one(&pairs, "detect_language"), None);
    assert_eq!(one(&pairs, "smart_format").as_deref(), Some("true"));
    assert_eq!(one(&pairs, "punctuate").as_deref(), Some("true"));
    assert_eq!(one(&pairs, "mip_opt_out").as_deref(), Some("true"));
    // 용어마다 `keyterm` 하나, 순서 그대로. 공백·`+`·`&`·한글은 인코딩되어 다른 쿼리 칸으로 새지 않는다.
    assert_eq!(
        values(&pairs, "keyterm"),
        ["React", "use Effect", "C++ & Rust", "한국어 용어"]
    );
    let raw = received.url.query().unwrap();
    assert!(raw.contains("keyterm=use+Effect"), "{raw}");
    assert!(raw.contains("keyterm=C%2B%2B+%26+Rust"), "{raw}");
    assert!(raw.contains("keyterm=%ED%95%9C"), "{raw}");
    // 앞 조각 문맥은 싣지 않는다(받는 칸이 없다).
    assert!(
        !raw.contains("CANARY") && !raw.contains("%EB%B0%9B"),
        "{raw}"
    );
}

/// 자동 감지(`null`)면 `detect_language=true`, 제공자의 `language` 가 있으면 요청의 언어 대신 그것이다.
#[tokio::test]
async fn deepgram_language_follows_the_request_or_the_provider_override() {
    for (provider_language, request_language, expected) in [
        (None, None, None),
        (Some("multi"), Some("ko"), Some("multi")),
        (Some("multi"), None, Some("multi")),
    ] {
        let server = MockServer::start().await;
        Kind::Deepgram.mount_text(&server, "x").await;
        let result = deepgram(&server, provider_language)
            .transcribe(request(&[], None, request_language), CancelToken::new())
            .await
            .unwrap();
        assert_eq!(result.language.as_deref(), request_language);
        let pairs = query(&only_request(&server).await);
        assert_eq!(one(&pairs, "language").as_deref(), expected);
        let detect = one(&pairs, "detect_language");
        assert_eq!(detect.as_deref(), expected.is_none().then_some("true"));
        assert!(
            values(&pairs, "keyterm").is_empty(),
            "용어가 없으면 칸도 없다"
        );
    }
}

/// 용어는 앞에서부터 50개·합 400자까지 싣고, 실은 수를 `vocabulary_sent` 로 알린다.
#[tokio::test]
async fn deepgram_cuts_the_terms_at_its_limits_and_reports_how_many() {
    let server = MockServer::start().await;
    Kind::Deepgram.mount_text(&server, "x").await;
    let stt = deepgram(&server, None);
    let list: Vec<String> = (0..60).map(|i| format!("term{i}")).collect();
    let mut req = request(&[], None, None);
    req.vocabulary = list.clone();
    assert_eq!(stt.vocabulary_sent(&req), Some(50));
    stt.transcribe(req, CancelToken::new()).await.unwrap();
    let pairs = query(&only_request(&server).await);
    assert_eq!(values(&pairs, "keyterm"), list[..50]);

    let few = request(&["React", "", "Tauri"], None, None);
    assert_eq!(stt.vocabulary_sent(&few), None);
    let long = request(&[&"a".repeat(390), &"b".repeat(20), "c"], None, None);
    assert_eq!(stt.vocabulary_sent(&long), Some(1));
}

#[test]
fn deepgram_from_config_fills_in_the_defaults() {
    let config = SttProviderConfig::cloud(
        SttProviderType::Deepgram,
        SecretRef::Keychain("deepgram".into()),
    );
    let stt = DeepgramStt::from_config("deepgram", &config, key()).unwrap();
    assert_eq!(stt.id(), "deepgram");
    let caps = stt.capabilities();
    assert!(!caps.vocabulary, "생략하면 용어를 싣지 않는다");
    assert!(!caps.context_prompt);
    assert!(caps.audio_leaves_device, "기본 주소는 늘 기기 밖");
    assert_eq!(DEEPGRAM_BASE_URL, "https://api.deepgram.com/v1");
    assert_eq!(DEEPGRAM_MODEL, "nova-3");

    let mut other = SttProviderConfig::openai_compatible("http://127.0.0.1:1/v1", "m");
    assert!(DeepgramStt::from_config("x", &other, None).is_err());
    other.kind = SttProviderType::Elevenlabs;
    assert!(DeepgramStt::from_config("x", &other, None).is_err());
    let bad = SttProviderConfig {
        base_url: Some("ftp://x/v1".into()),
        ..config
    };
    assert!(DeepgramStt::from_config("x", &bad, None).is_err());
}

/// 설정의 주소·모델·`vocabulary` 가 요청에 그대로 간다.
#[tokio::test]
async fn deepgram_from_config_uses_the_configured_model_and_address() {
    let server = MockServer::start().await;
    Kind::Deepgram.mount_text(&server, "x").await;
    let config = SttProviderConfig {
        model: Some("nova-3-general".into()),
        vocabulary: Some(true),
        language: Some("multi".into()),
        ..Kind::Deepgram.config(&base(&server))
    };
    let stt = DeepgramStt::from_config("deepgram", &config, key()).unwrap();
    assert!(stt.capabilities().vocabulary);
    assert!(!stt.capabilities().audio_leaves_device, "루프백 주소");
    let result = stt
        .transcribe(request(&["Tauri"], None, Some("ko")), CancelToken::new())
        .await
        .unwrap();
    assert_eq!(result.model, "nova-3-general");
    let pairs = query(&only_request(&server).await);
    assert_eq!(one(&pairs, "model").as_deref(), Some("nova-3-general"));
    assert_eq!(one(&pairs, "language").as_deref(), Some("multi"));
    assert_eq!(values(&pairs, "keyterm"), ["Tauri"]);
}

#[tokio::test]
async fn deepgram_responses_of_another_shape_are_invalid_output() {
    for body in [
        ResponseTemplate::new(200).set_body_json(json!({ "results": {} })),
        ResponseTemplate::new(200).set_body_json(json!({ "results": { "channels": [] } })),
        ResponseTemplate::new(200)
            .set_body_json(json!({ "results": { "channels": [ { "alternatives": [] } ] } })),
        ResponseTemplate::new(200).set_body_json(
            json!({ "results": { "channels": [ { "alternatives": [ { "transcript": 42 } ] } ] } }),
        ),
        // OpenAI 꼴(`text`)도 Deepgram 응답이 아니다.
        ResponseTemplate::new(200).set_body_json(json!({ "text": "x" })),
        ResponseTemplate::new(200).set_body_json(json!([deepgram_body("x")])),
        ResponseTemplate::new(200).set_body_string("not json"),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(body)
            .mount(&server)
            .await;
        let error = deepgram(&server, None)
            .transcribe(request(&[], None, None), CancelToken::new())
            .await
            .unwrap_err();
        assert_eq!(error, ProviderError::invalid_output("malformed response"));
    }
}

// --- ElevenLabs: 요청 모양 -----------------------------------------------------------

fn elevenlabs(server: &MockServer, language: Option<&str>, zero_retention: bool) -> ElevenLabsStt {
    ElevenLabsStt::new(
        "elevenlabs",
        &base(server),
        "scribe_v2",
        key(),
        language.map(str::to_owned),
        true,
        zero_retention,
    )
    .unwrap()
}

#[tokio::test]
async fn elevenlabs_sends_headerless_pcm_in_a_multipart_request() {
    let server = MockServer::start().await;
    Kind::ElevenLabs.mount_text(&server, "배포 스크립트").await;
    let result = elevenlabs(&server, None, false)
        .transcribe(
            request(
                &["React", "use Effect", "한국어 용어"],
                Some(USER_CANARY),
                Some("ko"),
            ),
            CancelToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(result.text.expose(), "배포 스크립트");
    assert_eq!(result.model, "scribe_v2");
    assert!(!result.vocabulary_echo_removed);

    let received = only_request(&server).await;
    assert_eq!(received.url.path(), "/v1/speech-to-text");
    assert_eq!(
        received.url.query(),
        None,
        "무보존이 꺼져 있으면 쿼리가 없다"
    );
    assert_eq!(received.headers.get("xi-api-key").unwrap(), KEY_CANARY);
    assert!(received.headers.get("authorization").is_none());
    let fields = fields(&received);
    let file = field(&fields, "file").expect("file 칸");
    assert_eq!(
        file.body,
        encode_pcm16(&[0.25f32; 1600]),
        "머리 없는 16비트 PCM"
    );
    assert_eq!(file.body.len(), 1600 * 2);
    assert_ne!(&file.body[..4], b"RIFF");
    assert_eq!(
        text_field(&fields, "file_format").as_deref(),
        Some("pcm_s16le_16")
    );
    assert_eq!(
        text_field(&fields, "model_id").as_deref(),
        Some("scribe_v2")
    );
    assert_eq!(text_field(&fields, "language_code").as_deref(), Some("ko"));
    let keyterms: Vec<String> = fields
        .iter()
        .filter(|f| f.name == "keyterms")
        .map(|f| String::from_utf8(f.body.clone()).unwrap())
        .collect();
    assert_eq!(
        keyterms,
        ["React", "use Effect", "한국어 용어"],
        "용어마다 한 칸"
    );
    let names: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
    assert!(!names.iter().any(|n| n.contains("prompt")), "{names:?}");
    assert!(
        !fields
            .iter()
            .any(|f| String::from_utf8_lossy(&f.body).contains("CANARY")),
        "앞 조각 문맥은 싣지 않는다"
    );
}

#[tokio::test]
async fn elevenlabs_zero_retention_adds_enable_logging_false() {
    let server = MockServer::start().await;
    Kind::ElevenLabs.mount_text(&server, "x").await;
    elevenlabs(&server, None, true)
        .transcribe(request(&[], None, None), CancelToken::new())
        .await
        .unwrap();
    let received = only_request(&server).await;
    assert_eq!(received.url.path(), "/v1/speech-to-text");
    assert_eq!(
        query(&received),
        [("enable_logging".to_owned(), "false".to_owned())]
    );
}

/// 자동 감지(`null`)면 `language_code` 칸을 싣지 않고, 제공자의 `language` 가 있으면 그것이다.
#[tokio::test]
async fn elevenlabs_language_code_is_left_out_for_auto_detection() {
    for (provider_language, request_language, expected) in [
        (None, None, None),
        (Some("en"), Some("ko"), Some("en")),
        (Some("en"), None, Some("en")),
    ] {
        let server = MockServer::start().await;
        Kind::ElevenLabs.mount_text(&server, "x").await;
        elevenlabs(&server, provider_language, false)
            .transcribe(request(&[], None, request_language), CancelToken::new())
            .await
            .unwrap();
        let fields = fields(&only_request(&server).await);
        assert_eq!(text_field(&fields, "language_code").as_deref(), expected);
        assert!(field(&fields, "keyterms").is_none());
    }
}

/// 용어는 200개까지, 하나에 50자·5낱말을 넘는 용어에서 멈춘다.
#[tokio::test]
async fn elevenlabs_cuts_the_terms_at_its_limits_and_reports_how_many() {
    let server = MockServer::start().await;
    Kind::ElevenLabs.mount_text(&server, "x").await;
    let stt = elevenlabs(&server, None, false);
    let req = request(
        &["React", "one two three four five six", "Tauri"],
        None,
        None,
    );
    assert_eq!(stt.vocabulary_sent(&req), Some(1));
    stt.transcribe(req, CancelToken::new()).await.unwrap();
    let fields = fields(&only_request(&server).await);
    let sent: Vec<_> = fields.iter().filter(|f| f.name == "keyterms").collect();
    assert_eq!(sent.len(), 1);

    let many: Vec<String> = (0..201).map(|i| format!("t{i}")).collect();
    let mut req = request(&[], None, None);
    req.vocabulary = many;
    assert_eq!(stt.vocabulary_sent(&req), Some(200));
    let long = request(&[&"가".repeat(51)], None, None);
    assert_eq!(stt.vocabulary_sent(&long), Some(0));
}

#[test]
fn elevenlabs_from_config_fills_in_the_defaults() {
    let mut config = SttProviderConfig::cloud(
        SttProviderType::Elevenlabs,
        SecretRef::Keychain("elevenlabs".into()),
    );
    let stt = ElevenLabsStt::from_config("elevenlabs", &config, key()).unwrap();
    let caps = stt.capabilities();
    assert!(!caps.vocabulary && !caps.context_prompt);
    assert!(caps.audio_leaves_device);
    assert_eq!(ELEVENLABS_BASE_URL, "https://api.elevenlabs.io/v1");
    assert_eq!(ELEVENLABS_MODEL, "scribe_v2");
    config.kind = SttProviderType::Deepgram;
    assert!(ElevenLabsStt::from_config("x", &config, None).is_err());
}

#[tokio::test]
async fn elevenlabs_from_config_uses_zero_retention_model_and_vocabulary() {
    let server = MockServer::start().await;
    Kind::ElevenLabs.mount_text(&server, "x").await;
    let config = SttProviderConfig {
        model: Some("scribe_v3".into()),
        vocabulary: Some(true),
        zero_retention: Some(true),
        ..Kind::ElevenLabs.config(&base(&server))
    };
    let stt = ElevenLabsStt::from_config("elevenlabs", &config, key()).unwrap();
    assert!(stt.capabilities().vocabulary);
    stt.transcribe(request(&["Tauri"], None, None), CancelToken::new())
        .await
        .unwrap();
    let received = only_request(&server).await;
    assert_eq!(
        one(&query(&received), "enable_logging").as_deref(),
        Some("false")
    );
    let fields = fields(&received);
    assert_eq!(
        text_field(&fields, "model_id").as_deref(),
        Some("scribe_v3")
    );
    assert_eq!(text_field(&fields, "keyterms").as_deref(), Some("Tauri"));
}

#[tokio::test]
async fn elevenlabs_responses_of_another_shape_are_invalid_output() {
    for body in [
        ResponseTemplate::new(200).set_body_json(json!({ "words": [] })),
        ResponseTemplate::new(200).set_body_json(json!({ "text": null })),
        ResponseTemplate::new(200).set_body_json(json!(["text"])),
        ResponseTemplate::new(200).set_body_json(deepgram_body("x")),
        ResponseTemplate::new(200).set_body_string("not json"),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(body)
            .mount(&server)
            .await;
        let error = elevenlabs(&server, None, false)
            .transcribe(request(&[], None, None), CancelToken::new())
            .await
            .unwrap_err();
        assert_eq!(error, ProviderError::invalid_output("malformed response"));
    }
}

// --- 두 종류 공통: 응답·오류·키·체인 ------------------------------------------------------

#[tokio::test]
async fn an_empty_transcript_is_a_silent_chunk_not_an_error() {
    for kind in KINDS {
        let server = MockServer::start().await;
        kind.mount_text(&server, "").await;
        let result = kind
            .provider(&base(&server), key())
            .transcribe(request(&[], None, None), CancelToken::new())
            .await
            .unwrap();
        assert_eq!(result.text.expose(), "", "{kind:?}");
    }
}

/// 성공 본문은 1 MiB 까지만 읽는다.
#[tokio::test]
async fn a_response_over_1_mib_is_invalid_output() {
    for kind in KINDS {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(kind.body(&"가".repeat(400_000))),
            )
            .mount(&server)
            .await;
        let error = kind
            .provider(&base(&server), key())
            .transcribe(request(&[], None, None), CancelToken::new())
            .await
            .unwrap_err();
        assert_eq!(
            error,
            ProviderError::invalid_output("response too large"),
            "{kind:?}"
        );
    }
}

/// 오류 분류는 `http.rs` 의 표 그대로다(402 잔액 없음도 `Unavailable`, D-73). 오류 본문은 읽지 않는다.
#[tokio::test]
async fn http_errors_are_classified_without_reading_the_body() {
    for kind in KINDS {
        for (status, expected) in [
            (401, ErrorKind::Auth),
            (403, ErrorKind::Auth),
            (400, ErrorKind::Unavailable),
            (402, ErrorKind::Unavailable),
            (404, ErrorKind::Unavailable),
            (422, ErrorKind::Unavailable),
            (429, ErrorKind::Unavailable),
            (500, ErrorKind::Unavailable),
            (503, ErrorKind::Unavailable),
        ] {
            let server = MockServer::start().await;
            mount_status(&server, status).await;
            let error = kind
                .provider(&base(&server), key())
                .transcribe(request(&[USER_CANARY], None, None), CancelToken::new())
                .await
                .unwrap_err();
            assert_eq!(error.kind(), expected, "{kind:?} {status}");
            assert!(
                error.to_string().contains(&format!("http {status}")),
                "{error}"
            );
            assert_error_clean(&error);
        }
    }
}

#[tokio::test]
async fn redirects_are_not_followed() {
    for kind in KINDS {
        let server = MockServer::start().await;
        Mock::given(path(kind.path()))
            .respond_with(ResponseTemplate::new(302).insert_header("location", "/elsewhere"))
            .mount(&server)
            .await;
        Mock::given(path("/elsewhere"))
            .respond_with(ResponseTemplate::new(200).set_body_json(kind.body("followed")))
            .mount(&server)
            .await;
        let error = kind
            .provider(&base(&server), key())
            .transcribe(request(&[], None, None), CancelToken::new())
            .await
            .unwrap_err();
        assert_eq!(error, ProviderError::unavailable("http 302"), "{kind:?}");
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
    }
}

#[tokio::test]
async fn connection_refused_is_unavailable() {
    let closed = closed_base_url().await;
    for kind in KINDS {
        let error = kind
            .provider(&closed, key())
            .transcribe(request(&[], None, None), CancelToken::new())
            .await
            .unwrap_err();
        assert_eq!(
            error,
            ProviderError::unavailable("connect failed"),
            "{kind:?}"
        );
    }
}

/// `api_key` 는 필수다. 키를 얻지 못했으면 보내지 않고 `Auth`(`missing api key`)다.
#[tokio::test]
async fn without_a_key_nothing_is_sent() {
    for kind in KINDS {
        let server = MockServer::start().await;
        kind.mount_text(&server, "x").await;
        let error = kind
            .provider(&base(&server), None)
            .transcribe(request(&[], None, None), CancelToken::new())
            .await
            .unwrap_err();
        assert_eq!(error, ProviderError::auth("missing api key"), "{kind:?}");
        assert!(server.received_requests().await.unwrap().is_empty());
    }
}

#[tokio::test]
async fn cancelling_returns_at_once() {
    for kind in KINDS {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(kind.body("late"))
                    .set_delay(SLOW),
            )
            .mount(&server)
            .await;
        let cancel = CancelToken::new();
        cancel_after(&cancel, std::time::Duration::from_millis(50));
        let started = std::time::Instant::now();
        let error = kind
            .provider(&base(&server), key())
            .transcribe(request(&[], None, None), cancel)
            .await
            .unwrap_err();
        assert_eq!(error, ProviderError::Cancelled, "{kind:?}");
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }
}

/// 체인은 `context_prompt` 가 거짓인 칸에 앞 조각 문맥을 넘기지 않고, `vocabulary` 가 거짓이면 용어도 넘기지 않는다.
#[tokio::test]
async fn the_chain_drops_context_and_unwanted_vocabulary() {
    for kind in KINDS {
        let server = MockServer::start().await;
        kind.mount_text(&server, "x").await;
        let provider = kind.provider(&base(&server), key());
        assert!(!provider.capabilities().context_prompt);
        let chain = SttChain::new(vec![ChainEntry::new(provider, None)]);
        let outcome = chain
            .transcribe(
                &request(&["React"], Some(USER_CANARY), None),
                None,
                &CancelToken::new(),
            )
            .await;
        assert!(
            matches!(outcome.output, SttOutput::Provider { .. }),
            "{kind:?}"
        );
        let received = only_request(&server).await;
        let raw = format!(
            "{:?} {}",
            received.url,
            String::from_utf8_lossy(&received.body)
        );
        assert!(
            !raw.contains("CANARY") && !raw.contains("카나리아"),
            "{kind:?}"
        );
    }
    // 용어를 싣지 않는 제공자: 체인이 용어를 버린다.
    let server = MockServer::start().await;
    Kind::Deepgram.mount_text(&server, "x").await;
    let no_vocab = DeepgramStt::new("d", &base(&server), "nova-3", key(), None, false).unwrap();
    let chain = SttChain::new(vec![ChainEntry::new(Arc::new(no_vocab), None)]);
    chain
        .transcribe(&request(&["React"], None, None), None, &CancelToken::new())
        .await;
    assert!(values(&query(&only_request(&server).await), "keyterm").is_empty());
}

#[test]
fn debug_output_hides_the_key_and_the_address() {
    let deepgram = DeepgramStt::new(
        "d",
        "https://user:pw-CANARY@api.deepgram.com/v1",
        "nova-3",
        key(),
        Some("multi".into()),
        true,
    )
    .unwrap();
    let elevenlabs = ElevenLabsStt::new(
        "e",
        "https://user:pw-CANARY@api.elevenlabs.io/v1",
        "scribe_v2",
        key(),
        None,
        true,
        true,
    )
    .unwrap();
    for debug in [format!("{deepgram:?}"), format!("{elevenlabs:?}")] {
        assert_no_canary(&debug);
        assert!(debug.contains("has_api_key: true"), "{debug}");
    }
}

// --- 연결 확인 ------------------------------------------------------------------------

#[tokio::test]
async fn connection_check_sends_one_second_of_silence_without_terms() {
    for kind in KINDS {
        let server = MockServer::start().await;
        kind.mount_text(&server, "").await;
        let result = check_connection(&kind.config(&base(&server)), Some("ko"), key()).await;
        assert!(
            matches!(result, SttCheck::Connected(_)),
            "{kind:?} {result:?}"
        );
        let received = only_request(&server).await;
        match kind {
            Kind::Deepgram => {
                assert_eq!(received.body.len(), 44 + 16_000 * 2, "1초");
                assert!(received.body[44..].iter().all(|&b| b == 0), "무음");
                let pairs = query(&received);
                assert!(values(&pairs, "keyterm").is_empty());
                assert_eq!(one(&pairs, "language").as_deref(), Some("ko"));
                assert_eq!(one(&pairs, "mip_opt_out").as_deref(), Some("true"));
            }
            Kind::ElevenLabs => {
                let fields = fields(&received);
                let file = &field(&fields, "file").unwrap().body;
                assert_eq!(file.len(), 16_000 * 2, "1초");
                assert!(file.iter().all(|&b| b == 0), "무음");
                assert!(field(&fields, "keyterms").is_none());
                assert_eq!(text_field(&fields, "language_code").as_deref(), Some("ko"));
            }
        }
    }
}

#[tokio::test]
async fn connection_check_results_are_classified() {
    for kind in KINDS {
        for (status, expected) in [
            (401, SttCheck::AuthFailed(401)),
            (403, SttCheck::AuthFailed(403)),
            (404, SttCheck::NotFound),
            (402, SttCheck::ServerError(402)),
            (500, SttCheck::ServerError(500)),
        ] {
            let server = MockServer::start().await;
            mount_status(&server, status).await;
            let result = check_connection(&kind.config(&base(&server)), None, key()).await;
            assert_eq!(result, expected, "{kind:?} {status}");
        }

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "nothing": [] })))
            .mount(&server)
            .await;
        let result = check_connection(&kind.config(&base(&server)), None, key()).await;
        assert_eq!(result, SttCheck::MalformedResponse, "{kind:?}");

        let closed = closed_base_url().await;
        let result = check_connection(&kind.config(&closed), None, key()).await;
        assert_eq!(result, SttCheck::ConnectFailed, "{kind:?}");

        let server = MockServer::start().await;
        kind.mount_text(&server, "x").await;
        let result = check_connection(&kind.config(&base(&server)), None, None).await;
        assert_eq!(result, SttCheck::MissingKey, "{kind:?}");
        assert!(server.received_requests().await.unwrap().is_empty());

        let result = check_connection(&kind.config("not a url"), None, key()).await;
        assert_eq!(result, SttCheck::InvalidAddress, "{kind:?}");
    }
    let local = SttProviderConfig::transcribe_cpp();
    assert_eq!(
        check_connection(&local, None, None).await,
        SttCheck::InvalidAddress
    );
}
