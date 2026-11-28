//! Android 설정 화면(D-75 작업 D)이 읽고 쓰는 겉면: 제공자 칸 보기, 원격 STT 연결 확인, 받아쓰기 언어(D-76), 기록
//! (D-72 「기록」), 진단 정보의 설정 사본.
//!
//! 판정은 데스크톱과 같은 host·config 함수를 쓴다(연결 확인 `SttCheckRequest`, 언어 `language_choice`, 설정 사본
//! `export(redact: true)`). 받아쓴 글·고친 글·설정 사본(프롬프트 사용자 층이 든다)은 [`SensitiveText`] 로 건넌다 —
//! Kotlin `data class` 의 `toString` 으로 새지 않게.

use std::sync::{Arc, PoisonError};

use talkloft_config::config_file::{LlmProviderConfig, SttProviderConfig};
use talkloft_config::settings::{ExportOptions, Part, export};
use talkloft_config::{ConfigSet, Platform, SecretRef, packs};
use talkloft_host::Host;
use talkloft_store::{
    CorrectionSource, NewCorrection, SensitiveText as StoredText, Store, Utterance, UtteranceId,
};

use crate::error::TalkloftError;
use crate::sensitive::SensitiveText;

/// 원격 STT 제공자 하나(`stt.providers.<id>`, 원격 종류만). 키 값은 없고 참조 이름만 있다.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SttProviderView {
    pub id: String,
    /// `openai_compatible`·`deepgram`·`elevenlabs`.
    pub kind: String,
    pub base_url: Option<String>,
    pub model: Option<String>,
    /// `keychain:<이름>` 의 이름. `env:` 참조나 참조 없음이면 없다.
    pub key_name: Option<String>,
    pub vocabulary: bool,
    /// ElevenLabs 무보존(`zero_retention`).
    pub zero_retention: bool,
}

/// LLM 제공자 하나(`llm.providers.<id>`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LlmProviderView {
    pub id: String,
    /// `openai_compatible`·`anthropic`.
    pub kind: String,
    pub base_url: Option<String>,
    pub model: String,
    pub key_name: Option<String>,
    pub timeout_ms: Option<u32>,
}

/// 원격 STT 연결 확인(누를 때만, 규칙 11). `code` 는 host `stt_check_code`(`connected`·`auth_failed`·`not_found`·
/// `server_error`·`connect_failed`·`timed_out`·`malformed_response`·`missing_key`·`invalid_address`)이거나, 확인할 원격이
/// 없으면 `not_configured` 다. 문구는 Kotlin 이 이 코드로 고른다.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SttCheckView {
    pub code: String,
    pub status: Option<u16>,
}

/// 고를 수 있는 언어 팩 하나(D-76).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LanguagePackView {
    pub id: String,
    pub name_ko: String,
    pub name_en: String,
    pub native: String,
    /// 가져온 팩(설정 DB `language_pack`)이다. Android 첫 판은 가져오기가 없어 동기화로만 생긴다.
    pub imported: bool,
    /// 이 팩을 주 언어로 할 때 고를 수 있는 혼용 언어.
    pub mixed_options: Vec<String>,
}

/// 받아쓰기 언어(사전 몫 `language`, 동기화된다).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LanguageSettingsView {
    pub primary: String,
    pub mixed: Vec<String>,
    pub packs: Vec<LanguagePackView>,
}

/// 기록 목록의 한 줄(새것부터).
#[derive(Debug, Clone, uniffi::Record)]
pub struct HistoryItemView {
    pub id: String,
    /// UTC 밀리초.
    pub created_at_ms: i64,
    /// 입력 대상 앱(Android 패키지 이름).
    pub app_id: Option<String>,
    pub profile_id: Option<String>,
    /// storage.md `utterance.status`(`inserted`·`insert_unconfirmed`·`insert_failed`·`cancelled`·`failed` …).
    pub status: String,
    /// 보일 결과: 가장 최근 수정, 없으면 최종 글, 없으면 치환 후 글(데스크톱 기록 화면과 같은 순서).
    pub text: Option<Arc<SensitiveText>>,
    pub corrected: bool,
}

/// 한 발화 보기.
#[derive(Debug, Clone, uniffi::Record)]
pub struct HistoryDetailView {
    pub item: HistoryItemView,
    pub raw_text: Option<Arc<SensitiveText>>,
    pub replaced_text: Option<Arc<SensitiveText>>,
    pub final_text: Option<Arc<SensitiveText>>,
    pub corrected_text: Option<Arc<SensitiveText>>,
    pub stt_provider: Option<String>,
    pub stt_model: Option<String>,
    pub llm_provider: Option<String>,
    pub llm_model: Option<String>,
    pub audio_ms: Option<i64>,
    pub latency_ms: Option<i64>,
}

/// 진단 정보의 설정 사본 한 파일(`config.yaml`·`profiles.yaml`·`dictionary.yaml`·`prompts/…`). 데스크톱 진단과 같은
/// 가림(`export(redact: true)`: 키 자리의 평문, URL userinfo·쿼리, 파일 경로)을 거쳤다.
#[derive(Debug, Clone, uniffi::Record)]
pub struct DiagnosticsFileView {
    pub name: String,
    pub text: Arc<SensitiveText>,
}

/// 한 번에 읽는 기록 줄 수의 상한(데스크톱 `MAX_LIMIT` 과 같다).
pub(crate) const HISTORY_MAX: u32 = 500;

fn key_name(reference: Option<&SecretRef>) -> Option<String> {
    match reference {
        Some(SecretRef::Keychain(name)) => Some(name.clone()),
        _ => None,
    }
}

pub(crate) fn stt_providers(set: &ConfigSet) -> Vec<SttProviderView> {
    set.config
        .stt
        .providers
        .iter()
        .filter(|(_, p)| p.kind.is_remote())
        .map(|(id, p): (&String, &SttProviderConfig)| SttProviderView {
            id: id.clone(),
            kind: p.kind.as_str().to_owned(),
            base_url: p.base_url.clone(),
            model: p.model.clone(),
            key_name: key_name(p.api_key.as_ref()),
            vocabulary: p.vocabulary.unwrap_or(false),
            zero_retention: p.zero_retention.unwrap_or(false),
        })
        .collect()
}

pub(crate) fn llm_providers(set: &ConfigSet) -> Vec<LlmProviderView> {
    set.config
        .llm
        .providers
        .iter()
        .map(|(id, p): (&String, &LlmProviderConfig)| LlmProviderView {
            id: id.clone(),
            kind: serde_json::to_value(p.kind)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default(),
            base_url: p.base_url.clone(),
            model: p.model.clone(),
            key_name: key_name(p.api_key.as_ref()),
            timeout_ms: p.timeout_ms,
        })
        .collect()
}

pub(crate) fn language_settings(set: &ConfigSet) -> LanguageSettingsView {
    let (primary, mixed) = set.language_choice(None);
    LanguageSettingsView {
        primary: primary.to_owned(),
        mixed: mixed.to_vec(),
        packs: packs::available(&set.language_packs)
            .into_iter()
            .map(|(pack, source)| LanguagePackView {
                id: pack.id.clone(),
                name_ko: pack.name.ko.clone(),
                name_en: pack.name.en.clone(),
                native: pack.name.native.clone(),
                imported: source == packs::PackSource::Imported,
                mixed_options: pack.mixed.keys().cloned().collect(),
            })
            .collect(),
    }
}

pub(crate) async fn check_stt(
    host: Arc<Host>,
    runtime: &tokio::runtime::Handle,
    remote: Option<String>,
) -> Result<SttCheckView, TalkloftError> {
    let request = runtime
        .spawn_blocking(move || -> Result<_, TalkloftError> {
            let loaded = host.stored_settings()?;
            Ok(talkloft_host::SttCheckRequest::resolving(
                &loaded.set,
                host.secrets(),
                remote.as_deref(),
            ))
        })
        .await??;
    let Some(request) = request else {
        return Ok(SttCheckView {
            code: "not_configured".to_owned(),
            status: None,
        });
    };
    let check = runtime.spawn(request.send()).await?;
    Ok(SttCheckView {
        code: talkloft_host::stt_check_code(&check).to_owned(),
        status: talkloft_host::stt_check_status(&check),
    })
}

fn bad_id() -> TalkloftError {
    TalkloftError::internal("utterance_id")
}

fn parse_id(id: &str) -> Result<UtteranceId, TalkloftError> {
    id.parse().map_err(|_| bad_id())
}

fn history_db(error: talkloft_store::Error) -> TalkloftError {
    tracing::warn!(error = %error, "기록 DB 를 읽거나 쓰지 못했다");
    TalkloftError::Storage {
        code: "history_db".to_owned(),
    }
}

fn wrap(text: &Option<StoredText>) -> Option<Arc<SensitiveText>> {
    text.as_ref()
        .map(|t| SensitiveText::new(t.expose().to_owned()))
}

/// 보일 결과: 가장 최근 수정, 없으면 `final_text`, 없으면 `replaced_text`(데스크톱 `history::shown` 과 같은 순서).
fn shown(corrected: Option<StoredText>, u: &Utterance) -> Option<StoredText> {
    corrected
        .or_else(|| u.fields.final_text.clone())
        .or_else(|| u.fields.replaced_text.clone())
}

fn item(
    store: &Store,
    u: &Utterance,
) -> Result<(HistoryItemView, Option<StoredText>), TalkloftError> {
    let corrected = store
        .latest_correction(&u.id)
        .map_err(history_db)?
        .map(|c| c.corrected_text);
    let f = &u.fields;
    Ok((
        HistoryItemView {
            id: u.id.to_string(),
            created_at_ms: u.created_at.0,
            app_id: f.app_id.clone(),
            profile_id: f.profile_id.clone(),
            status: f.status.as_str().to_owned(),
            text: wrap(&shown(corrected.clone(), u)),
            corrected: corrected.is_some(),
        },
        corrected,
    ))
}

fn with_store<T>(
    host: &Host,
    f: impl FnOnce(&Store) -> Result<T, TalkloftError>,
) -> Result<T, TalkloftError> {
    f(&host.store().lock().unwrap_or_else(PoisonError::into_inner))
}

pub(crate) fn history(host: &Host, limit: u32) -> Result<Vec<HistoryItemView>, TalkloftError> {
    with_store(host, |store| {
        store
            .recent_utterances(limit.min(HISTORY_MAX))
            .map_err(history_db)?
            .iter()
            .map(|u| item(store, u).map(|(item, _)| item))
            .collect()
    })
}

pub(crate) fn history_detail(
    host: &Host,
    id: &str,
) -> Result<Option<HistoryDetailView>, TalkloftError> {
    let id = parse_id(id)?;
    with_store(host, |store| {
        let Some(u) = store.get_utterance(&id).map_err(history_db)? else {
            return Ok(None);
        };
        let (item, corrected) = item(store, &u)?;
        let f = &u.fields;
        Ok(Some(HistoryDetailView {
            item,
            raw_text: wrap(&f.raw_text),
            replaced_text: wrap(&f.replaced_text),
            final_text: wrap(&f.final_text),
            corrected_text: wrap(&corrected),
            stt_provider: f.stt_provider.clone(),
            stt_model: f.stt_model.clone(),
            llm_provider: f.llm_provider.clone(),
            llm_model: f.llm_model.clone(),
            audio_ms: f.audio_ms,
            latency_ms: f.latency_ms,
        }))
    })
}

pub(crate) fn delete_history(host: &Host, id: &str) -> Result<bool, TalkloftError> {
    let id = parse_id(id)?;
    let deleted = with_store(host, |store| {
        store.delete_utterance(&id).map_err(history_db)
    })?;
    tracing::info!(utterance = %id, deleted, "utterance deleted from history");
    Ok(deleted)
}

/// 기록 화면의 「고치기」(데스크톱 `fix_last`·기록 편집의 모바일 꼴, 수정 로그 `history_edit`). 지금 보이는 결과와
/// 같으면 쓰지 않고 `false`. 빈 글은 `Config { empty_text }`, 없는 발화는 `Config { no_utterance }`.
pub(crate) fn save_correction(
    host: &Host,
    id: &str,
    text: &SensitiveText,
) -> Result<bool, TalkloftError> {
    let utterance_id = parse_id(id)?;
    let value = text.expose_ref();
    if value.trim().is_empty() {
        return Err(TalkloftError::Config {
            code: "empty_text".to_owned(),
            key_path: String::new(),
        });
    }
    let device_id = host.device_id();
    with_store(host, |store| {
        let Some(u) = store.get_utterance(&utterance_id).map_err(history_db)? else {
            return Err(TalkloftError::Config {
                code: "no_utterance".to_owned(),
                key_path: String::new(),
            });
        };
        let corrected = store
            .latest_correction(&u.id)
            .map_err(history_db)?
            .map(|c| c.corrected_text);
        if shown(corrected, &u).is_some_and(|t| t.expose() == value) {
            return Ok(false);
        }
        let correction = store
            .add_correction(&NewCorrection {
                utterance_id,
                device_id,
                corrected_text: StoredText::new(value),
                source: CorrectionSource::HistoryEdit,
                edit_ops_json: None,
                use_as_example: false,
            })
            .map_err(history_db)?;
        tracing::info!(utterance = %utterance_id, correction = %correction.id, chars = value.chars().count(), "correction saved");
        Ok(true)
    })
}

pub(crate) fn diagnostics_settings(host: &Host) -> Result<Vec<DiagnosticsFileView>, TalkloftError> {
    let loaded = host.stored_settings()?;
    Ok(export(
        &loaded.settings,
        &Part::ALL,
        &ExportOptions {
            platform: Platform::Android,
            redact: true,
        },
    )
    .into_iter()
    .map(|file| DiagnosticsFileView {
        name: file.part.file_name().to_owned(),
        text: SensitiveText::new(file.text),
    })
    .collect())
}
