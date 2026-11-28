//! `TalkloftCore`: 앱 프로세스에 하나인 Rust 쪽 상태(D-72 「무엇을 내보내는가」). 데이터 폴더와 호스트 콜백을 받아
//! host 를 열고, 설정 읽기·쓰기와 API 키 넣기·지우기, 받아쓰기 세션(`start_dictation`, [`crate::session`])을
//! 내보낸다. 동기화(작업 D)는 이 위에 얹는다.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};

use secrecy::SecretString;
use talkloft_config::settings::{Change, Entry};
use talkloft_config::{KeyPath, Platform, Segment};
use talkloft_host::settings::Edit;
use talkloft_host::{Host, HostOptions, Secrets, SettingsSource};

use crate::callbacks::{ForeignSecretStore, HostInfo, SecretStore};
use crate::error::TalkloftError;
use crate::preview::{self, PreviewDraft, PreviewResult};
use crate::relay::{self, PipelineDisclosureView, PipelineSettingsView, RelayCheckView};
use crate::screens::{
    self, DiagnosticsFileView, HistoryDetailView, HistoryItemView, LanguageSettingsView,
    SttCheckView,
};
use crate::sensitive::SensitiveText;
use crate::session::{
    self, DictationSession, DictationStart, InsertResult, ProfileChoiceView, SessionListener,
};
use crate::views::{
    self, ApiKeyDeleted, ApiKeyView, DeviceSettingsView, DictionaryView, ProfileView,
    ReplacementInput, SettingValue, SettingsWriteResult, StartupView, SttDisclosureView,
};

/// host 를 여는 플랫폼. 빌드 대상과 상관없이 늘 Android 다 — 이 크레이트는 Android 앱의 겉면이고(D-72), 데스크톱
/// 에서 돌리는 `cargo test` 도 Android 기본 설정(`crates/config/defaults/config.android.yaml`)과 Android 검증을 봐야
/// 한다. 새 설정 DB 의 처음 값은 STT 방식 원격·전역 단축키 없음이다(D-72 「Android 기본 설정」).
const HOST_PLATFORM: Platform = Platform::Android;

/// 앱 프로세스에 하나. 안에 tokio 런타임 하나를 들고, 설정 DB·보안 저장소처럼 블로킹인 일은 그 런타임의
/// `spawn_blocking` 에서 돈다 — Kotlin 은 어떤 메서드도 메인 스레드에서 블로킹으로 기다리지 않는다.
#[derive(uniffi::Object)]
pub struct TalkloftCore {
    host: Arc<Host>,
    startup: StartupView,
    /// 받아쓰기 세션의 VAD 자원(Silero 모델 파일 경로). [`TalkloftCore::set_vad_model`] 이 정한다.
    vad: Mutex<talkloft_audio::VadResources>,
    /// 받아쓰기가 하나 진행 중(녹음 또는 처리)이다.
    dictating: Arc<AtomicBool>,
    runtime: Runtime,
}

impl std::fmt::Debug for TalkloftCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TalkloftCore")
            .field("host", &self.host)
            .finish_non_exhaustive()
    }
}

/// 버려질 때 기다리지 않고 끄는 런타임. Kotlin 이 마지막 참조를 어느 스레드(다른 tokio 런타임 안일 수도 있다)에서
/// 놓든 패닉하지 않게 `shutdown_background` 로 끈다.
struct Runtime(Option<tokio::runtime::Runtime>);

impl Runtime {
    fn new() -> Result<Self, TalkloftError> {
        tokio::runtime::Builder::new_multi_thread()
            .thread_name("talkloft-ffi")
            .enable_all()
            .build()
            .map(|rt| Self(Some(rt)))
            .map_err(|error| {
                tracing::error!(error = %error, "tokio 런타임을 만들지 못했다");
                TalkloftError::internal("runtime")
            })
    }

    fn handle(&self) -> &tokio::runtime::Handle {
        self.0.as_ref().expect("버리기 전까지 있다").handle()
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        if let Some(rt) = self.0.take() {
            rt.shutdown_background();
        }
    }
}

/// 데이터 폴더(`Context.getNoBackupFilesDir()` 아래 `talkloft/data/`, D-72 「저장소」)를 열고 `TalkloftCore` 를 만든다.
/// 폴더가 없으면 만든다. 설정 DB 를 읽지 못하면 `Storage { code: "settings_<까닭>" }` — 스스로 초기화하지 않는다
/// (config.md 「시작할 때 설정 DB를 읽지 못하면」).
#[uniffi::export(async_runtime = "tokio")]
pub async fn open_core(
    data_dir: String,
    secret_store: Box<dyn SecretStore>,
    host_info: Box<dyn HostInfo>,
) -> Result<Arc<TalkloftCore>, TalkloftError> {
    // Android 는 TLS 플랫폼 검증기를 먼저 초기화해야 한다(src/android.rs). 안 됐으면 첫 요청에서 패닉하는 대신 여기서 막는다.
    #[cfg(target_os = "android")]
    if !crate::android::tls_ready() {
        return Err(TalkloftError::internal("tls_not_initialized"));
    }
    let runtime = Runtime::new()?;
    let secrets = Secrets::new(
        Arc::new(ForeignSecretStore(Arc::from(secret_store))),
        // `env:` 참조는 Android 에서 늘 「없음」이다(D-72).
        |_| None,
    );
    let options = HostOptions {
        data_dir: PathBuf::from(data_dir),
        platform: HOST_PLATFORM,
        secrets,
        device_name: host_info.device_name(),
        settings: SettingsSource::Database,
    };
    let (host, report) = runtime
        .handle()
        .spawn_blocking(move || Host::open(options))
        .await??;
    tracing::info!(platform = %host_info.platform_name(), "talkloft 코어를 열었다");
    Ok(Arc::new(TalkloftCore {
        host: Arc::new(host),
        startup: views::startup(&report),
        vad: Mutex::default(),
        dictating: Arc::default(),
        runtime,
    }))
}

/// 이 라이브러리의 판(`Cargo.toml` 의 `version`).
#[uniffi::export]
pub fn ffi_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

#[uniffi::export(async_runtime = "tokio")]
impl TalkloftCore {
    /// 열 때의 알림(첫 실행인가, 경고, 키 문제).
    pub fn startup(&self) -> StartupView {
        self.startup.clone()
    }

    /// 이 기기 ID(ULID 글자).
    pub fn device_id(&self) -> String {
        self.host.device_id().to_string()
    }

    /// 프로필 목록(목록 순서 = 앱 매칭 순서).
    pub fn profiles(&self) -> Result<Vec<ProfileView>, TalkloftError> {
        Ok(views::profiles(&self.host.stored_settings()?.set))
    }

    pub fn dictionary(&self) -> Result<DictionaryView, TalkloftError> {
        Ok(views::dictionary(&self.host.stored_settings()?.set))
    }

    pub fn device_settings(&self) -> Result<DeviceSettingsView, TalkloftError> {
        let loaded = self.host.stored_settings()?;
        Ok(views::device_settings(&loaded.set, &loaded.ui))
    }

    /// STT 전송 표시(D-73): 그 프로필(`profileId`, 없으면 기기 설정)로 받아쓰면 STT 가 무엇을 어디로 보내는가. 방식이
    /// 원격을 쓰지 않거나 원격이 설정되지 않았으면 없다. 보안 저장소는 읽지 않는다. 없는 프로필은 `Config { code:
    /// "no_profile" }`.
    pub fn stt_disclosure(
        &self,
        profile_id: Option<String>,
    ) -> Result<Option<SttDisclosureView>, TalkloftError> {
        let loaded = self.host.stored_settings()?;
        let set = &loaded.set;
        let profile = match profile_id.as_deref() {
            Some(id) => Some(set.profiles.get(id).ok_or_else(|| TalkloftError::Config {
                code: "no_profile".to_owned(),
                key_path: String::new(),
            })?),
            None => None,
        };
        Ok(talkloft_host::stt_disclosure(set, profile).map(views::stt_disclosure))
    }

    /// API 키 상태. 보안 저장소를 읽으므로(Keystore 복호화) 메인 스레드에서 부르지 않는다.
    pub async fn api_keys(&self) -> Result<Vec<ApiKeyView>, TalkloftError> {
        self.blocking(|host| {
            let loaded = host.stored_settings()?;
            Ok(views::api_keys(&loaded.set, host.secrets()))
        })
        .await
    }

    /// 기기 설정 칸 하나를 정한다(`stt.language` 같은 점 경로). 데스크톱 전용 키는 `Config { code: "desktop_only" }`.
    pub async fn set_setting(
        &self,
        key_path: String,
        value: SettingValue,
    ) -> Result<SettingsWriteResult, TalkloftError> {
        let path = device_key(&key_path)?;
        self.write(Change::SetKey {
            path,
            value: value.into_json(),
        })
        .await
    }

    /// 기기 설정 칸 하나를 지운다(「기본값으로」).
    pub async fn remove_setting(
        &self,
        key_path: String,
    ) -> Result<SettingsWriteResult, TalkloftError> {
        let path = device_key(&key_path)?;
        self.write(Change::RemoveKey { path }).await
    }

    /// 사전 용어를 끝에 더한다. 이미 있으면 그대로다.
    pub async fn add_term(&self, term: String) -> Result<SettingsWriteResult, TalkloftError> {
        self.write(Change::AddTerm(term)).await
    }

    pub async fn remove_term(&self, term: String) -> Result<SettingsWriteResult, TalkloftError> {
        self.write(Change::RemoveTerm(term)).await
    }

    /// 같은 `pattern` 의 규칙이 있으면 그 자리에서 바꾸고, 없으면 끝에 더한다.
    pub async fn put_replacement(
        &self,
        replacement: ReplacementInput,
    ) -> Result<SettingsWriteResult, TalkloftError> {
        let ReplacementInput {
            pattern,
            to,
            regex,
            particles,
        } = replacement;
        let mut body = serde_json::Map::new();
        body.insert("to".into(), to.into());
        body.insert("regex".into(), regex.into());
        body.insert("particles".into(), particles.into());
        self.write(Change::PutReplacement(Entry { key: pattern, body }))
            .await
    }

    pub async fn remove_replacement(
        &self,
        pattern: String,
    ) -> Result<SettingsWriteResult, TalkloftError> {
        self.write(Change::RemoveReplacement(pattern)).await
    }

    /// 새 프로필을 목록 끝에 더한다. 같은 `id` 가 있으면 `Config { code: "profile_exists" }`.
    pub async fn add_profile(
        &self,
        id: String,
        name: Option<String>,
    ) -> Result<SettingsWriteResult, TalkloftError> {
        let mut body = serde_json::Map::new();
        if let Some(name) = name {
            body.insert("name".into(), name.into());
        }
        self.write(Change::AddProfile(Entry { key: id, body }))
            .await
    }

    /// 프로필을 지운다. `default` 가 이 프로필이면 함께 지운다.
    pub async fn remove_profile(&self, id: String) -> Result<SettingsWriteResult, TalkloftError> {
        self.write(Change::RemoveProfile(id)).await
    }

    /// 프로필 본문 칸 하나를 정한다(본문 기준 점 경로: `llm.style`). 데스크톱 전용 칸(`hotkey`, `output`)과 내용 칸
    /// (`llm.instructions`)은 거절한다.
    pub async fn set_profile_key(
        &self,
        id: String,
        key_path: String,
        value: SettingValue,
    ) -> Result<SettingsWriteResult, TalkloftError> {
        let path = profile_key(&key_path)?;
        self.write(Change::SetProfileKey {
            id,
            path,
            value: value.into_json(),
        })
        .await
    }

    pub async fn remove_profile_key(
        &self,
        id: String,
        key_path: String,
    ) -> Result<SettingsWriteResult, TalkloftError> {
        let path = profile_key(&key_path)?;
        self.write(Change::RemoveProfileKey { id, path }).await
    }

    /// 프로필 몫의 `default` 를 정한다. `None` 이면 지운다.
    pub async fn set_default_profile(
        &self,
        id: Option<String>,
    ) -> Result<SettingsWriteResult, TalkloftError> {
        self.write(Change::SetDefaultProfile(id)).await
    }

    /// `keychain:<name>` 의 값을 `SecretStore` 에 쓰고 구성을 다시 만든다(새 키로 제공자를 만든다). 앞뒤 공백은 뗀다.
    /// 값은 받자마자 `SecretString` 으로 감싸고 어디에도 남기지 않는다.
    pub async fn set_api_key(
        &self,
        name: String,
        value: String,
    ) -> Result<SettingsWriteResult, TalkloftError> {
        let key = SecretString::from(value);
        self.blocking(move |host| {
            host.secrets().set_api_key(&name, key)?;
            Ok(views::write_result(&host.reload()))
        })
        .await
    }

    /// `keychain:<name>` 항목을 지우고 구성을 다시 만든다. 결과의 `deleted` 는 지웠으면 `true`, 원래 없었으면
    /// `false` 이고, `write` 는 다시 만든 구성(지운 뒤 키를 얻지 못하게 된 제공자 등)이다.
    pub async fn delete_api_key(&self, name: String) -> Result<ApiKeyDeleted, TalkloftError> {
        self.blocking(move |host| {
            let deleted = host.secrets().delete_api_key(&name)?;
            Ok(ApiKeyDeleted {
                deleted,
                write: views::write_result(&host.reload()),
            })
        })
        .await
    }
}

#[uniffi::export(async_runtime = "tokio")]
impl TalkloftCore {
    /// Silero VAD 모델 파일(`silero_vad_v4.onnx`)의 경로. 앱은 APK 자산의 모델을 앱 전용 폴더에 풀고 받아쓰기 전에 한 번
    /// 부른다(models.md 의 같은 파일·sha256). `None` 이면 지운다. 설정의 `vad.backend` 가 `silero` 인데 경로가 없거나 열지
    /// 못하면 `start_dictation` 이 `NotReady { reason: "vad_failed" }` 다. 파일은 세션을 시작할 때마다 다시 연다.
    pub fn set_vad_model(&self, path: Option<String>) {
        self.vad
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .silero_model = path.map(PathBuf::from);
    }

    /// 이 입력 칸에서 쓸 프로필(D-75 「프로필 고르는 순서」): 칩으로 고른 `profile_id`(켜진 프로필일 때) → 입력 대상
    /// 패키지(`match.android_package`, 목록 순서상 처음) → `default`. `start_dictation` 이 같은 규칙으로 고르므로 키보드의
    /// 프로필 칩은 녹음 전에 이것을 보인다. 아무것도 아니면 `None`(기본 설정으로 받아쓴다).
    pub fn choose_profile(
        &self,
        app_package: Option<String>,
        profile_id: Option<String>,
    ) -> Option<ProfileChoiceView> {
        let assembly = self.host.assembly();
        session::choose(&assembly, profile_id.as_deref(), app_package.as_deref())
    }

    /// 받아쓰기를 시작한다(마이크 단추). 녹음을 시작하지 않고 막는 것은 `NotReady { reason }` 이다:
    /// `no_stt`(원격·클라우드 STT 가 설정되지 않음), `no_local_stt`(이 발화의 STT 방식이 `local`, D-73), `vad_failed`,
    /// `busy`(앞 받아쓰기가 아직 녹음·처리 중). 프로필은 `request.profile_id`(칩) → 앱 매칭 → `default` 순서로 고른다.
    pub async fn start_dictation(
        &self,
        request: DictationStart,
        listener: Box<dyn SessionListener>,
    ) -> Result<Arc<DictationSession>, TalkloftError> {
        let vad = self
            .vad
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        session::start(
            session::Opener {
                host: &self.host,
                runtime: self.runtime.handle(),
                vad,
                busy: &self.dictating,
            },
            request,
            listener,
        )
        .await
    }

    /// `commitText` 의 결과를 기록에 알린다(D-72 「받아쓰기 세션」, D-75 「입력」). 받아쓰기는 처리가 끝난 때
    /// `insert_unconfirmed` 로 기록되고, `Inserted` 면 `inserted`, `Failed` 면 `insert_failed`(통계의 실패, 기록 화면의
    /// 「주의 필요」)로 바꾼다. 「입력하지 못한 받아쓰기 · 넣기」로 나중에 넣었으면 `Inserted` 를 다시 알린다 —
    /// `insert_failed` 도 `inserted` 로 바뀐다(D-78). 바꾼 행이 있었으면 `true` — 기록하지 않은 발화(`record_history:
    /// false`), 이미 알린 발화(`inserted`, 또는 `insert_failed` 에 다시 `Failed`), 입력할 글이 없던 발화는 `false` 다.
    /// `utterance_id` 가 ULID 가 아니면 `Internal { code: "utterance_id" }`.
    pub async fn report_insert(
        &self,
        utterance_id: String,
        result: InsertResult,
    ) -> Result<bool, TalkloftError> {
        let id: talkloft_core::UtteranceId = utterance_id
            .parse()
            .map_err(|_| TalkloftError::internal("utterance_id"))?;
        self.blocking(move |host| session::report_insert(host, &id, result))
            .await
    }

    /// 미리보기 띠(D-75 사용자 결정 3)를 닫은 결과를 기록에 알린다. 결과에 띠(`DictationOutcome.preview`)가 있던 발화는
    /// `report_insert` 대신 이것을 부른다. 처리 끝의 `insert_unconfirmed` 를 `Inserted` 면 `inserted`, `Failed` 면
    /// `insert_failed`(D-78), `Discarded` 면 `cancelled`(결과 글은 남는다, D-52)로 바꾸고, `preview_ms`(띠를 연 뒤 닫기까지)와
    /// `preview_edit_count`(되돌린 조각 수)를 쓴다. 조각을 되돌렸으면 수정 로그(`preview_edit`)를 남긴다. 바꾼 행이
    /// 있었으면 `true` — 기록하지 않은 발화(`record_history: false`, 수정 로그도 없다)와 이미 알린 발화는 `false` 다.
    /// `Failed` 뒤 「입력하지 못한 받아쓰기 · 넣기」로 넣으면 `report_insert(Inserted)` 다. `utterance_id` 가 ULID 가
    /// 아니면 `Internal { code: "utterance_id" }`.
    pub async fn report_preview(
        &self,
        utterance_id: String,
        draft: Arc<PreviewDraft>,
        result: PreviewResult,
        preview_ms: u64,
    ) -> Result<bool, TalkloftError> {
        let id: talkloft_core::UtteranceId = utterance_id
            .parse()
            .map_err(|_| TalkloftError::internal("utterance_id"))?;
        self.blocking(move |host| preview::report(host, &id, &draft, result, preview_ms))
            .await
    }
}

/// 릴레이(D-74 「기기 쪽 설정과 화면」, [`crate::relay`]).
#[uniffi::export(async_runtime = "tokio")]
impl TalkloftCore {
    /// 기기 설정 `pipeline`: 처리 방식, 통합 처리에 쓸 릴레이, 연결한 릴레이 목록. 토큰은 싣지 않는다.
    pub fn pipeline_settings(&self) -> Result<PipelineSettingsView, TalkloftError> {
        relay::pipeline_settings(&self.host)
    }

    /// 릴레이에 연결한다: 연결 URI(`talkloft-relay:<판>:<토큰>:<주소>`, QR 로 읽은 글자)를 읽어 토큰은 `SecretStore` 의
    /// `relay-<relayId>` 에만 넣고, 설정에 `pipeline.relays.<relayId>`(주소, `keychain:relay-<relayId>`)와
    /// `pipeline.relay` 를 쓴다. `pipeline.mode` 는 바꾸지 않는다 — 「통합 처리로 받아쓰기」를 사람이 확인하면
    /// `set_setting("pipeline.mode", "integrated")` 로 쓴다. 거절: URI 꼴 `Config { relay_uri_scheme·relay_uri_version·
    /// relay_uri_newer·relay_uri_token·relay_uri_address }`, ID 꼴 `Config { relay_id }`, `http` 인데 루프백·사설망이 아닌
    /// 주소 등 설정 검증과 같은 규칙 `Config { invalid, "pipeline.relays.<id>.base_url" }`. 값은 받자마자 감싸고 남기지 않는다.
    pub async fn connect_relay(
        &self,
        relay_id: String,
        uri: String,
    ) -> Result<SettingsWriteResult, TalkloftError> {
        let uri = SecretString::from(uri);
        self.blocking(move |host| relay::connect(host, &relay_id, &uri))
            .await
    }

    /// 연결을 끊는다: 이 릴레이가 쓰이고 있으면 `pipeline.mode` 를 `steps` 로, `pipeline.relay`·`pipeline.relays.<id>` 를
    /// 지우고 토큰을 지운다. `deleted` 는 토큰이 있었는가다.
    pub async fn disconnect_relay(&self, relay_id: String) -> Result<ApiKeyDeleted, TalkloftError> {
        self.blocking(move |host| relay::disconnect(host, &relay_id))
            .await
    }

    /// 연결 확인(사람이 누를 때만, 규칙 11): 그 릴레이 토큰만 읽어 `/v1/info` 를 한 번 묻는다(시간 제한 10초). 실패는
    /// `Config { unknown_relay }`, `Auth { keychain:relay-<id> }`, `Network { kind }`(`invalid_address`·`unauthorized`·
    /// `connect`·`timeout`·`status`·`protocol`·`malformed`).
    pub async fn check_relay(&self, relay_id: String) -> Result<RelayCheckView, TalkloftError> {
        let runtime = self.runtime.handle().clone();
        self.blocking(move |host| relay::check(host, &runtime, &relay_id))
            .await
    }

    /// 통합 처리 전송 표시: 그 프로필(`profileId`, 없으면 기기 설정)로 받아쓰면 무엇이 어느 릴레이로 가는가. 통합 처리가
    /// 아니면 없다. `check` 에 그 화면을 연 때의 [`TalkloftCore::check_relay`] 결과를 넘기면 업스트림과 클라우드 회사를
    /// 채운다. 보안 저장소·네트워크를 쓰지 않는다. 없는 프로필은 `Config { no_profile }`.
    pub fn pipeline_disclosure(
        &self,
        profile_id: Option<String>,
        check: Option<RelayCheckView>,
    ) -> Result<Option<PipelineDisclosureView>, TalkloftError> {
        relay::disclosure(&self.host, profile_id.as_deref(), check)
    }
}

/// 설정 화면(D-75 작업 D, [`crate::screens`]): 원격 STT 연결 확인, 받아쓰기 언어, 기록, 진단 정보의 설정 사본.
#[uniffi::export(async_runtime = "tokio")]
impl TalkloftCore {
    /// 원격 STT 연결 확인(누를 때만, 규칙 11): `remote`(없으면 기기 `stt.remote`)의 제공자 키만 읽어 1초 무음을 그 종류의
    /// 전사 요청 하나로 보낸다(데스크톱 설정 화면과 같은 host `SttCheckRequest`). 결과는 코드다.
    pub async fn check_stt(&self, remote: Option<String>) -> Result<SttCheckView, TalkloftError> {
        let runtime = self.runtime.handle().clone();
        screens::check_stt(Arc::clone(&self.host), &runtime, remote).await
    }

    /// 받아쓰기 언어(사전 몫 `language`, D-76)와 고를 수 있는 팩.
    pub fn language_settings(&self) -> Result<LanguageSettingsView, TalkloftError> {
        Ok(screens::language_settings(
            &self.host.stored_settings()?.set,
        ))
    }

    /// 주 언어와 혼용 언어를 정한다. 주 언어가 바뀌면 혼용을 먼저 비운다 — 혼용은 주 언어 팩의 것만 쓸 수 있어 한 번에
    /// 바꾸면 중간 상태가 검증에 걸린다. 거절은 쓰기 경로의 `Config { invalid, "language.…" }`.
    pub async fn set_dictation_language(
        &self,
        primary: String,
        mixed: Vec<String>,
    ) -> Result<SettingsWriteResult, TalkloftError> {
        self.blocking(move |host| {
            let current = host.stored_settings()?.set;
            let (now, before_mixed) = current.language_choice(None);
            let before_mixed = before_mixed.to_vec();
            let mut last = None;
            if now != primary {
                // 없는 팩이면 아무것도 쓰지 않는다(혼용을 비운 채 남기지 않게).
                if talkloft_config::packs::find(&current.language_packs, &primary).is_none() {
                    return Err(TalkloftError::Config {
                        code: "invalid".to_owned(),
                        key_path: "language.primary".to_owned(),
                    });
                }
                let set_mixed = |values: &[String]| {
                    host.write_settings(Edit::Screen(Change::SetLanguageKey {
                        path: KeyPath::root().key("mixed"),
                        value: serde_json::json!(values),
                    }))
                };
                set_mixed(&[])?;
                match host.write_settings(Edit::Screen(Change::SetLanguageKey {
                    path: KeyPath::root().key("primary"),
                    value: serde_json::Value::String(primary),
                })) {
                    Ok(written) => last = Some(written),
                    Err(error) => {
                        // 주 언어를 쓰지 못했으면 비운 혼용을 되돌린다 — 사람이 고르지 않은 값이 남지 않게(D-27).
                        let _ = set_mixed(&before_mixed);
                        return Err(error.into());
                    }
                }
            }
            if last.is_none() || !mixed.is_empty() {
                last = Some(host.write_settings(Edit::Screen(Change::SetLanguageKey {
                    path: KeyPath::root().key("mixed"),
                    value: serde_json::json!(mixed),
                }))?);
            }
            Ok(views::write_result(&last.expect("한 번은 썼다").outcome))
        })
        .await
    }

    /// 최근 받아쓰기(새것부터, 많아야 500줄).
    pub async fn history(&self, limit: u32) -> Result<Vec<HistoryItemView>, TalkloftError> {
        self.blocking(move |host| screens::history(host, limit))
            .await
    }

    /// 한 발화. 없거나 지운 발화는 `None`, ULID 가 아니면 `Internal { utterance_id }`.
    pub async fn history_detail(
        &self,
        utterance_id: String,
    ) -> Result<Option<HistoryDetailView>, TalkloftError> {
        self.blocking(move |host| screens::history_detail(host, &utterance_id))
            .await
    }

    /// 기록에서 지운다(톰스톤). 지웠으면 `true`.
    pub async fn delete_history(&self, utterance_id: String) -> Result<bool, TalkloftError> {
        self.blocking(move |host| screens::delete_history(host, &utterance_id))
            .await
    }

    /// 사람이 고친 결과를 수정 로그(`history_edit`)에 더한다. 보이는 결과와 같으면 쓰지 않고 `false`.
    pub async fn save_correction(
        &self,
        utterance_id: String,
        text: Arc<SensitiveText>,
    ) -> Result<bool, TalkloftError> {
        self.blocking(move |host| screens::save_correction(host, &utterance_id, &text))
            .await
    }

    /// 진단 정보의 설정 사본(가림, 몫마다 한 파일). 판·로그 줄은 Kotlin 이 붙인다(D-75 「진단 정보 내보내기」).
    pub async fn diagnostics_settings(&self) -> Result<Vec<DiagnosticsFileView>, TalkloftError> {
        self.blocking(screens::diagnostics_settings).await
    }
}

impl TalkloftCore {
    async fn write(&self, change: Change) -> Result<SettingsWriteResult, TalkloftError> {
        self.blocking(move |host| {
            let written = host.write_settings(Edit::Screen(change))?;
            Ok(views::write_result(&written.outcome))
        })
        .await
    }

    async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Host) -> Result<T, TalkloftError> + Send + 'static,
    ) -> Result<T, TalkloftError> {
        let host = Arc::clone(&self.host);
        self.runtime
            .handle()
            .spawn_blocking(move || work(&host))
            .await?
    }

    #[cfg(test)]
    pub(crate) fn host(&self) -> &Host {
        &self.host
    }
}

/// 기기 설정 가운데 Android 에서 쓰지 않는 키(D-72 「저장소」): 단축키, 내용 디버그 모드(첫 판에 켜지 않는다),
/// 보관 오디오와 디버그 WAV(Android 첫 판에 없다, 오디오는 디스크에 쓰지 않는다).
const DESKTOP_ONLY_DEVICE_KEYS: [&str; 4] = [
    "hotkeys",
    "logging.content_debug_until",
    "history.keep_recent_audio",
    "history.keep_audio",
];

/// 프로필 본문 가운데 Android 가 쓰지 않는 칸: 전용 단축키, 출력 방식(D-72).
const DESKTOP_ONLY_PROFILE_KEYS: [&str; 2] = ["hotkey", "output"];

/// 프로필 본문 가운데 내용(프롬프트 사용자 층)이라 평범한 `String` 으로 받지 않는 칸. 고치는 겉면이 필요하면
/// `SensitiveText` 로 받는 메서드를 따로 둔다(D-75).
const CONTENT_PROFILE_KEYS: [&str; 1] = ["llm.instructions"];

fn device_key(dotted: &str) -> Result<KeyPath, TalkloftError> {
    let path = KeyPath::parse(dotted);
    if touches(&path, &DESKTOP_ONLY_DEVICE_KEYS) {
        return Err(TalkloftError::desktop_only(&path));
    }
    Ok(path)
}

fn profile_key(dotted: &str) -> Result<KeyPath, TalkloftError> {
    let path = KeyPath::parse(dotted);
    if touches(&path, &DESKTOP_ONLY_PROFILE_KEYS) {
        return Err(TalkloftError::desktop_only(&path));
    }
    if touches(&path, &CONTENT_PROFILE_KEYS) {
        return Err(TalkloftError::Config {
            code: "content_field".to_owned(),
            key_path: path.to_string(),
        });
    }
    Ok(path)
}

/// `path` 를 쓰거나 지우면 `keys` 의 칸 하나라도 바뀌는가: 그 칸이거나 그 아래(`hotkeys.record.keys`), 또는 그
/// 조상(`history` 를 통째로 지우면 `history.keep_recent_audio` 도 지워진다). 빈 경로(파일 최상위)는 여기서 보지 않고
/// 쓰기 경로가 `not_a_key` 로 거절한다.
fn touches(path: &KeyPath, keys: &[&str]) -> bool {
    !path.is_root()
        && keys.iter().any(|key| {
            let key = KeyPath::parse(key);
            starts_with(path, &key) || starts_with(&key, path)
        })
}

/// `path` 가 `prefix` 자신이거나 그 아래인가.
fn starts_with(path: &KeyPath, prefix: &KeyPath) -> bool {
    let (path, prefix) = (path.segments(), prefix.segments());
    path.len() >= prefix.len()
        && path
            .iter()
            .zip(prefix)
            .all(|(a, b)| matches!((a, b), (Segment::Key(a), Segment::Key(b)) if a == b))
}
