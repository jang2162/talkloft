//! 원격 STT: OpenAI 전사 API 형식 (`POST {base_url}/audio/transcriptions`, multipart). D-55,
//! providers.md 「원격 STT 제공자」.
//!
//! OpenAI, whisper.cpp `whisper-server`, faster-whisper 기반 서버에 조각마다 요청 하나를 보낸다. HTTP 클라이언트와
//! 오류 분류는 LLM 제공자와 같다(`http`). 조각 오디오는 메모리에서 WAV 로 만들고 디스크에 쓰지 않는다(규칙 4).
//! 로그를 남기지 않는다 — 체인이 칸마다 제공자 ID·분류·걸린 시간을 남긴다. 주소·`prompt`·응답 텍스트는 어디에도
//! 싣지 않는다(D-24).

use std::fmt;
use std::time::{Duration, Instant};

use reqwest::header::AUTHORIZATION;
use reqwest::multipart::{Form, Part};
use reqwest::{Client, Url};
use secrecy::SecretString;
use talkloft_config::config_file::{SttProviderConfig, SttProviderType};
use talkloft_core::{
    CancelToken, ProviderError, Sensitive, SttCapabilities, SttProvider, SttRequest, SttResult,
    async_trait,
};

use crate::BuildError;
use crate::http::{self, CallError};

/// 연결 시간 제한(D-55, 판단값). 꺼진 사설망 상대에게 연결이 응답 없이 걸려도 칸의 시간 제한 전체를 기다리지 않는다.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// `prompt` 의 용어 부분 상한(글자 수, D-55 판단값). 앞에서부터 통째로 싣는다.
pub const VOCAB_PROMPT_CHARS: usize = 100;
/// `prompt` 의 문맥 부분 상한(글자 수, D-55 판단값). 앞 조각 텍스트의 끝을 싣는다.
pub const CONTEXT_PROMPT_CHARS: usize = 120;
/// 용어 부분의 구분자. 결과 텍스트 맨 앞의 덤프를 알아보는 꼴도 이것이다(D-43 의 기준, 구분자만 다르다).
const VOCAB_SEPARATOR: &str = ", ";
/// 용어 부분과 문맥 부분 사이.
const PART_SEPARATOR: &str = ". ";
/// 덤프를 지우는 최소 용어 수(D-43 과 같은 판단값, 빈 용어는 세지 않는다).
const MIN_ECHO_TERMS: usize = 3;
/// 덤프 바로 뒤에 와도 덤프로 보는 문장 부호(D-43 과 같다).
const ECHO_TRAILING_PUNCTUATION: [char; 6] = ['.', ',', '!', '?', '。', '、'];
/// 16 kHz 모노(providers.md 「STT 제공자」 `SttRequest::pcm`).
const SAMPLE_RATE: u32 = 16_000;

/// OpenAI 전사 API 형식의 원격 STT 제공자.
pub struct OpenAiCompatibleStt {
    id: String,
    model: String,
    endpoint: Url,
    /// 설정에 `api_key` 참조가 있는가. 있는데 키를 얻지 못했으면 보내지 않고 `Auth` 다.
    key_required: bool,
    api_key: Option<SecretString>,
    sends_vocabulary: bool,
    audio_leaves_device: bool,
    client: Client,
}

impl OpenAiCompatibleStt {
    /// `base_url` 은 버전 경로까지 포함한 주소다(`http://100.64.0.10:8080/v1`). `key_required` 는 설정에 키 참조가
    /// 있는가, `api_key` 는 그 참조를 runtime 이 해석한 값이다.
    pub fn new(
        id: impl Into<String>,
        base_url: &str,
        model: impl Into<String>,
        key_required: bool,
        api_key: Option<SecretString>,
        sends_vocabulary: bool,
    ) -> Result<Self, BuildError> {
        let base = http::base_url(base_url)?;
        let loopback = http::is_loopback(&base);
        Ok(Self {
            id: id.into(),
            model: model.into(),
            endpoint: http::endpoint(&base, "audio/transcriptions")?,
            key_required,
            api_key,
            sends_vocabulary,
            audio_leaves_device: !loopback,
            client: http::client_with_connect_timeout(loopback, CONNECT_TIMEOUT)?,
        })
    }

    /// `stt.providers.<id>` 하나에서 만든다. `api_key` 는 runtime 이 `SecretRef` 를 해석한 값이다.
    pub fn from_config(
        id: &str,
        config: &SttProviderConfig,
        api_key: Option<SecretString>,
    ) -> Result<Self, BuildError> {
        if config.kind != SttProviderType::OpenaiCompatible {
            return Err(BuildError::WrongType);
        }
        let base_url = config
            .base_url
            .as_deref()
            .ok_or(BuildError::MissingBaseUrl)?;
        Self::new(
            id,
            base_url,
            config.model.clone().unwrap_or_default(),
            config.api_key.is_some(),
            api_key,
            config.sends_vocabulary(),
        )
    }

    /// 요청 한 건을 보내고 응답의 `text` 를 받는다. 키 참조가 있는데 키가 없으면 보내지 않는다.
    async fn send(
        &self,
        pcm: &[f32],
        language: Option<&str>,
        prompt: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<String, SendError> {
        if self.key_required && self.api_key.is_none() {
            return Err(SendError::MissingKey);
        }
        let file = Part::bytes(encode_wav(pcm))
            .file_name("audio.wav")
            .mime_str("audio/wav")
            .map_err(|_| SendError::Call(CallError::Request))?;
        let mut form = Form::new()
            .part("file", file)
            .text("model", self.model.clone())
            .text("response_format", "json");
        if let Some(language) = language {
            form = form.text("language", language.to_owned());
        }
        if let Some(prompt) = prompt {
            form = form.text("prompt", prompt.to_owned());
        }
        let mut request = self.client.post(self.endpoint.clone()).multipart(form);
        if let Some(key) = &self.api_key {
            let value = http::secret_header("Bearer ", key).map_err(SendError::Provider)?;
            request = request.header(AUTHORIZATION, value);
        }
        // 구조체로 받으면 serde 가 배열(`["…"]`)도 받아 버린다. 객체만 받는다.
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

// 주소는 찍지 않는다. `user:pass@` 나 키가 든 쿼리가 있을 수 있다(logging.md).
impl fmt::Debug for OpenAiCompatibleStt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenAiCompatibleStt")
            .field("id", &self.id)
            .field("model", &self.model)
            .field("has_api_key", &self.api_key.is_some())
            .field("sends_vocabulary", &self.sends_vocabulary)
            .field("audio_leaves_device", &self.audio_leaves_device)
            .finish_non_exhaustive()
    }
}

enum SendError {
    MissingKey,
    Call(CallError),
    Provider(ProviderError),
}

impl SendError {
    fn into_provider_error(self) -> ProviderError {
        match self {
            Self::MissingKey => ProviderError::auth(http::MISSING_API_KEY),
            Self::Call(error) => error.into_provider_error(),
            Self::Provider(error) => error,
        }
    }
}

#[async_trait]
impl SttProvider for OpenAiCompatibleStt {
    fn id(&self) -> &str {
        &self.id
    }

    fn capabilities(&self) -> SttCapabilities {
        SttCapabilities {
            vocabulary: self.sends_vocabulary,
            context_prompt: true,
            audio_leaves_device: self.audio_leaves_device,
        }
    }

    fn vocabulary_sent(&self, req: &SttRequest) -> Option<usize> {
        build_prompt(&req.vocabulary, None).vocabulary_sent
    }

    async fn transcribe(
        &self,
        req: SttRequest,
        cancel: CancelToken,
    ) -> Result<SttResult, ProviderError> {
        let started = Instant::now();
        let prompt = build_prompt(
            &req.vocabulary,
            req.context_prompt.as_ref().map(|p| p.expose().as_str()),
        );
        let text = self
            .send(
                &req.pcm,
                req.language.as_deref(),
                (!prompt.text.is_empty()).then_some(prompt.text.as_str()),
                &cancel,
            )
            .await
            .map_err(SendError::into_provider_error)?;
        let (text, vocabulary_echo_removed) = match strip_vocabulary_echo(&text, &prompt.terms) {
            Some(rest) => (rest.to_owned(), true),
            None => (text, false),
        };
        Ok(SttResult {
            text: Sensitive::new(text),
            language: req.language,
            elapsed: started.elapsed(),
            model: self.model.clone(),
            revision: None,
            quant: None,
            sha256_prefix: None,
            device: None,
            vocabulary_echo_removed,
        })
    }
}

// --- WAV ----------------------------------------------------------------------

/// 16 kHz 모노 f32 PCM 을 16비트 PCM WAV(헤더 44바이트 + 샘플)로 만든다. 샘플은 `[-1, 1]` 로 자른 뒤 32767 을 곱해
/// 반올림한다. 메모리에서만 만든다 — 결과는 요청 본문이고 파일이 아니다(규칙 4).
pub fn encode_wav(pcm: &[f32]) -> Vec<u8> {
    let data_len = u32::try_from(pcm.len() * 2).unwrap_or(u32::MAX);
    let mut out = Vec::with_capacity(44 + pcm.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&data_len.saturating_add(36).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // fmt 청크 길이
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // 모노
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // 바이트/초
    out.extend_from_slice(&2u16.to_le_bytes()); // 블록 정렬
    out.extend_from_slice(&16u16.to_le_bytes()); // 비트/샘플
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for &sample in pcm {
        // NaN 은 `as` 변환에서 0 이 된다.
        let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

// --- prompt -------------------------------------------------------------------

/// 조립한 `prompt` 와 그 안에 실은 용어.
#[derive(Debug, PartialEq, Eq)]
pub struct Prompt {
    /// 보낼 `prompt`. 비었으면 싣지 않는다.
    pub text: String,
    /// 용어 부분에 실은 용어(빈 용어 제외, 순서 그대로). 덤프 지우기가 이것을 본다.
    pub terms: Vec<String>,
    /// 요청의 용어 목록 중 앞에서부터 실은 칸 수(빈 용어 칸 포함). 다 실었으면 `None`.
    pub vocabulary_sent: Option<usize>,
}

/// D-55 `prompt` 조립: 용어 부분 + (둘 다 있으면 `". "`) + 문맥 부분. 머리말은 붙이지 않는다(D-39).
///
/// - 용어 부분: 빈 용어를 빼고 `", "` 로 잇되 [`VOCAB_PROMPT_CHARS`] 를 넘기지 않는 데까지 앞에서부터 통째로 싣는다.
///   넘치는 용어에서 멈춘다(뒤의 짧은 용어로 건너뛰지 않는다 — 앞이 우선순위가 높다).
/// - 문맥 부분: `context` 의 끝 [`CONTEXT_PROMPT_CHARS`] 자. 자른 자리가 낱말 가운데면 그 낱말을 뺀다. 남은 끝에
///   공백이 없으면 글자 경계에서 자른 그대로다.
///
/// 문맥을 뒤에 두는 까닭: 서버가 `prompt` 의 앞을 버리므로(Whisper 계열은 뒤쪽 224토큰 남짓만 쓴다) 넘쳐도 용어가
/// 먼저 빠지고, 소리 바로 앞에 앞 조각의 끝이 온다.
pub fn build_prompt(vocabulary: &[String], context: Option<&str>) -> Prompt {
    let mut terms = Vec::new();
    let mut vocab = String::new();
    let mut vocab_chars = 0;
    let mut vocabulary_sent = None;
    for (i, term) in vocabulary.iter().enumerate() {
        let term = term.trim();
        if term.is_empty() {
            continue;
        }
        let added = term.chars().count()
            + if terms.is_empty() {
                0
            } else {
                VOCAB_SEPARATOR.chars().count()
            };
        if vocab_chars + added > VOCAB_PROMPT_CHARS {
            vocabulary_sent = Some(i);
            break;
        }
        if !terms.is_empty() {
            vocab.push_str(VOCAB_SEPARATOR);
        }
        vocab.push_str(term);
        vocab_chars += added;
        terms.push(term.to_owned());
    }
    let context = context.map(context_tail).unwrap_or_default();
    let text = match (vocab.is_empty(), context.is_empty()) {
        (false, false) => format!("{vocab}{PART_SEPARATOR}{context}"),
        (false, true) => vocab,
        (true, _) => context.to_owned(),
    };
    Prompt {
        text,
        terms,
        vocabulary_sent,
    }
}

/// 문맥의 끝 [`CONTEXT_PROMPT_CHARS`] 자. 자른 자리가 낱말 가운데면 그 낱말을 빼고, 남은 끝에 공백이 없으면 글자
/// 경계에서 자른 그대로다.
fn context_tail(context: &str) -> &str {
    let context = context.trim();
    let count = context.chars().count();
    if count <= CONTEXT_PROMPT_CHARS {
        return context;
    }
    let (cut, _) = context
        .char_indices()
        .nth(count - CONTEXT_PROMPT_CHARS)
        .expect("count 보다 작은 위치다");
    let tail = &context[cut..];
    let before_is_word = context[..cut]
        .chars()
        .next_back()
        .is_some_and(|c| !c.is_whitespace());
    let starts_in_word = tail.chars().next().is_some_and(|c| !c.is_whitespace());
    if before_is_word
        && starts_in_word
        && let Some(space) = tail.find(char::is_whitespace)
    {
        return tail[space..].trim_start();
    }
    tail.trim_start()
}

/// 결과 텍스트가 이번 요청의 용어 부분을 그 꼴 그대로 맨 앞에 담으면 그 부분과 뒤따르는 공백·문장 부호를 지운
/// 나머지(빈 문자열일 수 있다). 지울 것이 없으면 `None`.
///
/// D-43 과 같은 기준이고 구분자만 `", "` 다: 실은 용어가 [`MIN_ECHO_TERMS`] 개 이상이어야 하고, 용어의 순서·철자·
/// 대소문자가 같아야 한다. 허용하는 변형은 앞 공백, 용어 안 낱말 사이 공백과 쉼표 뒤 공백의 개수·종류뿐이다. 덤프
/// 바로 뒤는 끝·공백·[`ECHO_TRAILING_PUNCTUATION`] 이어야 한다. 일부 용어만 나온 것, 다른 구분자로 이은 것, 텍스트
/// 가운데에 나온 것은 지우지 않는다.
pub fn strip_vocabulary_echo<'a>(text: &'a str, terms: &[String]) -> Option<&'a str> {
    if terms.len() < MIN_ECHO_TERMS {
        return None;
    }
    let mut rest = text.trim_start();
    for (i, term) in terms.iter().enumerate() {
        if i > 0 {
            rest = rest.strip_prefix(',')?;
            let spaced = rest.trim_start();
            if spaced.len() == rest.len() {
                return None;
            }
            rest = spaced;
        }
        for (j, word) in term.split_whitespace().enumerate() {
            if j > 0 {
                let spaced = rest.trim_start();
                if spaced.len() == rest.len() {
                    return None;
                }
                rest = spaced;
            }
            rest = rest.strip_prefix(word)?;
        }
    }
    let boundary = |c: char| c.is_whitespace() || ECHO_TRAILING_PUNCTUATION.contains(&c);
    match rest.chars().next() {
        Some(c) if !boundary(c) => None,
        _ => Some(rest.trim_start_matches(boundary)),
    }
}

// --- 연결 확인 ------------------------------------------------------------------

/// 연결 확인의 시간 제한(D-55, 판단값). 모델을 늦게 올리는 서버를 기다린다.
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(20);

/// 연결 확인 결과(config.md 「설정 화면: 음성 인식(STT) 방식」). 로그에는 분류와 상태 코드만 남긴다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SttCheck {
    /// 전사 요청이 성공했다. 걸린 시간.
    Connected(Duration),
    /// 401·403.
    AuthFailed(u16),
    /// 404. 주소에 `/v1` 까지 적었는지.
    NotFound,
    /// 그 밖의 상태 코드(3xx·4xx·5xx).
    ServerError(u16),
    /// 연결하지 못했다(거부, 연결 시간 제한, 이름 풀기 실패).
    ConnectFailed,
    /// [`CHECK_TIMEOUT`] 안에 응답이 없었다.
    TimedOut,
    /// 응답이 `text` 문자열을 담은 JSON 객체가 아니다(1 MiB 넘음 포함).
    MalformedResponse,
    /// 설정에 키 참조가 있는데 키를 얻지 못했다.
    MissingKey,
    /// 주소가 `http(s)` 주소가 아니다.
    InvalidAddress,
}

/// 저장된 원격 STT 설정으로 1초짜리 무음(16 kHz 0 샘플) WAV 를 전사 요청 하나로 보낸다(D-55). 누를 때만 부른다
/// (규칙 11). `prompt` 는 싣지 않고(받아쓴 내용·사전 용어가 나가지 않는다) 응답 텍스트는 버린다. `language` 는 저장된
/// `stt.language` 다.
pub async fn check_connection(
    config: &SttProviderConfig,
    language: Option<&str>,
    api_key: Option<SecretString>,
) -> SttCheck {
    let Ok(stt) = OpenAiCompatibleStt::from_config("check", config, api_key) else {
        return SttCheck::InvalidAddress;
    };
    let silence = vec![0.0f32; SAMPLE_RATE as usize];
    let started = Instant::now();
    let cancel = CancelToken::new();
    let call = stt.send(&silence, language, None, &cancel);
    match tokio::time::timeout(CHECK_TIMEOUT, call).await {
        Err(_) => SttCheck::TimedOut,
        Ok(Ok(_)) => SttCheck::Connected(started.elapsed()),
        // 헤더로 보낼 수 없는 키(`Provider`)는 보내지 못했다는 점에서 없는 키와 같다.
        Ok(Err(SendError::MissingKey | SendError::Provider(_))) => SttCheck::MissingKey,
        Ok(Err(SendError::Call(error))) => match error {
            CallError::Status(status) => match status.as_u16() {
                code @ (401 | 403) => SttCheck::AuthFailed(code),
                404 => SttCheck::NotFound,
                code => SttCheck::ServerError(code),
            },
            CallError::Connect | CallError::Request => SttCheck::ConnectFailed,
            CallError::Timeout | CallError::Cancelled => SttCheck::TimedOut,
            CallError::TooLarge | CallError::Malformed => SttCheck::MalformedResponse,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terms(list: &[&str]) -> Vec<String> {
        list.iter().map(|t| (*t).to_owned()).collect()
    }

    #[test]
    fn known_pcm_becomes_the_expected_wav_bytes() {
        let wav = encode_wav(&[0.0, 0.5, -1.0, 1.5]);
        assert_eq!(wav.len(), 44 + 8);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(wav[4..8].try_into().unwrap()), 36 + 8);
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(wav[16..20].try_into().unwrap()), 16);
        assert_eq!(u16::from_le_bytes(wav[20..22].try_into().unwrap()), 1); // PCM
        assert_eq!(u16::from_le_bytes(wav[22..24].try_into().unwrap()), 1); // 모노
        assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 16_000);
        assert_eq!(u32::from_le_bytes(wav[28..32].try_into().unwrap()), 32_000);
        assert_eq!(u16::from_le_bytes(wav[32..34].try_into().unwrap()), 2);
        assert_eq!(u16::from_le_bytes(wav[34..36].try_into().unwrap()), 16);
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()), 8);
        let samples: Vec<i16> = wav[44..]
            .chunks(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        // 0.5 * 32767 = 16383.5 → 16384, 1.5 는 1 로 잘린다.
        assert_eq!(samples, [0, 16384, -32767, 32767]);
    }

    #[test]
    fn prompt_puts_terms_first_then_the_context_tail() {
        let only_terms = build_prompt(&terms(&["React", "", "  ", "Tauri"]), None);
        assert_eq!(only_terms.text, "React, Tauri");
        assert_eq!(only_terms.terms, terms(&["React", "Tauri"]));
        assert_eq!(only_terms.vocabulary_sent, None);

        let only_context = build_prompt(&[], Some("  앞 조각 텍스트  "));
        assert_eq!(only_context.text, "앞 조각 텍스트");
        assert_eq!(only_context.vocabulary_sent, None);

        let both = build_prompt(&terms(&["React", "Tauri"]), Some("앞 조각"));
        assert_eq!(both.text, "React, Tauri. 앞 조각");

        assert_eq!(build_prompt(&[], None).text, "");
        assert_eq!(build_prompt(&[], Some("   ")).text, "");
    }

    /// 용어 부분은 100자를 넘기지 않는 데까지 앞에서부터 통째로 싣고, 넘치는 용어에서 멈춘다.
    #[test]
    fn vocabulary_is_cut_whole_from_the_front_at_100_chars() {
        // 9자 용어 10개: 9 + 9 * 11 = 108 > 100 이라 9개(9 + 8 * 11 = 97)만 들어간다.
        let list: Vec<String> = (0..10).map(|i| format!("term{i:05}")).collect();
        let prompt = build_prompt(&list, None);
        assert_eq!(prompt.terms.len(), 9);
        assert_eq!(prompt.text.chars().count(), 97);
        assert!(prompt.text.starts_with("term00000, term00001"));
        assert_eq!(prompt.vocabulary_sent, Some(9));

        // 정확히 100자는 들어간다: 48 + 2 + 50 = 100.
        let exact = terms(&[&"a".repeat(48), &"b".repeat(50), "c"]);
        let prompt = build_prompt(&exact, None);
        assert_eq!(prompt.text.chars().count(), 100);
        assert_eq!(prompt.vocabulary_sent, Some(2));

        // 뒤의 짧은 용어로 건너뛰지 않는다.
        let skip = terms(&["a", &"b".repeat(100), "c"]);
        let prompt = build_prompt(&skip, None);
        assert_eq!(prompt.text, "a");
        assert_eq!(prompt.vocabulary_sent, Some(1));

        // 빈 용어 칸도 요청 목록의 자리로 센다.
        let gap = terms(&["a", "", &"b".repeat(100)]);
        assert_eq!(build_prompt(&gap, None).vocabulary_sent, Some(2));

        // 글자 수는 바이트가 아니라 `chars` 다: 한글 50자 + ", " + 한글 48자 = 100.
        let korean = terms(&[&"가".repeat(50), &"나".repeat(48)]);
        assert_eq!(build_prompt(&korean, None).vocabulary_sent, None);
    }

    #[test]
    fn context_is_the_last_120_chars_cut_at_a_word_boundary() {
        // 낱말 가운데에서 잘리면 그 낱말을 뺀다: 끝 120자는 "abcdef …"인데 `abcdef` 는 `frontabcdef` 의 뒷부분이다.
        let context = format!("front abc frontabcdef {}", "x".repeat(113));
        assert_eq!(build_prompt(&[], Some(&context)).text, "x".repeat(113));

        // 자른 자리가 공백 바로 뒤면 낱말을 빼지 않는다.
        let aligned = format!("{} {}", "x".repeat(10), "y".repeat(119)); // 끝 120자 = " " + y*119
        assert_eq!(build_prompt(&[], Some(&aligned)).text, "y".repeat(119));

        // 공백이 없으면 글자 경계에서 자른다.
        let solid = "가".repeat(200);
        assert_eq!(build_prompt(&[], Some(&solid)).text, "가".repeat(120));

        // 120자 이하는 그대로다.
        assert_eq!(build_prompt(&[], Some("짧은 문맥")).text, "짧은 문맥");
    }

    #[test]
    fn vocabulary_echo_is_removed_only_as_the_whole_comma_list_in_front() {
        let sent = terms(&["React", "useEffect", "Kubernetes", "talkloft", "Tauri"]);
        let strip = |text| strip_vocabulary_echo(text, &sent);
        assert_eq!(
            strip("React, useEffect, Kubernetes, talkloft, Tauri 배포 고쳐 줘"),
            Some("배포 고쳐 줘")
        );
        assert_eq!(
            strip("  React,  useEffect,\tKubernetes,\ntalkloft, Tauri. 배포"),
            Some("배포")
        );
        assert_eq!(
            strip("React, useEffect, Kubernetes, talkloft, Tauri"),
            Some("")
        );
        for text in [
            "React, useEffect, Kubernetes, talkloft 배포", // 일부만
            "React useEffect Kubernetes talkloft Tauri 배포", // 공백으로 이음
            "react, useeffect, kubernetes, talkloft, tauri 배포", // 대소문자
            "useEffect, React, Kubernetes, talkloft, Tauri 배포", // 순서
            "React,useEffect, Kubernetes, talkloft, Tauri 배포", // 쉼표 뒤 공백 없음
            "React, useEffect, Kubernetes, talkloft, Tauri앱 배포", // 붙은 말
            "배포 React, useEffect, Kubernetes, talkloft, Tauri", // 맨 앞이 아님
        ] {
            assert_eq!(strip(text), None, "{text}");
        }
        // 실은 용어가 2개 이하면 지우지 않는다.
        let two = terms(&["React", "Tauri"]);
        assert_eq!(strip_vocabulary_echo("React, Tauri 배포", &two), None);
        // 여러 낱말 용어는 낱말마다 본다.
        let multi = terms(&["React Testing Library", "Vitest", "Playwright"]);
        assert_eq!(
            strip_vocabulary_echo("React  Testing Library, Vitest, Playwright, 시험", &multi),
            Some("시험")
        );
    }
}
