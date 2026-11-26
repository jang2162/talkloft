//! 클라우드 STT: Deepgram Nova-3 (`POST {base_url}/listen`, 본문 = WAV). D-73, providers.md 「클라우드 STT 제공자」.

use std::fmt;
use std::time::Instant;

use reqwest::{Client, Url};
use secrecy::SecretString;
use talkloft_config::config_file::{SttProviderConfig, SttProviderType};
use talkloft_core::{
    CancelToken, ProviderError, Sensitive, SttCapabilities, SttProvider, SttRequest, SttResult,
    async_trait,
};

use super::terms::{DEEPGRAM_TERMS, take_keyterms};
use super::wav::encode_wav;
use super::{CONNECT_TIMEOUT, SendError};
use crate::BuildError;
use crate::http::{self, CallError, KeyHeader};

/// `base_url` 을 생략하면 쓰는 주소.
pub const DEEPGRAM_BASE_URL: &str = "https://api.deepgram.com/v1";
/// `model` 을 생략하면 쓰는 모델.
pub const DEEPGRAM_MODEL: &str = "nova-3";

/// Deepgram 의 동기 REST 전사 제공자(`type: deepgram`).
pub struct DeepgramStt {
    id: String,
    model: String,
    endpoint: Url,
    api_key: Option<SecretString>,
    /// 요청의 언어 대신 보낼 값(제공자의 `language`).
    language: Option<String>,
    sends_vocabulary: bool,
    audio_leaves_device: bool,
    client: Client,
}

impl DeepgramStt {
    /// `base_url` 은 버전 경로까지 포함한 주소다. `api_key` 는 설정의 키 참조(필수)를 runtime 이 해석한 값이고, 얻지
    /// 못했으면 `None` 이다 — 그러면 보내지 않고 `Auth` 다.
    pub fn new(
        id: impl Into<String>,
        base_url: &str,
        model: impl Into<String>,
        api_key: Option<SecretString>,
        language: Option<String>,
        sends_vocabulary: bool,
    ) -> Result<Self, BuildError> {
        let base = http::base_url(base_url)?;
        let loopback = http::is_loopback(&base);
        Ok(Self {
            id: id.into(),
            model: model.into(),
            endpoint: http::endpoint(&base, "listen")?,
            api_key,
            language,
            sends_vocabulary,
            audio_leaves_device: !loopback,
            client: http::client_with_connect_timeout(loopback, CONNECT_TIMEOUT)?,
        })
    }

    /// `stt.providers.<id>` 하나에서 만든다. 주소·모델을 생략했으면 Deepgram 의 기본값이다.
    pub fn from_config(
        id: &str,
        config: &SttProviderConfig,
        api_key: Option<SecretString>,
    ) -> Result<Self, BuildError> {
        if config.kind != SttProviderType::Deepgram {
            return Err(BuildError::WrongType);
        }
        Self::new(
            id,
            config.base_url.as_deref().unwrap_or(DEEPGRAM_BASE_URL),
            config.model.as_deref().unwrap_or(DEEPGRAM_MODEL),
            api_key,
            config.language.clone(),
            config.sends_vocabulary(),
        )
    }

    /// 요청 한 건의 주소: 고정 값, 모델, 언어(없으면 자동 감지), 용어마다 `keyterm` 하나(퍼센트 인코딩).
    fn url(&self, language: Option<&str>, terms: &[String]) -> Url {
        let mut url = self.endpoint.clone();
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("model", &self.model);
            match self.language.as_deref().or(language) {
                Some(language) => query.append_pair("language", language),
                None => query.append_pair("detect_language", "true"),
            };
            // `smart_format` 은 숫자·문장 부호를 정리해 Whisper 출력과 비슷하게 만든다(D-73, 작업 G 가 다시 본다).
            // `mip_opt_out` 은 학습 제외 — 종량제는 값이 같아 늘 보낸다(D-73 사용자 결정 2).
            query.append_pair("smart_format", "true");
            query.append_pair("punctuate", "true");
            query.append_pair("mip_opt_out", "true");
            for term in terms {
                query.append_pair("keyterm", term);
            }
        }
        url
    }

    /// 요청 한 건을 보내고 응답의 글을 받는다. 키가 없으면 보내지 않는다.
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
        let request = self.client.post(self.url(language, terms));
        let request =
            http::with_key(request, KeyHeader::Token, key).map_err(SendError::Provider)?;
        let request = http::with_bytes_body(request, encode_wav(pcm), "audio/wav");
        let response: serde_json::Map<String, serde_json::Value> =
            http::send_json_detailed(request, cancel)
                .await
                .map_err(SendError::Call)?;
        response
            .get("results")
            .and_then(|r| r.get("channels"))
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("alternatives"))
            .and_then(|a| a.get(0))
            .and_then(|a| a.get("transcript"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .ok_or(SendError::Call(CallError::Malformed))
    }
}

// 주소·언어 덮어쓰기 값은 찍지 않는다(주소에 userinfo 가 있을 수 있다, logging.md).
impl fmt::Debug for DeepgramStt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeepgramStt")
            .field("id", &self.id)
            .field("model", &self.model)
            .field("has_api_key", &self.api_key.is_some())
            .field("sends_vocabulary", &self.sends_vocabulary)
            .field("audio_leaves_device", &self.audio_leaves_device)
            .finish_non_exhaustive()
    }
}

#[async_trait]
impl SttProvider for DeepgramStt {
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
        take_keyterms(&req.vocabulary, &DEEPGRAM_TERMS).vocabulary_sent
    }

    async fn transcribe(
        &self,
        req: SttRequest,
        cancel: CancelToken,
    ) -> Result<SttResult, ProviderError> {
        let started = Instant::now();
        let terms = take_keyterms(&req.vocabulary, &DEEPGRAM_TERMS);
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
