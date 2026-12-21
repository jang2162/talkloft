//! 원격 STT 연결 확인(D-73 「STT 라우팅·폴백을 공통 코어로」의 「원격 연결 확인」, config.md 「설정 화면: 음성 인식(STT)
//! 방식」). 데스크톱 설정 화면과 Android 화면이 같은 요청을 만든다.
//!
//! 누를 때만 부른다(규칙 11). 저장된 주소·모델·언어·키로 1초짜리 무음을 그 종류의 전사 요청 하나로 보낸다
//! ([`talkloft_llm::check_connection`]). 용어·문맥은 싣지 않는다. 로그에는 분류와 상태 코드만 남긴다 — 주소·키는 싣지
//! 않는다(규칙 3).

use std::fmt;

use crate::secrets::stt_destination;
use talkloft_config::ConfigSet;
use talkloft_config::config_file::SttProviderConfig;
use talkloft_llm::{SecretString, SttCheck};

use crate::Secrets;
use crate::assembly::is_relay_token;

/// 확인할 원격 제공자: `remote`(프로필 `stt.remote` 가 가리키는 것 등), 없으면 기기 `stt.remote`. 원격 종류
/// (`openai_compatible`·`deepgram`·`elevenlabs`)가 아니거나 없으면 `None` 이다.
pub fn stt_check_target<'a>(
    set: &'a ConfigSet,
    remote: Option<&'a str>,
) -> Option<(&'a str, &'a SttProviderConfig)> {
    let stt = &set.config.stt;
    let id = remote.or(stt.remote.as_deref())?;
    let provider = stt.providers.get(id).filter(|p| p.kind.is_remote())?;
    Some((id, provider))
}

/// 보낼 준비가 된 연결 확인 하나. 키는 이미 읽었다.
pub struct SttCheckRequest {
    provider: SttProviderConfig,
    language: Option<String>,
    key: Option<SecretString>,
    /// 키 참조가 릴레이 토큰이다(게이트웨이). 발화 때의 제공자처럼 사설망 `http` 에서 프록시를 쓰지 않는다(D-97).
    relay_token: bool,
    /// 키를 주지 않은 까닭이 「키 없음」이 아니다(D-93·D-94). 보내지 않는다.
    refused: Option<SttKeyRefused>,
}

/// 제공자의 키를 쓸 수 없어 확인 요청을 보내지 않았다. 값은 [`SecretError::screen_code`] 다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SttKeyRefused(pub &'static str);

/// 연결 확인의 결과.
pub type SttCheckResult = Result<SttCheck, SttKeyRefused>;

// 주소(userinfo)·키를 찍지 않는다.
impl fmt::Debug for SttCheckRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SttCheckRequest")
            .field("kind", &self.provider.kind)
            .field("language", &self.language)
            .field("relay_token", &self.relay_token)
            .field("key", &self.key.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

impl SttCheckRequest {
    /// [`stt_check_target`] 의 제공자와 저장된 `stt.language`(주 언어 팩의 것까지 푼 값, D-76)로 만든다. `key` 는 부르는
    /// 쪽이 그 제공자의 키 참조를 해석한 값이다(참조가 없거나 읽지 못했으면 `None` — 참조가 있으면 「키가 없음」이 된다).
    pub fn new(set: &ConfigSet, remote: Option<&str>, key: Option<SecretString>) -> Option<Self> {
        let (_, provider) = stt_check_target(set, remote)?;
        let language = set.stt_language(None, &set.resolve_language(None).layer);
        Some(Self {
            relay_token: is_relay_token(provider.api_key.as_ref()),
            provider: provider.clone(),
            language,
            key,
            refused: None,
        })
    }

    /// [`SttCheckRequest::new`] 와 같되 그 제공자의 키 참조만 `secrets` 로 읽는다(블로킹 — 보안 저장소를 읽는다).
    /// 구성을 만들지 않으므로 다른 제공자의 키를 읽지 않는다.
    pub fn resolving(set: &ConfigSet, secrets: &Secrets, remote: Option<&str>) -> Option<Self> {
        let (_, provider) = stt_check_target(set, remote)?;
        let key = provider
            .api_key
            .as_ref()
            .map(|reference| secrets.resolve(reference, stt_destination(provider)));
        let refused = match &key {
            Some(Err(error)) => error.screen_code().map(SttKeyRefused),
            _ => None,
        };
        let mut request = Self::new(set, remote, key.and_then(Result::ok))?;
        request.refused = refused;
        Some(request)
    }

    /// 요청을 보낸다. 로그에는 분류와 상태 코드만 남긴다.
    pub async fn send(self) -> SttCheckResult {
        if let Some(refused) = self.refused {
            return Err(refused);
        }
        let check = talkloft_llm::check_connection_with_relay_token(
            &self.provider,
            self.language.as_deref(),
            self.key,
            self.relay_token,
        )
        .await;
        tracing::info!(
            outcome = stt_check_code(&check),
            status = stt_check_status(&check),
            "remote stt connection checked"
        );
        Ok(check)
    }
}

/// 결과의 분류 이름. 화면(D-70 문구 고르기)·로그가 쓴다. 저장소를 저장하지 않았으면(`stt_check_target` 이 `None`)
/// 부르는 쪽이 `not_configured` 를 쓴다.
pub fn stt_check_code(check: &SttCheck) -> &'static str {
    match check {
        SttCheck::Connected(_) => "connected",
        SttCheck::AuthFailed(_) => "auth_failed",
        SttCheck::NotFound => "not_found",
        SttCheck::ServerError(_) => "server_error",
        SttCheck::ConnectFailed => "connect_failed",
        SttCheck::TimedOut => "timed_out",
        SttCheck::MalformedResponse => "malformed_response",
        SttCheck::MissingKey => "missing_key",
        SttCheck::InvalidAddress => "invalid_address",
    }
}

/// 결과의 상태 코드(있을 때).
pub fn stt_check_status(check: &SttCheck) -> Option<u16> {
    match check {
        SttCheck::AuthFailed(status) | SttCheck::ServerError(status) => Some(*status),
        SttCheck::NotFound => Some(404),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use talkloft_config::{FileKind, Platform, Sources};
    use wiremock::matchers::{header, method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::secrets::{MemorySecretStore, SecretStore};

    fn set(stt_head: &str, base_url: &str) -> ConfigSet {
        let config = format!(
            "version: 1\nstt:\n{stt_head}  providers:\n    local: {{ type: transcribe_cpp, model: qwen3-asr-1.7b }}\n    home: {{ type: openai_compatible, base_url: '{base_url}', model: whisper-large-v3-turbo }}\n    keyed: {{ type: openai_compatible, base_url: '{base_url}', model: whisper-large-v3-turbo, api_key: 'keychain:keyed' }}\nllm:\n  chain: []\n"
        );
        ConfigSet::from_sources(
            &Sources::new("/cfg")
                .with(FileKind::Config, config)
                .with(FileKind::Profiles, "version: 1\n")
                .with(FileKind::Dictionary, "version: 1\n"),
            Platform::MacOs,
        )
        .expect("시험 설정이 검증을 지난다")
        .value
    }

    #[test]
    fn the_target_is_the_named_remote_then_the_device_remote() {
        let s = set("  remote: home\n", "http://127.0.0.1:9/v1");
        assert_eq!(stt_check_target(&s, None).map(|t| t.0), Some("home"));
        // 프로필만 가리키는 원격도 확인할 수 있다(D-73 작업 C 「남은 것」).
        assert_eq!(
            stt_check_target(&s, Some("keyed")).map(|t| t.0),
            Some("keyed")
        );
        // 이 기기 모델·없는 ID 는 원격이 아니다.
        assert!(stt_check_target(&s, Some("local")).is_none());
        assert!(stt_check_target(&s, Some("nope")).is_none());
        let s = set("", "http://127.0.0.1:9/v1");
        assert!(stt_check_target(&s, None).is_none());
        assert!(SttCheckRequest::new(&s, None, None).is_none());
    }

    /// 그 제공자의 키만 읽는다. 읽은 키는 `Authorization` 으로 실린다.
    #[tokio::test]
    async fn the_request_reads_only_the_target_key_and_sends_it() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/audio/transcriptions"))
            .and(header("authorization", "Bearer sk-check"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"text": ""})))
            .expect(1)
            .mount(&server)
            .await;
        let s = set("  remote: home\n", &format!("{}/v1", server.uri()));
        let store = Arc::new(MemorySecretStore::new());
        store
            .set("keyed", &SecretString::from("sk-check".to_owned()))
            .unwrap();
        let secrets = Secrets::new(Arc::clone(&store) as Arc<dyn SecretStore>, |_| None);

        let request = SttCheckRequest::resolving(&s, &secrets, Some("keyed")).unwrap();
        assert!(matches!(request.send().await, Ok(SttCheck::Connected(_))));

        // 키 참조가 있는데 키가 없으면 보내지 않고 「키가 없음」이다.
        let empty = Secrets::new(Arc::new(MemorySecretStore::new()), |_| None);
        let request = SttCheckRequest::resolving(&s, &empty, Some("keyed")).unwrap();
        assert_eq!(request.send().await, Ok(SttCheck::MissingKey));
    }

    /// 저장된 `stt.language` 가 요청에 실린다(E 리뷰 이월). 언어를 버리면 Deepgram 은 `detect_language=true` 로 가서
    /// 가짜 서버가 받지 않는다.
    #[tokio::test]
    async fn the_request_carries_the_saved_language() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/listen"))
            .and(query_param("language", "ko"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "results": { "channels": [ { "alternatives": [ { "transcript": "" } ] } ] }
            })))
            .expect(1)
            .mount(&server)
            .await;
        let config = format!(
            "version: 1\nstt:\n  language: ko\n  remote: dg\n  providers:\n    local: {{ type: transcribe_cpp, model: qwen3-asr-1.7b }}\n    dg: {{ type: deepgram, base_url: '{}/v1', api_key: 'keychain:dg' }}\nllm:\n  chain: []\n",
            server.uri()
        );
        let s = ConfigSet::from_sources(
            &Sources::new("/cfg")
                .with(FileKind::Config, config)
                .with(FileKind::Profiles, "version: 1\n")
                .with(FileKind::Dictionary, "version: 1\n"),
            Platform::MacOs,
        )
        .expect("시험 설정이 검증을 지난다")
        .value;
        let key = Some(SecretString::from("dg-key".to_owned()));
        let request = SttCheckRequest::new(&s, None, key).unwrap();
        assert!(
            matches!(request.send().await, Ok(SttCheck::Connected(_))),
            "언어 ko 가 실려야 가짜 서버가 받는다"
        );
    }

    #[test]
    fn codes_and_statuses() {
        assert_eq!(stt_check_code(&SttCheck::AuthFailed(401)), "auth_failed");
        assert_eq!(stt_check_status(&SttCheck::AuthFailed(403)), Some(403));
        assert_eq!(stt_check_status(&SttCheck::NotFound), Some(404));
        assert_eq!(stt_check_status(&SttCheck::TimedOut), None);
    }
}
