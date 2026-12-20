//! 설정 화면이 부르는 명령. 값을 만드는 일은 부모 모듈(Tauri 밖)이 하고, 여기는 대화 상자·`Services`·쥔 미리보기를
//! 잇는다. 설정 DB를 읽고 쓰는 일은 `busy_timeout`(최대 5초)까지 기다릴 수 있어 모두 [`blocking`] 으로 돌린다.
//!
//! 오류는 까닭 코드다([`CommandError`]). API 키 값은 받자마자 `SecretString` 으로 감싸고 로그·오류에 넣지 않는다.

use std::sync::Arc;
use talkloft_runtime::SecretError;

use jiff::tz::TimeZone;
use secrecy::SecretString;
use talkloft_runtime::settings::{Edit, LoadedSettings, pack_notice};
use talkloft_store::SettingsChangeId;
use tauri::State;

use super::language;
use super::llm::{self, KeyCheck, LocalServerProbe, ModelList};
use super::profiles::{self, InstalledAppView, ProfileEdit};
use super::stt::{self, RemoteCheck, SpeechEdit};
use super::{
    ApiKeyView, ChangeView, ExportPlan, ImportPrepared, ImportPreview, Pending, Saved, ScreenEdit,
    ScreenView, UndoPreview,
};
use crate::commands::{CommandError, CommandResult as Result, blocking, services};
use crate::shell::{Services, Shell};

fn stored(services: &Services) -> Result<LoadedSettings> {
    services
        .runtime
        .stored_settings()
        .map_err(CommandError::of_settings_read)
}

fn view(services: &Services) -> Result<ScreenView> {
    let loaded = stored(services)?;
    let mut view = super::screen_view(&loaded);
    let models = services.runtime.models();
    profiles::mark_model_ready(&mut view.profiles, &loaded.set, |model, file| {
        crate::model_setup::file_ready(models, model, file)
    });
    stt::mark_default_model_ready(&mut view.speech, &loaded.set, |model, file| {
        crate::model_setup::file_ready(models, model, file)
    });
    super::mark_catalog_downloaded(&mut view.stt, &loaded.set, |model, file| {
        crate::model_setup::file_ready(models, model, file)
    });
    let state = pack_notice::load(&services.runtime.paths().data_dir);
    language::mark_pack_changed(&mut view.pack_dictionary, &state);
    Ok(view)
}

fn keys(services: &Services) -> Result<Vec<ApiKeyView>> {
    Ok(super::api_key_status(
        &stored(services)?.set,
        services.runtime.secrets(),
    ))
}

fn write(services: &Services, edit: Edit) -> Result<Saved> {
    super::save(|e| services.write_settings(e), edit, || view(services))
}

/// 화면에 보일 지금 값. 다른 프로세스(CLI)가 방금 쓴 값도 보인다.
#[tauri::command]
#[specta::specta]
pub async fn settings_screen(shell: State<'_, Shell>) -> Result<ScreenView> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || view(&services)).await?
}

/// 칸 하나를 쓰기 경로로 저장한다. 검증에 실패하면 쓰지 않고 `rejected` 로 그 진단을 돌려준다.
#[tauri::command]
#[specta::specta]
pub async fn save_setting(shell: State<'_, Shell>, edit: ScreenEdit) -> Result<Saved> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let loaded = stored(&services)?;
        match super::change_for(&edit, &loaded, services.platform) {
            Ok(change) => write(&services, language::edit_for(change)),
            Err(errors) => Ok(Saved::Rejected { errors }),
        }
    })
    .await?
}

/// 이 실행에서 보일 언어 팩 판 알림(D-76 「팩 갱신 때 사용자가 고친 것 지키기」). 처음 부른 때 상태 파일과 견주어 정하고
/// 본 판을 적은 뒤, 앱을 끌 때까지(또는 「확인」까지) 같은 알림을 돌려준다 — 「받아쓰기 언어」를 언제 열어도 이 실행에서는
/// 보이고, 다음 실행에서는 다시 보이지 않는다.
static NOTICES: std::sync::Mutex<Option<Vec<language::PackNoticeView>>> =
    std::sync::Mutex::new(None);

#[tauri::command]
#[specta::specta]
pub async fn language_pack_notices(
    shell: State<'_, Shell>,
) -> Result<Vec<language::PackNoticeView>> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let mut cached = NOTICES.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(notices) = cached.as_ref() {
            return Ok(notices.clone());
        }
        let loaded = stored(&services)?;
        let data_dir = &services.runtime.paths().data_dir;
        let mut state = pack_notice::load(data_dir);
        let notices: Vec<language::PackNoticeView> = pack_notice::observe(&mut state, &loaded.set)
            .iter()
            .map(Into::into)
            .collect();
        // 상태 파일을 쓰지 못하면 다음 실행에 같은 알림이 한 번 더 보일 뿐이다. 이 실행의 알림은 그대로 보인다.
        if let Err(error) = pack_notice::save(data_dir, &state) {
            tracing::warn!(%error, "언어 팩 상태 파일을 쓰지 못했다");
        }
        *cached = Some(notices.clone());
        Ok(notices)
    })
    .await?
}

/// 알림 「확인」: 이 실행에서 그 팩의 알림을 더 보이지 않는다.
#[tauri::command]
#[specta::specta]
pub async fn dismiss_language_pack_notice(pack_id: String) -> Result<()> {
    let mut cached = NOTICES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(notices) = cached.as_mut() {
        notices.retain(|n| n.pack_id != pack_id);
    }
    Ok(())
}

/// 「팩 값이 바뀜」의 「그대로 두기」: 내 항목을 그대로 쓰고 표시를 치운다. 설정 DB 에는 쓰지 않는다(상태 파일만).
#[tauri::command]
#[specta::specta]
pub async fn keep_pack_override(
    shell: State<'_, Shell>,
    pack_id: String,
    kind: language::PackItemKindView,
    key: String,
) -> Result<ScreenView> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let data_dir = &services.runtime.paths().data_dir;
        let mut state = pack_notice::load(data_dir);
        if pack_notice::dismiss(&mut state, &pack_id, kind.into(), &key)
            && let Err(error) = pack_notice::save(data_dir, &state)
        {
            tracing::warn!(%error, "언어 팩 상태 파일을 쓰지 못했다");
        }
        view(&services)
    })
    .await?
}

/// 프로필 칸 하나를 쓰기 경로로 저장한다(config.md 「설정 화면: 프로필」). 검증에 실패하면 쓰지 않고 `rejected`.
#[tauri::command]
#[specta::specta]
pub async fn save_profile(shell: State<'_, Shell>, edit: ProfileEdit) -> Result<Saved> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let loaded = stored(&services)?;
        match profiles::profile_change(&edit, &loaded, services.platform) {
            Ok(change) => write(&services, Edit::Screen(change)),
            Err(errors) => Ok(Saved::Rejected { errors }),
        }
    })
    .await?
}

/// 「새로」·복제 작은 창의 「자세히」에 보일 `id`: 이 이름으로 지금 만들면 생길 `id`(config.md 「설정 화면: 프로필」).
#[tauri::command]
#[specta::specta]
pub async fn profile_id_for_name(shell: State<'_, Shell>, name: String) -> Result<String> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || Ok(profiles::made_profile_id(&stored(&services)?, name.trim()))).await?
}

/// 「음성 인식(STT) 방식」 칸 하나를 쓰기 경로로 저장한다(config.md 「설정 화면: 음성 인식(STT) 방식」, D-55). 원격
/// 서버 없이 원격 방식을 고르는 것 같은 화면 단계 오류와 검증 실패는 쓰지 않고 `rejected` 다.
#[tauri::command]
#[specta::specta]
pub async fn save_speech_setting(shell: State<'_, Shell>, edit: SpeechEdit) -> Result<Saved> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let loaded = stored(&services)?;
        match stt::speech_change(&edit, &loaded) {
            Ok(change) => write(&services, Edit::Screen(change)),
            Err(errors) => Ok(Saved::Rejected { errors }),
        }
    })
    .await?
}

/// 「연결 확인」: 저장된 원격 STT 설정으로 1초짜리 무음을 전사 요청 하나로 보낸다. 누를 때만 부른다(규칙 11).
/// `remote` 는 프로필 받아쓰기 탭의 원격 서버(프로필 `stt.remote`)이고, 없으면 기기 `stt.remote` 다. 키는 이때 보안
/// 저장소에서 그 제공자의 것만 읽는다. 요청은 host 의 `SttCheckRequest` 가 만든다(D-73).
#[tauri::command]
#[specta::specta]
pub async fn check_remote_stt(
    shell: State<'_, Shell>,
    remote: Option<String>,
) -> Result<RemoteCheck> {
    let services = Arc::clone(services(&shell)?);
    let request = blocking(move || {
        let loaded = stored(&services)?;
        Ok::<_, CommandError>(stt::check_request(
            &loaded.set,
            services.runtime.secrets(),
            remote.as_deref(),
        ))
    })
    .await??;
    Ok(stt::send_check(request).await)
}

/// 설치된 앱 목록(macOS 표준 폴더의 `.app`). 프로필 화면·7단계를 열 때 한 번 부른다. 로그에는 남기지 않는다.
#[tauri::command]
#[specta::specta]
pub async fn installed_apps() -> Result<Vec<InstalledAppView>> {
    blocking(|| {
        talkloft_platform::installed_apps()
            .into_iter()
            .map(InstalledAppView::from)
            .collect()
    })
    .await
}

/// 프로필이 고른 카탈로그 모델을 받는다. 진행은 `model-download` 이벤트로 온다. 다른 받기가 도는 중이면 오류다.
#[tauri::command]
#[specta::specta]
pub async fn start_profile_model_download(shell: State<'_, Shell>, id: String) -> Result<()> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let loaded = stored(&services)?;
        let (model, file) =
            profiles::profile_model(&loaded.set, &id).ok_or(CommandError::ExternalModel)?;
        services.start_download_of(model, file, true)
    })
    .await?
}

/// 모델 카드 「받기」(D-68 「기본 설정」, D-86): 그 카탈로그 모델 파일을 받고, 받아 검증한 뒤에야 `stt.default` 제공자의
/// 모델로 쓴다([`after_download`]). 누를 때는 쓰지 않는다 — 다른 파일을 받는 중이면 `model_download_busy`, 그 모델로
/// 바꿀 수 없으면 `rejected` 로 받지도 않는다. 진행은 `model-download` 이벤트로 온다.
#[tauri::command]
#[specta::specta]
pub async fn download_catalog_model(
    shell: State<'_, Shell>,
    id: String,
) -> Result<super::DownloadPickStart> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let loaded = stored(&services)?;
        let pick = match super::plan_download_pick(
            &id,
            &loaded,
            services.platform,
            services.running_download(),
        )? {
            Ok(pick) => pick,
            Err(errors) => return Ok(super::DownloadPickStart::Rejected { errors }),
        };
        let (model, file) = (pick.model, pick.file);
        // 받기를 시작하기 전에 둔다: 이미 받아 둔 파일이면 시작하자마자 끝날 수 있다. 받기가 거절되면 걷는다(경합으로
        // 확인과 시작 사이에 다른 곳이 받기를 시작한 드문 경우). 다른 파일의 받기가 끝나도 파일이 달라 꺼내지 않는다.
        *crate::shell::lock(&services.download_pick) = Some(pick);
        if let Err(error) = services.start_download_of(model, file, true) {
            crate::shell::lock(&services.download_pick).take();
            return Err(error);
        }
        Ok(super::DownloadPickStart::Started)
    })
    .await?
}

/// 받기 하나가 끝났을 때(셸의 받기 이벤트 처리, 받기 스레드에서): 그 파일을 고르려던 「받기」가 있으면 꺼내 마무리한다
/// ([`super::finish_download_pick`]). 실패·멈춤이면 아무것도 쓰지 않는다.
pub(crate) fn after_download(
    services: &Services,
    file: &talkloft_engine::catalog::ModelFile,
    event: &crate::model_setup::ModelDownload,
) {
    let Some(pick) =
        crate::shell::lock(&services.download_pick).take_if(|p| p.file.filename == file.filename)
    else {
        return;
    };
    let loaded = match stored(services) {
        Ok(loaded) => loaded,
        Err(error) => {
            tracing::warn!(
                ?error,
                "download pick: settings unreadable, model not switched"
            );
            return;
        }
    };
    match super::finish_download_pick(&pick, event, &loaded, services.platform, |e| {
        services.write_settings(e)
    }) {
        Ok(super::PickFinish::Wrote) => tracing::info!("download pick: model switched"),
        Ok(super::PickFinish::NotFinished) => tracing::info!("download pick: not finished, kept"),
        Ok(super::PickFinish::ChangedMeanwhile) => {
            tracing::info!("download pick: model changed meanwhile, kept")
        }
        Ok(super::PickFinish::Refused(errors)) => {
            tracing::warn!(errors = errors.len(), "download pick: refused, kept")
        }
        Err(error) => tracing::warn!(%error, "download pick: write failed, kept"),
    }
}

/// GGUF 파일을 고르게 하고 그 절대 경로를 `model_path` 로 저장한다(`model` 은 지운다). 고르지 않으면 `None`.
#[tauri::command]
#[specta::specta]
pub async fn pick_stt_model_file(
    app: tauri::AppHandle,
    shell: State<'_, Shell>,
) -> Result<Option<Saved>> {
    use tauri_plugin_dialog::DialogExt;
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let Some(picked) = app
            .dialog()
            .file()
            .set_title(crate::ui_language::Text::PickSttModel.get(crate::ui_language::current()))
            .add_filter(
                crate::ui_language::Text::FilterGguf.get(crate::ui_language::current()),
                &["gguf"],
            )
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        let path = picked
            .into_path()
            .map_err(|e| CommandError::PickedPath.logged(e))?;
        match super::model_file_change(&path) {
            Ok(change) => write(&services, Edit::Screen(change)).map(Some),
            Err(errors) => Ok(Some(Saved::Rejected { errors })),
        }
    })
    .await?
}

/// 내용 디버그 켜기(`hours`: 1·24)·끄기(`None`). 끝 시각을 쓰기 경로(`Edit::ContentDebug`)로 저장한다. 트레이와
/// 「문제 해결」 표시는 저장한 그 자리에서(`Services::write_settings` 뒤 `refresh_content_debug`) 따라간다.
#[tauri::command]
#[specta::specta]
pub async fn set_content_debug(shell: State<'_, Shell>, hours: Option<i32>) -> Result<Saved> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let change = super::content_debug_change(
            hours.map(i64::from),
            jiff::Timestamp::now(),
            &TimeZone::system(),
        )
        .map_err(|e| CommandError::Internal.logged(e))?;
        write(&services, Edit::ContentDebug(change))
    })
    .await?
}

/// LLM 제공자가 참조하는 API 키와 그 상태(있음·없음·읽지 못함). 보안 저장소를 읽으므로 화면 값과 따로 부른다.
#[tauri::command]
#[specta::specta]
pub async fn api_keys(shell: State<'_, Shell>) -> Result<Vec<ApiKeyView>> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || keys(&services)).await?
}

/// 키를 넣거나 지운 결과: 다시 읽은 키 상태와, 키를 다시 읽어 구성을 다시 만든 결과(`Runtime::reload`). 창 안에서 한
/// 일이라 토스트로 알리지 않으므로(config.md 「설정 창의 틀」) 화면이 키 줄 옆에 보인다.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, specta::Type)]
pub struct KeysChanged {
    pub keys: Vec<ApiKeyView>,
    /// 새 구성을 적용했는가. `false` 면 이전 구성을 계속 쓴다.
    pub applied: bool,
    /// 적용하지 못한 이유와 경고(몫·키 경로와 사유). 키 값은 싣지 않는다.
    pub messages: Vec<String>,
}

fn keys_changed(services: &Services) -> Result<KeysChanged> {
    let reloaded = services.reload_keys();
    Ok(KeysChanged {
        keys: keys(services)?,
        applied: reloaded.applied,
        messages: reloaded.messages,
    })
}

/// API 키를 넣거나 지우지 못한 까닭.
fn key_error(error: SecretError) -> CommandError {
    match error {
        SecretError::Reserved { .. } => CommandError::SecretNameReserved.logged(error),
        _ => CommandError::Keychain.logged(error),
    }
}

/// API 키를 보안 저장소의 `keychain:<name>` 에 넣고 키를 다시 읽는다.
#[tauri::command]
#[specta::specta]
pub async fn set_api_key(
    shell: State<'_, Shell>,
    name: String,
    key: String,
) -> Result<KeysChanged> {
    let key = SecretString::from(key);
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        services
            .runtime
            .secrets()
            .set_api_key(&name, key)
            .map_err(key_error)?;
        tracing::info!("api key stored");
        keys_changed(&services)
    })
    .await?
}

#[tauri::command]
#[specta::specta]
pub async fn delete_api_key(shell: State<'_, Shell>, name: String) -> Result<KeysChanged> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        services
            .runtime
            .secrets()
            .delete_api_key(&name)
            .map_err(key_error)?;
        tracing::info!("api key deleted");
        keys_changed(&services)
    })
    .await?
}

// --- 정리 방식(LLM) ---------------------------------------------------------------------------------

/// 「찾기」: Ollama(`localhost:11434`)와 LM Studio(`localhost:1234`)에 `GET /models` 를 한 번씩 보낸다. 누를 때만
/// 부른다(규칙 11). 응답한 서버의 모델 목록과, 응답하지 않은 서버의 이유 분류.
#[tauri::command]
#[specta::specta]
pub async fn find_local_llm_servers() -> Vec<LocalServerProbe> {
    llm::probe_servers(&llm::LOCAL_SERVER_CANDIDATES, llm::LIST_MODELS_TIMEOUT).await
}

/// 주소 하나의 모델 목록. 주소 칸을 저장한 뒤와 모델 칸을 열 때 부른다.
#[tauri::command]
#[specta::specta]
pub async fn local_llm_models(base_url: String) -> ModelList {
    llm::model_list(&base_url, llm::LIST_MODELS_TIMEOUT).await
}

/// 로컬 LLM 을 쓰기에 메모리가 권장 사양(24GB, D-46)보다 작은가. macOS 가 아니거나 읽지 못하면 `None`.
#[tauri::command]
#[specta::specta]
pub async fn llm_memory_below_recommended() -> Result<Option<bool>> {
    blocking(|| llm::below_llm_recommended(&crate::model_setup::device_spec())).await
}

/// 키 확인 결과와, 넣은 뒤 다시 읽은 키 상태.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, specta::Type)]
pub struct ApiKeyChecked {
    pub check: KeyCheck,
    pub keys: Vec<ApiKeyView>,
}

/// 첫 실행 안내의 API 키: `anthropic-fast` 의 모델로 짧은 정리 요청을 한 번 보내 키를 확인한 뒤, 결과와 상관없이
/// `keychain:<name>` 에 넣는다(onboarding.md 「정리 방식(LLM)」 — 네트워크가 없을 수 있다).
#[tauri::command]
#[specta::specta]
pub async fn store_and_check_api_key(
    shell: State<'_, Shell>,
    name: String,
    key: String,
) -> Result<ApiKeyChecked> {
    let key = SecretString::from(key);
    let services = Arc::clone(services(&shell)?);
    // 제공자 정의를 읽지 못해도 키는 저장한다(확인만 「확인하지 못함」).
    let provider = {
        let services = Arc::clone(&services);
        blocking(move || {
            stored(&services).map(|loaded| {
                loaded
                    .set
                    .config
                    .llm
                    .providers
                    .get(llm::API_PROVIDER)
                    .cloned()
            })
        })
        .await?
        .map_err(|error| tracing::warn!(?error, "settings unreadable; api key stored unchecked"))
    };
    let (check, keys) =
        llm::check_then_store(provider, key, llm::KEY_CHECK_TIMEOUT, |key| async move {
            blocking(move || {
                services
                    .runtime
                    .secrets()
                    .set_api_key(&name, key)
                    .map_err(key_error)?;
                tracing::info!("api key stored");
                services.reload_keys();
                keys(&services)
            })
            .await?
        })
        .await?;
    Ok(ApiKeyChecked { check, keys })
}

/// 「찾기」로 못 찾았을 때의 설치 안내를 기본 브라우저로 연다. 화면은 어느 서버인지만 넘기고 주소는 고정이다.
#[tauri::command]
#[specta::specta]
pub async fn open_local_server_install(server: llm::LocalServerInstall) -> Result<()> {
    blocking(move || {
        talkloft_platform::permissions::open_url(server.url())
            .map_err(|e| CommandError::OpenLink.logged(e))
    })
    .await?
}

// --- 가져오기·내보내기·되돌리기 --------------------------------------------------------------------

/// 가져올 파일(`folder` 면 폴더)을 고르게 하고, 지금 저장된 값에 얹어 검증한 미리보기를 만든다. 쓰지 않는다. 고르지
/// 않으면 `None`.
#[tauri::command]
#[specta::specta]
pub async fn prepare_settings_import(
    app: tauri::AppHandle,
    shell: State<'_, Shell>,
    pending: State<'_, Pending>,
    folder: bool,
    merge: bool,
) -> Result<Option<ImportPrepared>> {
    use tauri_plugin_dialog::DialogExt;
    let services = Arc::clone(services(&shell)?);
    let prepared = blocking(move || -> Result<Option<_>> {
        let picker = app
            .dialog()
            .file()
            .set_title(crate::ui_language::Text::PickImport.get(crate::ui_language::current()));
        let picked = if folder {
            picker.blocking_pick_folder().map(|p| vec![p])
        } else {
            picker
                .add_filter(
                    crate::ui_language::Text::FilterSettings.get(crate::ui_language::current()),
                    &["yaml", "md"],
                )
                .blocking_pick_files()
        };
        let Some(picked) = picked else {
            return Ok(None);
        };
        let paths = picked
            .into_iter()
            .map(|p| {
                p.into_path()
                    .map_err(|e| CommandError::PickedPath.logged(e))
            })
            .collect::<Result<Vec<_>>>()?;
        let stored = stored(&services)?;
        Ok(Some(super::prepare_import(
            &paths,
            merge,
            &stored.settings,
            services.platform,
        )))
    })
    .await??;
    Ok(prepared.map(|prepared| match prepared {
        Ok(imported) => ImportPrepared::Ready(ImportPreview {
            parts: super::preview_view(&imported.preview),
            warnings: super::lines(&imported.warnings),
            merge,
            token: pending.hold_import(imported.change),
        }),
        Err(rejected) => ImportPrepared::Rejected {
            messages: rejected.messages,
            errors: rejected.errors,
        },
    }))
}

/// 미리보기를 확인하면 쓴다. 쓰기 경로가 지금 행을 다시 읽어 얹으므로 그사이 CLI 가 쓴 값을 덮어 잃지 않는다.
#[tauri::command]
#[specta::specta]
pub async fn apply_settings_import(
    shell: State<'_, Shell>,
    pending: State<'_, Pending>,
    token: u32,
) -> Result<Saved> {
    let change = pending.take_import(token).ok_or(CommandError::Expired)?;
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let saved = write(&services, Edit::Import(change));
        tracing::info!(
            written = matches!(saved, Ok(Saved::Saved { .. })),
            "settings imported"
        );
        saved
    })
    .await?
}

/// 변경 기록(가져오기·에이전트 적용·플레이그라운드 저장·되돌리기), 새 것부터.
#[tauri::command]
#[specta::specta]
pub async fn settings_history(shell: State<'_, Shell>) -> Result<Vec<ChangeView>> {
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let changes = services
            .runtime
            .settings_changes(talkloft_store::SETTINGS_CHANGE_KEEP)
            .map_err(CommandError::of_settings_read)?;
        let tz = TimeZone::system();
        Ok(changes.iter().map(|c| super::change_view(c, &tz)).collect())
    })
    .await?
}

fn change_id(id: &str) -> Result<SettingsChangeId> {
    id.parse().map_err(|_| CommandError::ChangeNotFound)
}

/// 되돌리기 미리보기. 되돌리면 검증에 실패하면 `errors` 가 있고 되돌릴 수 없다. 확인은 돌려준 `token` 으로 한다.
#[tauri::command]
#[specta::specta]
pub async fn prepare_settings_undo(
    shell: State<'_, Shell>,
    pending: State<'_, Pending>,
    id: String,
) -> Result<UndoPreview> {
    let services = Arc::clone(services(&shell)?);
    let preview = blocking(move || {
        let id = change_id(&id)?;
        let record = services
            .runtime
            .settings_change(&id)
            .map_err(CommandError::of_settings_read)?
            .ok_or(CommandError::ChangeNotFound)?;
        super::undo_preview_view(
            &stored(&services)?.settings,
            record,
            services.platform,
            &TimeZone::system(),
        )
        .map(|preview| (id, preview))
    })
    .await??;
    let (id, preview) = preview;
    Ok(UndoPreview {
        token: pending.hold_undo(id),
        ..preview
    })
}

/// 미리보기를 확인하면 되돌린다. 쓰기 경로가 지금 행을 다시 읽고 검증하므로 그사이 바뀐 것이 있으면 거기서 거부된다.
#[tauri::command]
#[specta::specta]
pub async fn apply_settings_undo(
    shell: State<'_, Shell>,
    pending: State<'_, Pending>,
    token: u32,
) -> Result<Saved> {
    let id = pending.take_undo(token).ok_or(CommandError::Expired)?;
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let saved = write(&services, Edit::Undo(id));
        tracing::info!(
            written = matches!(saved, Ok(Saved::Saved { .. })),
            "settings change undone"
        );
        saved
    })
    .await?
}

/// 내보낼 폴더를 고르게 하고, 쓸 파일과 같은 이름 파일이 있는지 보인다. 쓰지 않는다. 고르지 않으면 `None`.
#[tauri::command]
#[specta::specta]
pub async fn prepare_settings_export(
    app: tauri::AppHandle,
    shell: State<'_, Shell>,
    pending: State<'_, Pending>,
    parts: Vec<String>,
) -> Result<Option<ExportPlan>> {
    use tauri_plugin_dialog::DialogExt;
    let parts = super::parts_named(&parts).map_err(|e| CommandError::Internal.logged(e))?;
    let services = Arc::clone(services(&shell)?);
    let picked = blocking(move || -> Result<Option<_>> {
        let Some(folder) = app
            .dialog()
            .file()
            .set_title(
                crate::ui_language::Text::PickExportFolder.get(crate::ui_language::current()),
            )
            .blocking_pick_folder()
        else {
            return Ok(None);
        };
        let folder = folder
            .into_path()
            .map_err(|e| CommandError::PickedPath.logged(e))?;
        let files = super::export_files(&stored(&services)?.settings, &parts, services.platform);
        let targets = super::export_targets(&folder, &files);
        Ok(Some((folder, parts, targets)))
    })
    .await??;
    Ok(picked.map(|(folder, parts, files)| ExportPlan {
        folder: folder.display().to_string(),
        files,
        token: pending.hold_export(folder, parts),
    }))
}

/// 고른 폴더에 쓴다. 같은 이름 파일은 `overwrite`(화면에서 보고 승인한 이름)만 덮어쓴다. 쓴 파일.
#[tauri::command]
#[specta::specta]
pub async fn apply_settings_export(
    shell: State<'_, Shell>,
    pending: State<'_, Pending>,
    token: u32,
    overwrite: Vec<String>,
) -> Result<Vec<String>> {
    let (folder, parts) = pending.take_export(token).ok_or(CommandError::Expired)?;
    let services = Arc::clone(services(&shell)?);
    blocking(move || {
        let files = super::export_files(&stored(&services)?.settings, &parts, services.platform);
        let written = super::write_export(&folder, &files, &overwrite)?;
        tracing::info!(files = written.len(), "settings exported");
        Ok(written)
    })
    .await?
}
