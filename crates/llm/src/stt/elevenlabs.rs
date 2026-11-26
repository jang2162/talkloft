//! 클라우드 STT: ElevenLabs Scribe (`POST {base_url}/speech-to-text`, multipart). D-73, providers.md 「클라우드 STT 제공자」.

use std::fmt;
use std::time::Instant;

use reqwest::multipart::{Form, Part};
use reqwest::{Client, Url};
use secrecy::SecretString;
use talkloft_config::config_file::{SttProviderConfig, SttProviderType};
use talkloft_core::{
    CancelToken, ProviderError, Sensitive, SttCapabilities, SttProvider, SttRequest, SttResult,
    async_trait,
};

use super::terms::{ELEVENLABS_TERMS, take_keyterms};
use super::wav::encode_pcm16;
use super::{CONNECT_TIMEOUT, SendError};
use crate::BuildError;
use crate::http::{self, CallError, KeyHeader};

/// `base_url` 을 생략하면 쓰는 주소.
pub const ELEVENLABS_BASE_URL: &str = "https://api.elevenlabs.io/v1";
/// `model` 을 생략하면 쓰는 모델.
pub const ELEVENLABS_MODEL: &str = "scribe_v2";
/// 키 헤더 이름.
const KEY_HEADER: &str = "xi-api-key";
/// 머리 없는 16비트 16 kHz 모노 PCM(문서: 지연이 낮다).
const FILE_FORMAT: &str = "pcm_s16le_16";

/// ElevenLabs 의 동기 REST 전사 제공자(`type: elevenlabs`).
pub struct ElevenLabsStt {
    id: String,
    model: String,
    endpoint: Url,
    api_key: Option<SecretString>,
    /// 요청의 언어 대신 보낼 값(제공자의 `language`).
    language: Option<String>,
    sends_vocabulary: bool,
    /// 무보존 모드(`enable_logging=false`, 기업 요금제만, D-73 사용자 결정 2).
    zero_retention: bool,
    audio_leaves_device: bool,
    client: Client,
}

impl ElevenLabsStt {
    /// `base_url` 은 버전 경로까지 포함한 주소다. `api_key` 가 `None` 이면(키를 얻지 못함) 보내지 않고 `Auth` 다.
    pub fn new(
        id: impl Into<String>,
        base_url: &str,
        model: impl Into<String>,
        api_key: Option<SecretString>,
        language: Option<String>,
        sends_vocabulary: bool,
        zero_retention: bool,
    ) -> Result<Self, BuildError> {
        let base = http::base_url(base_url)?;
        let loopback = http::is_loopback(&base);
        let mut endpoint = http::endpoint(&base, "speech-to-text")?;
        if zero_retention {
            endpoint
                .query_pairs_mut()
                .append_pair("enable_logging", "false");
        }
        Ok(Self {
            id: id.into(),
            model: model.into(),
            endpoint,
            api_key,
            language,
            sends_vocabulary,
            zero_retention,
            audio_leaves_device: !loopback,
            client: http::client_with_connect_timeout(loopback, CONNECT_TIMEOUT)?,
        })
    }

    /// `stt.providers.<id>` 하나에서 만든다. 주소·모델을 생략했으면 ElevenLabs 의 기본값이다.
    pub fn from_config(
        id: &str,
        config: &SttProviderConfig,
        api_key: Option<SecretString>,
    ) -> Result<Self, BuildError> {
        if config.kind != SttProviderType::Elevenlabs {
            return Err(BuildError::WrongType);
        }
        Self::new(
            id,
            config.base_url.as_deref().unwrap_or(ELEVENLABS_BASE_URL),
            config.model.as_deref().unwrap_or(ELEVENLABS_MODEL),
            api_key,
            config.language.clone(),
            config.sends_vocabulary(),
            config.zero_retention(),
        )
    }

    /// 요청 한 건을 보내고 응답의 `text` 를 받는다. 키가 없으면 보내지 않는다.
    pub(super) async fn send(
        &self,
        pcm: &[f32],
        language: Option<&str>,
        terms: &[String],
        cancel: &CancelToken,
    ) -> Result<String, SendError> {
        let Some(key) = &self.api_key else {
            return Err(SendError::MissingKey);
        };
        let file = Part::bytes(encode_pcm16(pcm))
            .file_name("audio.pcm")
            .mime_str("application/octet-stream")
            .map_err(|_| SendError::Call(CallError::Request))?;
        let mut form = Form::new()
            .text("model_id", self.model.clone())
            .part("file", file)
            .text("file_format", FILE_FORMAT);
        // 자동 감지(`null`)면 칸을 싣지 않는다(D-73 「언어」).
        if let Some(language) = self.language.as_deref().or(language) {
            form = form.text("language_code", language.to_owned());
        }
        for term in terms {
            form = form.text("keyterms", term.clone());
        }
        let request = self.client.post(self.endpoint.clone()).multipart(form);
        let request = http::with_key(request, KeyHeader::Named(KEY_HEADER), key)
            .map_err(SendError::Provider)?;
        // 구조체로 받으면 serde 가 배열도 받아 버린다. 객체만 받는다.
        let response: serde_json::Map<String, serde_json::Value> =
            http::send_json_detailed(request, cancel)
                .await
                .map_err(SendError::Call)?;
        match response.get("text") {
            Some(serde_json::Value::String(text)) => Ok(text.clone()),
            _ => Err(SendError::Call(CallError::Malformed)),
        }
    }
}

// 주소·언어 덮어쓰기 값은 찍지 않는다(주소에 userinfo 가 있을 수 있다, logging.md).
impl fmt::Debug for ElevenLabsStt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ElevenLabsStt")
            .field("id", &self.id)
            .field("model", &self.model)
            .field("has_api_key", &self.api_key.is_some())
            .field("sends_vocabulary", &self.sends_vocabulary)
            .field("zero_retention", &self.zero_retention)
            .field("audio_leaves_device", &self.audio_leaves_device)
            .finish_non_exhaustive()
    }
}

#[async_trait]
impl SttProvider for ElevenLabsStt {
    fn id(&self) -> &str {
        &self.id
    }

    fn capabilities(&self) -> SttCapabilities {
        SttCapabilities {
            vocabulary: self.sends_vocabulary,
            // 앞 조각 문맥을 받는 칸이 없다. 체인이 버린다(D-73).
            context_prompt: false,
            audio_leaves_device: self.audio_leaves_device,
        }
    }

    fn vocabulary_sent(&self, req: &SttRequest) -> Option<usize> {
        take_keyterms(&req.vocabulary, &ELEVENLABS_TERMS).vocabulary_sent
    }

    async fn transcribe(
        &self,
        req: SttRequest,
        cancel: CancelToken,
    ) -> Result<SttResult, ProviderError> {
        let started = Instant::now();
        let terms = take_keyterms(&req.vocabulary, &ELEVENLABS_TERMS);
        let text = self
            .send(&req.pcm, req.language.as_deref(), &terms.terms, &cancel)
            .await
            .map_err(SendError::into_provider_error)?;
        Ok(SttResult {
            text: Sensitive::new(text),
            language: req.language,
            elapsed: started.elapsed(),
            model: self.model.clone(),
            revision: None,
            quant: None,
            sha256_prefix: None,
            device: None,
            // 용어가 앞 문장 자리에 들어가지 않아 덤프 지우기를 하지 않는다(D-73).
            vocabulary_echo_removed: false,
        })
    }
}
