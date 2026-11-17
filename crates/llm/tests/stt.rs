//! `OpenAiCompatibleStt`(D-55): 요청 모양, 응답 파싱, 오류 분류, 키, 덤프 지우기, 연결 확인.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use secrecy::SecretString;
use serde_json::json;
use talkloft_config::config_file::SttProviderConfig;
use talkloft_config::secret::SecretRef;
use talkloft_core::{
    CancelToken, ChainEntry, ErrorKind, ProviderError, Sensitive, SttChain, SttOutput, SttProvider,
    SttRequest,
};
use talkloft_llm::{OpenAiCompatibleStt, SttCheck, check_connection};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

const SLOW: Duration = Duration::from_secs(30);

fn base(server: &MockServer) -> String {
    format!("{}/v1", server.uri())
}

fn provider(server: &MockServer, api_key: Option<SecretString>) -> OpenAiCompatibleStt {
    let key_required = api_key.is_some();
    OpenAiCompatibleStt::new(
        "remote",
        &base(server),
        "whisper-large-v3-turbo",
        key_required,
        api_key,
        true,
    )
    .unwrap()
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

async fn mount_text(server: &MockServer, text: &str) {
    Mock::given(method("POST"))
        .and(path("/v1/audio/transcriptions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "text": text })))
        .mount(server)
        .await;
}

async fn mount_status(server: &MockServer, status: u16) {
    // 오류 본문에 요청 내용과 키를 되돌려 주는 서버도 있다. 그래도 오류에 실리면 안 된다.
    let echo = format!("{{\"error\":\"{KEY_CANARY} {USER_CANARY}\"}}");
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(status).set_body_string(echo))
        .mount(server)
        .await;
}

/// multipart 본문의 한 칸.
#[derive(Debug)]
struct Field {
    name: String,
    file_name: Option<String>,
    content_type: Option<String>,
    body: Vec<u8>,
}

/// 받은 요청의 multipart 칸들. 시험용으로 RFC 7578 의 단순한 꼴만 읽는다.
fn fields(request: &Request) -> Vec<Field> {
    let content_type = request
        .headers
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let boundary = content_type
        .split("boundary=")
        .nth(1)
        .expect("multipart boundary")
        .trim_matches('"');
    let delimiter = format!("--{boundary}");
    let body = &request.body;
    let mut out = Vec::new();
    let positions: Vec<usize> = find_all(body, delimiter.as_bytes());
    for pair in positions.windows(2) {
        let part = &body[pair[0] + delimiter.len()..pair[1]];
        let part = part.strip_prefix(b"\r\n").unwrap_or(part);
        let part = part.strip_suffix(b"\r\n").unwrap_or(part);
        let split = find_all(part, b"\r\n\r\n")[0];
        let head = String::from_utf8_lossy(&part[..split]).into_owned();
        let mut name = String::new();
        let mut file_name = None;
        let mut content_type = None;
        for line in head.lines() {
            let lower = line.to_ascii_lowercase();
            if lower.starts_with("content-disposition") {
                name = attribute(line, "name").unwrap();
                file_name = attribute(line, "filename");
            } else if lower.starts_with("content-type") {
                content_type = Some(line.split(':').nth(1).unwrap().trim().to_owned());
            }
        }
        out.push(Field {
            name,
            file_name,
            content_type,
            body: part[split + 4..].to_vec(),
        });
    }
    out
}

fn find_all(haystack: &[u8], needle: &[u8]) -> Vec<usize> {
    (0..=haystack.len().saturating_sub(needle.len()))
        .filter(|&i| &haystack[i..i + needle.len()] == needle)
        .collect()
}

fn attribute(line: &str, key: &str) -> Option<String> {
    let marker = format!(" {key}=\"");
    let start = line.find(&marker)? + marker.len();
    let end = line[start..].find('"')? + start;
    Some(line[start..end].to_owned())
}

fn field<'a>(fields: &'a [Field], name: &str) -> Option<&'a Field> {
    fields.iter().find(|f| f.name == name)
}

fn text_field(fields: &[Field], name: &str) -> Option<String> {
    field(fields, name).map(|f| String::from_utf8(f.body.clone()).unwrap())
}

async fn only_request(server: &MockServer) -> Request {
    let mut requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    requests.remove(0)
}

// --- 요청 모양 ------------------------------------------------------------------

#[tokio::test]
async fn sends_a_multipart_transcription_request() {
    let server = MockServer::start().await;
    mount_text(&server, "배포 스크립트").await;
    let stt = provider(&server, key());
    let result = stt
        .transcribe(
            request(&["React", "Tauri"], Some("앞 조각"), Some("ko")),
            CancelToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(result.text.expose(), "배포 스크립트");
    assert_eq!(result.model, "whisper-large-v3-turbo");
    assert_eq!(result.language.as_deref(), Some("ko"));
    assert_eq!(
        (
            &result.revision,
            &result.quant,
            &result.sha256_prefix,
            &result.device
        ),
        (&None, &None, &None, &None)
    );
    assert!(!result.vocabulary_echo_removed);

    let received = only_request(&server).await;
    assert_eq!(received.method.as_str(), "POST");
    assert_eq!(received.url.path(), "/v1/audio/transcriptions");
    assert_eq!(
        received.headers.get("authorization").unwrap(),
        &format!("Bearer {KEY_CANARY}")
    );
    let fields = fields(&received);
    let file = field(&fields, "file").expect("file 칸");
    assert_eq!(file.file_name.as_deref(), Some("audio.wav"));
    assert_eq!(file.content_type.as_deref(), Some("audio/wav"));
    let wav = &file.body;
    assert_eq!(&wav[0..4], b"RIFF");
    assert_eq!(&wav[8..12], b"WAVE");
    assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1, "모노");
    assert_eq!(
        u32::from_le_bytes(wav[24..28].try_into().unwrap()),
        16_000,
        "16 kHz"
    );
    assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 16, "16비트");
    assert_eq!(
        u32::from_le_bytes(wav[40..44].try_into().unwrap()),
        1600 * 2,
        "샘플 수"
    );
    assert_eq!(wav.len(), 44 + 1600 * 2);
    assert_eq!(
        text_field(&fields, "model").as_deref(),
        Some("whisper-large-v3-turbo")
    );
    assert_eq!(text_field(&fields, "language").as_deref(), Some("ko"));
    assert_eq!(
        text_field(&fields, "prompt").as_deref(),
        Some("React, Tauri. 앞 조각")
    );
    assert_eq!(
        text_field(&fields, "response_format").as_deref(),
        Some("json")
    );
}

#[tokio::test]
async fn language_and_an_empty_prompt_are_left_out() {
    let server = MockServer::start().await;
    mount_text(&server, "x").await;
    provider(&server, None)
        .transcribe(request(&[], None, None), CancelToken::new())
        .await
        .unwrap();
    let received = only_request(&server).await;
    assert!(received.headers.get("authorization").is_none());
    let fields = fields(&received);
    let names: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
    assert!(!names.contains(&"language"), "{names:?}");
    assert!(!names.contains(&"prompt"), "{names:?}");
    assert!(
        names.contains(&"file") && names.contains(&"model"),
        "{names:?}"
    );
}

/// `vocabulary: false` 면 체인이 용어를 버린다(능력이 거짓). 문맥은 그대로 싣는다.
#[tokio::test]
async fn a_provider_without_vocabulary_sends_only_the_context() {
    let server = MockServer::start().await;
    mount_text(&server, "x").await;
    let no_vocab =
        OpenAiCompatibleStt::new("remote", &base(&server), "m", false, None, false).unwrap();
    assert!(!no_vocab.capabilities().vocabulary);
    let chain = SttChain::new(vec![ChainEntry::new(Arc::new(no_vocab), None)]);
    let outcome = chain
        .transcribe(
            &request(&["React", "Tauri"], Some("앞 조각"), None),
            None,
            &CancelToken::new(),
        )
        .await;
    match outcome.output {
        SttOutput::Provider { vocabulary, .. } => assert!(vocabulary.is_empty()),
        other => panic!("{other:?}"),
    }
    let fields = fields(&only_request(&server).await);
    assert_eq!(text_field(&fields, "prompt").as_deref(), Some("앞 조각"));
}

#[test]
fn capabilities_follow_the_address_and_the_vocabulary_setting() {
    let loopback = OpenAiCompatibleStt::new("r", "http://127.0.0.1:1/v1", "m", false, None, true)
        .unwrap()
        .capabilities();
    assert!(loopback.vocabulary && loopback.context_prompt);
    assert!(!loopback.audio_leaves_device);
    let named = OpenAiCompatibleStt::new("r", "http://localhost:1/v1", "m", false, None, true)
        .unwrap()
        .capabilities();
    assert!(!named.audio_leaves_device);
    let remote =
        OpenAiCompatibleStt::new("r", "http://100.64.0.10:8080/v1", "m", false, None, false)
            .unwrap()
            .capabilities();
    assert!(remote.audio_leaves_device);
    assert!(!remote.vocabulary);
}

#[test]
fn from_config_reads_the_remote_fields() {
    let mut config = SttProviderConfig::openai_compatible("http://127.0.0.1:1/v1", "m");
    config.vocabulary = Some(false);
    let stt = OpenAiCompatibleStt::from_config("remote", &config, None).unwrap();
    assert_eq!(stt.id(), "remote");
    assert!(!stt.capabilities().vocabulary);
    assert!(
        OpenAiCompatibleStt::from_config("local", &SttProviderConfig::transcribe_cpp(), None)
            .is_err()
    );
    let bad = SttProviderConfig::openai_compatible("ftp://x/v1", "m");
    assert!(OpenAiCompatibleStt::from_config("remote", &bad, None).is_err());
}

// --- 응답 -------------------------------------------------------------------------

#[tokio::test]
async fn an_empty_text_is_a_silent_chunk_not_an_error() {
    let server = MockServer::start().await;
    mount_text(&server, "").await;
    let result = provider(&server, None)
        .transcribe(request(&[], None, None), CancelToken::new())
        .await
        .unwrap();
    assert_eq!(result.text.expose(), "");
}

#[tokio::test]
async fn malformed_responses_are_invalid_output() {
    for body in [
        ResponseTemplate::new(200).set_body_json(json!({ "segments": [] })),
        ResponseTemplate::new(200).set_body_json(json!({ "text": 42 })),
        ResponseTemplate::new(200).set_body_json(json!(["text"])),
        ResponseTemplate::new(200).set_body_string("text: not json"),
        ResponseTemplate::new(200)
            .set_body_string(format!("{{\"text\":\"{}\"}}", "가".repeat(400_000))),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(body)
            .mount(&server)
            .await;
        let error = provider(&server, None)
            .transcribe(request(&[], None, None), CancelToken::new())
            .await
            .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidOutput, "{error:?}");
    }
}

// --- 오류 분류 ----------------------------------------------------------------------

#[tokio::test]
async fn http_errors_are_classified_without_reading_the_body() {
    for (status, kind) in [
        (401, ErrorKind::Auth),
        (403, ErrorKind::Auth),
        (404, ErrorKind::Unavailable),
        (413, ErrorKind::Unavailable),
        (429, ErrorKind::Unavailable),
        (500, ErrorKind::Unavailable),
        (503, ErrorKind::Unavailable),
    ] {
        let server = MockServer::start().await;
        mount_status(&server, status).await;
        let error = provider(&server, key())
            .transcribe(request(&[], Some(USER_CANARY), None), CancelToken::new())
            .await
            .unwrap_err();
        assert_eq!(error.kind(), kind, "{status}");
        assert!(error.to_string().contains(&status.to_string()), "{error}");
        assert_error_clean(&error);
    }
}

/// 302·303 은 따라가면 GET 으로 바꿔 다른 주소로 간다. 307·308 은 multipart 본문을 다시 보낼 수 없어 reqwest 가
/// 기본 정책에서도 따라가지 않으므로 302 가 이 시험의 구분력이다.
#[tokio::test]
async fn does_not_follow_redirects() {
    for status in [302, 303, 307] {
        let server = MockServer::start().await;
        Mock::given(path("/v1/audio/transcriptions"))
            .respond_with(
                ResponseTemplate::new(status)
                    .insert_header("location", "/elsewhere/audio/transcriptions"),
            )
            .mount(&server)
            .await;
        Mock::given(path("/elsewhere/audio/transcriptions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "text": "followed" })))
            .mount(&server)
            .await;
        let error = provider(&server, key())
            .transcribe(request(&[], None, None), CancelToken::new())
            .await
            .unwrap_err();
        assert_eq!(error, ProviderError::unavailable(format!("http {status}")));
        assert_eq!(
            server.received_requests().await.unwrap().len(),
            1,
            "{status}"
        );
    }
}

#[tokio::test]
async fn connection_refused_is_unavailable() {
    let closed = closed_base_url().await;
    let stt = OpenAiCompatibleStt::new("remote", &closed, "m", false, None, true).unwrap();
    let error = stt
        .transcribe(request(&[], None, None), CancelToken::new())
        .await
        .unwrap_err();
    assert_eq!(error, ProviderError::unavailable("connect failed"));
}

/// 응답하지 않는 서버는 제공자가 기다리고, 체인의 칸 시간 제한이 `Timeout` 으로 끊는다(제공자에는 요청 전체의
/// 시간 제한이 없다).
#[tokio::test]
async fn an_unresponsive_server_times_out_in_the_chain() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "text": "late" }))
                .set_delay(SLOW),
        )
        .mount(&server)
        .await;
    let chain = SttChain::new(vec![ChainEntry::new(
        Arc::new(provider(&server, None)),
        Some(Duration::from_millis(200)),
    )]);
    let started = std::time::Instant::now();
    let outcome = chain
        .transcribe(&request(&[], None, None), None, &CancelToken::new())
        .await;
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(
        matches!(outcome.output, SttOutput::Failed { .. }),
        "{:?}",
        outcome.output
    );
    assert_eq!(outcome.attempts.len(), 1);
    assert_eq!(outcome.attempts[0].outcome.as_str(), "timeout");
}

// --- 키 -----------------------------------------------------------------------------

#[tokio::test]
async fn a_key_reference_without_a_key_sends_nothing() {
    let server = MockServer::start().await;
    mount_text(&server, "x").await;
    let stt = OpenAiCompatibleStt::new("remote", &base(&server), "m", true, None, true).unwrap();
    let error = stt
        .transcribe(request(&[], None, None), CancelToken::new())
        .await
        .unwrap_err();
    assert_eq!(error, ProviderError::auth("missing api key"));
    assert!(server.received_requests().await.unwrap().is_empty());
}

// --- 덤프 지우기와 실은 용어 ------------------------------------------------------------

#[tokio::test]
async fn the_echoed_vocabulary_is_removed_from_the_text() {
    let server = MockServer::start().await;
    mount_text(&server, "React, useEffect, Tauri, 배포 고쳐 줘").await;
    let result = provider(&server, None)
        .transcribe(
            request(&["React", "useEffect", "Tauri"], None, None),
            CancelToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(result.text.expose(), "배포 고쳐 줘");
    assert!(result.vocabulary_echo_removed);

    // 두 개만 실었으면 지우지 않는다.
    let server = MockServer::start().await;
    mount_text(&server, "React, Tauri 배포").await;
    let result = provider(&server, None)
        .transcribe(request(&["React", "Tauri"], None, None), CancelToken::new())
        .await
        .unwrap();
    assert_eq!(result.text.expose(), "React, Tauri 배포");
    assert!(!result.vocabulary_echo_removed);
}

#[test]
fn vocabulary_sent_reports_how_many_terms_fit() {
    let stt =
        OpenAiCompatibleStt::new("r", "http://127.0.0.1:1/v1", "m", false, None, true).unwrap();
    let few = request(&["React", "Tauri"], None, None);
    assert_eq!(stt.vocabulary_sent(&few), None);
    let long: Vec<String> = (0..30).map(|i| format!("term{i:05}")).collect();
    let mut many = request(&[], None, None);
    many.vocabulary = long;
    assert_eq!(stt.vocabulary_sent(&many), Some(9));
}

// --- 연결 확인 ------------------------------------------------------------------------

fn check_config(server_base: &str, with_key: bool) -> SttProviderConfig {
    let mut config = SttProviderConfig::openai_compatible(server_base, "whisper-large-v3-turbo");
    if with_key {
        config.api_key = Some(SecretRef::Keychain("remote-stt".into()));
    }
    config
}

#[tokio::test]
async fn connection_check_sends_one_second_of_silence_without_a_prompt() {
    let server = MockServer::start().await;
    mount_text(&server, "(silence)").await;
    let result = check_connection(&check_config(&base(&server), true), Some("ko"), key()).await;
    assert!(matches!(result, SttCheck::Connected(_)), "{result:?}");
    let received = only_request(&server).await;
    let fields = fields(&received);
    let wav = &field(&fields, "file").unwrap().body;
    assert_eq!(wav.len(), 44 + 16_000 * 2, "1초");
    assert!(wav[44..].iter().all(|&b| b == 0), "무음");
    assert!(field(&fields, "prompt").is_none());
    assert_eq!(text_field(&fields, "language").as_deref(), Some("ko"));
    assert_eq!(
        received.headers.get("authorization").unwrap(),
        &format!("Bearer {KEY_CANARY}")
    );
}

#[tokio::test]
async fn connection_check_results_are_classified() {
    for (status, expected) in [
        (401, SttCheck::AuthFailed(401)),
        (403, SttCheck::AuthFailed(403)),
        (404, SttCheck::NotFound),
        (500, SttCheck::ServerError(500)),
        (302, SttCheck::ServerError(302)),
    ] {
        let server = MockServer::start().await;
        mount_status(&server, status).await;
        let result = check_connection(&check_config(&base(&server), false), None, None).await;
        assert_eq!(result, expected, "{status}");
    }

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "segments": [] })))
        .mount(&server)
        .await;
    let result = check_connection(&check_config(&base(&server), false), None, None).await;
    assert_eq!(result, SttCheck::MalformedResponse);

    let closed = closed_base_url().await;
    let result = check_connection(&check_config(&closed, false), None, None).await;
    assert_eq!(result, SttCheck::ConnectFailed);

    let server = MockServer::start().await;
    mount_text(&server, "x").await;
    let result = check_connection(&check_config(&base(&server), true), None, None).await;
    assert_eq!(result, SttCheck::MissingKey);
    assert!(server.received_requests().await.unwrap().is_empty());

    let result = check_connection(&check_config("not a url", false), None, None).await;
    assert_eq!(result, SttCheck::InvalidAddress);
}
