//! 테이블 행 타입. 열 이름·뜻은 storage.md 와 playground.md 「저장소 변경 (D-10 확장)」이 원본이다.
//!
//! 내용이 담길 수 있는 열은 [`SensitiveText`] 다. 그래서 이 파일의 타입은 `Debug` 를
//! derive 해도 내용을 찍지 않는다. 열을 더할 때 내용이 들어갈 수 있으면 `String` 대신
//! `SensitiveText` 로 둔다.

use crate::types::{
    CorrectionId, CorrectionSource, DeviceId, OutputMode, PromptVersionId, PromptVersionSource,
    ProposalId, ProposalStatus, SelectionSource, SensitiveText, UnixMillis, UtteranceId,
    UtteranceMode, UtteranceStatus,
};

/// `device` 행. 규칙 14에 맞춰 다른 테이블과 같은 동기화 열을 갖고, `device_id` 는 자기 `id` 다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: DeviceId,
    pub device_id: DeviceId,
    pub created_at: UnixMillis,
    pub updated_at: UnixMillis,
    pub deleted_at: Option<UnixMillis>,
    /// 호스트 이름.
    pub name: String,
}

/// `utterance` 의 동기화 열을 뺀 나머지. 기록할 때 core 가 채운다.
///
/// `status` 만 필수이고 나머지는 모두 NULL 허용이다. 1단계에서 채우지 않는 후속 단계 열
/// (D-17~D-20)도 여기 있다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UtteranceFields {
    pub app_id: Option<String>,
    pub profile_id: Option<String>,
    pub language: Option<String>,
    pub raw_text: Option<SensitiveText>,
    pub replaced_text: Option<SensitiveText>,
    pub final_text: Option<SensitiveText>,
    pub status: UtteranceStatus,
    pub stt_provider: Option<String>,
    pub stt_model: Option<String>,
    pub llm_provider: Option<String>,
    pub llm_model: Option<String>,
    pub llm_skipped_reason: Option<String>,
    pub input_device: Option<String>,
    pub mode: Option<UtteranceMode>,
    pub selected_text: Option<SensitiveText>,
    pub selected_text_len: Option<i64>,
    pub selected_text_hash: Option<String>,
    pub selection_source: Option<SelectionSource>,
    pub selection_editable: Option<bool>,
    pub output_mode: Option<OutputMode>,
    pub preview_ms: Option<i64>,
    pub preview_edit_count: Option<i64>,
    pub audio_ms: Option<i64>,
    pub latency_ms: Option<i64>,
    pub stt_tail_ms: Option<i64>,
    pub llm_ms: Option<i64>,
    pub chunk_count: Option<i64>,
    pub llm_input_tokens: Option<i64>,
    pub llm_output_tokens: Option<i64>,
    pub chunks_json: Option<SensitiveText>,
    pub stt_params_json: Option<String>,
    pub dictionary_hits_json: Option<SensitiveText>,
    pub llm_attempts_json: Option<SensitiveText>,
    pub prompt_version_id: Option<PromptVersionId>,
    pub fewshot_ids: Option<String>,
    pub llm_params_json: Option<String>,
    pub llm_raw_output: Option<SensitiveText>,
    pub guard_json: Option<SensitiveText>,
    pub tone_shift: Option<String>,
    pub ending_changes: Option<i64>,
    pub audio_path: Option<String>,
}

impl UtteranceFields {
    /// `status` 만 채우고 나머지는 모두 비운다.
    pub fn new(status: UtteranceStatus) -> Self {
        Self {
            app_id: None,
            profile_id: None,
            language: None,
            raw_text: None,
            replaced_text: None,
            final_text: None,
            status,
            stt_provider: None,
            stt_model: None,
            llm_provider: None,
            llm_model: None,
            llm_skipped_reason: None,
            input_device: None,
            mode: None,
            selected_text: None,
            selected_text_len: None,
            selected_text_hash: None,
            selection_source: None,
            selection_editable: None,
            output_mode: None,
            preview_ms: None,
            preview_edit_count: None,
            audio_ms: None,
            latency_ms: None,
            stt_tail_ms: None,
            llm_ms: None,
            chunk_count: None,
            llm_input_tokens: None,
            llm_output_tokens: None,
            chunks_json: None,
            stt_params_json: None,
            dictionary_hits_json: None,
            llm_attempts_json: None,
            prompt_version_id: None,
            fewshot_ids: None,
            llm_params_json: None,
            llm_raw_output: None,
            guard_json: None,
            tone_shift: None,
            ending_changes: None,
            audio_path: None,
        }
    }
}

/// 발화 기록 하나를 쓸 때 넘기는 값. `created_at`·`updated_at` 은 저장소가 채운다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewUtterance {
    pub id: UtteranceId,
    pub device_id: DeviceId,
    pub fields: UtteranceFields,
}

/// `utterance` 행.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Utterance {
    pub id: UtteranceId,
    pub device_id: DeviceId,
    pub created_at: UnixMillis,
    pub updated_at: UnixMillis,
    pub deleted_at: Option<UnixMillis>,
    pub fields: UtteranceFields,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewCorrection {
    pub utterance_id: UtteranceId,
    pub device_id: DeviceId,
    pub corrected_text: SensitiveText,
    pub source: CorrectionSource,
    /// 미리보기 조각별 조작(D-19). 5단계 전에는 NULL.
    pub edit_ops_json: Option<SensitiveText>,
    pub use_as_example: bool,
}

/// `correction` 행. 한 발화에 여러 행이 쌓이고 가장 최근 행이 유효하다(storage.md).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Correction {
    pub id: CorrectionId,
    pub utterance_id: UtteranceId,
    pub device_id: DeviceId,
    pub created_at: UnixMillis,
    pub updated_at: UnixMillis,
    pub deleted_at: Option<UnixMillis>,
    pub corrected_text: SensitiveText,
    pub source: CorrectionSource,
    pub edit_ops_json: Option<SensitiveText>,
    pub use_as_example: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPromptVersion {
    pub id: PromptVersionId,
    pub device_id: DeviceId,
    pub base_version: String,
    pub system_text: SensitiveText,
    pub layers_json: SensitiveText,
    pub source: PromptVersionSource,
}

/// `prompt_version` 행. 내용이 같으면 ID가 같으므로 한 번만 저장된다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptVersion {
    pub id: PromptVersionId,
    pub device_id: DeviceId,
    pub created_at: UnixMillis,
    pub updated_at: UnixMillis,
    pub deleted_at: Option<UnixMillis>,
    pub base_version: String,
    pub system_text: SensitiveText,
    pub layers_json: SensitiveText,
    pub source: PromptVersionSource,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPromptProposal {
    pub device_id: DeviceId,
    pub patch_json: SensitiveText,
    /// 회귀 확인을 돌리기 전에는 NULL.
    pub preview_json: Option<SensitiveText>,
    pub status: ProposalStatus,
}

/// `prompt_proposal` 행(후속 8단계에서 쓴다).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptProposal {
    pub id: ProposalId,
    pub device_id: DeviceId,
    pub created_at: UnixMillis,
    pub updated_at: UnixMillis,
    pub deleted_at: Option<UnixMillis>,
    pub patch_json: SensitiveText,
    pub preview_json: Option<SensitiveText>,
    pub status: ProposalStatus,
}
