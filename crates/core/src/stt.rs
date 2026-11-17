//! STT 제공자 trait (providers.md 「STT 제공자」).

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;

use crate::cancel::CancelToken;
use crate::provider::ProviderError;
use crate::sensitive::Sensitive;

/// PCM 조각 하나를 텍스트로 바꾼다. 조각 나누기·문맥 관리·재시도는 하지 않는다 —
/// [`crate::StreamingTranscriber`] 와 [`crate::SttChain`] 이 맡는다.
#[async_trait]
pub trait SttProvider: Send + Sync {
    /// 설정의 제공자 이름(`stt.providers` 의 키). 로그·트레이스에 남는다.
    fn id(&self) -> &str;
    fn capabilities(&self) -> SttCapabilities;
    /// 블로킹 엔진 호출은 구현이 `spawn_blocking` 으로 감싸고 `cancel` 에 연결한다. 체인은 취소뿐 아니라
    /// 타임아웃·예산 초과 때도 이 토큰을 켠다 — 켜지면 엔진 작업을 멈춘다.
    async fn transcribe(
        &self,
        req: SttRequest,
        cancel: CancelToken,
    ) -> Result<SttResult, ProviderError>;

    /// `req` 를 보내면 그 용어 중 앞에서부터 실제로 실을 수. `None` 이면 전부다(D-55). 길이 때문에 앞의 일부만 싣는
    /// 제공자(원격 STT 의 `prompt`)가 알리고, 체인은 트레이스에 그만큼만 남긴다(D-39 「기록은 STT에 실제로 실은 것을
    /// 남긴다」). 실을 수는 요청만으로 정해지므로 결과가 아니라 요청에 묻는다.
    fn vocabulary_sent(&self, req: &SttRequest) -> Option<usize> {
        let _ = req;
        None
    }
}

#[derive(Clone)]
pub struct SttRequest {
    /// 16 kHz mono.
    pub pcm: Arc<[f32]>,
    /// `"ko"` 고정 또는 `None`(자동 감지).
    pub language: Option<String>,
    /// 우선순위 순 용어 목록(`dictionary.yaml` 의 `vocabulary`). 제공자가 엔진에 넘기므로 평문이지만, 사용자가 쓴
    /// 말이라 로그에는 남기지 않는다 — 이 타입의 `Debug` 는 개수만 낸다(`SttSettings` 는 `Sensitive` 로 가린다).
    pub vocabulary: Vec<String>,
    /// `vocabulary` 의 앞 몇 개가 이번 발화의 선택 텍스트에서 뽑은 용어인가(D-20 맥락 방식). 나머지는 사전 용어다.
    /// 제공자가 받아쓴 용어 목록을 지울 때 선택 용어 자리를 가르는 데 쓴다(D-65). `vocabulary` 를 비우면 0이다.
    pub context_terms: usize,
    /// 앞 조각까지의 전사 텍스트. 받아쓴 내용이라 보호한다(규칙 3).
    pub context_prompt: Option<Sensitive<String>>,
}

// 오디오는 어떤 로그에도 남기지 않는다(규칙 3). derive 하면 샘플 값이 그대로 찍힌다.
impl fmt::Debug for SttRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SttRequest")
            .field("pcm_samples", &self.pcm.len())
            .field("language", &self.language)
            .field("vocabulary_len", &self.vocabulary.len())
            .field("context_terms", &self.context_terms)
            .field("context_prompt", &self.context_prompt)
            .finish()
    }
}

#[derive(Clone, Debug)]
pub struct SttResult {
    pub text: Sensitive<String>,
    /// 엔진이 감지했거나 쓴 언어.
    pub language: Option<String>,
    pub elapsed: Duration,
    /// 기록용 모델 이름. 카탈로그 모델이면 카탈로그 `id`.
    pub model: String,
    // 아래 넷은 트레이스 `stt_params_json` 용이다(models.md 「기록과 재현」). 모르는 제공자(원격 API 등)는 `None`.
    /// 모델 파일의 고정 리비전(카탈로그의 Hugging Face 커밋).
    pub revision: Option<String>,
    /// 양자화(예: `"q8_0"`).
    pub quant: Option<String>,
    /// 모델 파일 sha256 의 앞 12자(소문자 16진수).
    pub sha256_prefix: Option<String>,
    /// 실제로 처리한 장치(`"gpu"`, `"cpu"`). `device: auto` 에서 GPU 실패 → CPU 재시도를 거쳤으면 `"cpu"`.
    pub device: Option<String>,
    /// 모델이 요청의 용어 목록을 통째로 받아쓴 것을 제공자가 `text` 에서 지웠는가(D-43). 트레이스
    /// `stt_params_json` 의 `vocabulary_echo_chunks` 가 이것을 센다.
    pub vocabulary_echo_removed: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SttCapabilities {
    /// transcribe-cpp `VOCABULARY`. 없으면 오케스트레이터가 `vocabulary` 를 비워 보낸다.
    pub vocabulary: bool,
    /// transcribe-cpp `CONTEXT_PROMPT`. 없으면 오케스트레이터가 `context_prompt` 를 비워 보낸다.
    pub context_prompt: bool,
    /// 설정 화면의 전송 표시용.
    pub audio_leaves_device: bool,
}
