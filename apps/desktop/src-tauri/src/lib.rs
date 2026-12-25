//! 데스크톱 앱 셸(`talkloft-app`). runtime·platform·core 를 이어 받아쓰기를 끝까지 돌린다.
//!
//! - [`dictation`]: 받아쓰기 흐름. OS·Tauri 는 trait 뒤에 있어 가짜로 시험한다.
//! - [`shell`]: Tauri 쪽 조립 — 실제 포트, 녹음 알약 창, 트레이, 설정 DB 감시, 준비 상태.
//! - [`settings_db`]: 시작할 때 설정 DB를 읽지 못했을 때의 선택지(초기화, YAML 가져오기, 진단 정보).
//! - [`settings_screen`]: 1단계 설정 화면(칸마다 쓰기 경로로 저장, 가져오기·내보내기·되돌리기, API 키, 내용 디버그 버튼).
//! - [`commands`], [`events`]: 화면(React)과 주고받는 것. 타입은 [`specta_builder`] 가 `ui/src/bindings.ts` 로 낸다.

pub mod about;
pub mod commands;
pub mod content_debug;
pub mod default_profile_name;
pub mod diagnostics;
pub mod dictation;
pub mod events;
pub mod history;
pub mod media;
pub mod model_setup;
pub mod onboarding;
pub mod playground;
pub mod readiness;
pub mod relay;
pub mod reload;
pub mod settings_db;
pub mod settings_screen;
pub mod shell;
pub mod stats;
pub mod sync;
pub mod ui_language;
pub mod updater;

use tauri::{Manager, RunEvent};
use tauri_specta::{Builder, collect_commands, collect_events};

/// 커밋하는 TypeScript 파일. CI 가 다시 만들어 커밋본과 같은지 본다(workspace.md 「데스크톱 UI」).
pub const BINDINGS_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../ui/src/bindings.ts");

/// 명령과 이벤트 목록. 앱과 `examples/export_bindings.rs` 가 같은 것을 쓴다.
pub fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            commands::startup_error,
            commands::ui_language,
            commands::readiness,
            commands::pill_state,
            commands::pill_transcript,
            commands::pill_toggle_preview,
            commands::pill_finish,
            commands::preview_panel_state,
            commands::preview_view,
            commands::preview_sync,
            commands::preview_submit,
            commands::preview_cancel,
            commands::preview_stop,
            commands::preview_reclean,
            commands::preview_voice_start,
            commands::preview_voice_stop,
            commands::preview_chord,
            commands::preview_voice_retry,
            commands::preview_editor_focused,
            commands::preview_key_trace,
            commands::recent_history,
            commands::search_history,
            commands::attention_count,
            commands::history_keys,
            commands::stats_report,
            commands::dictionary_rule_hits,
            commands::copy_history_result,
            commands::history_detail,
            commands::save_correction,
            commands::fix_last,
            commands::onboarding_state,
            commands::record_onboarding_step,
            commands::complete_onboarding,
            commands::restart_onboarding,
            commands::save_onboarding_pick,
            commands::permission_status,
            commands::request_microphone,
            commands::open_permission_settings,
            commands::retry_hotkeys,
            commands::restart_app,
            commands::input_devices,
            commands::start_level_preview,
            commands::stop_level_preview,
            commands::model_status,
            commands::start_model_download,
            commands::cancel_model_download,
            commands::practice_info,
            commands::record_hotkey,
            commands::cancel_hotkey_recording,
            commands::settings_unreadable,
            commands::reset_settings,
            commands::import_settings,
            commands::content_debug_status,
            commands::diagnostics_preview,
            commands::export_diagnostics,
            settings_screen::commands::settings_screen,
            settings_screen::commands::save_setting,
            settings_screen::commands::language_pack_notices,
            settings_screen::commands::dismiss_language_pack_notice,
            settings_screen::commands::keep_pack_override,
            settings_screen::commands::pick_stt_model_file,
            settings_screen::commands::set_content_debug,
            settings_screen::commands::api_keys,
            settings_screen::commands::set_api_key,
            settings_screen::commands::delete_api_key,
            settings_screen::commands::save_profile,
            settings_screen::commands::profile_id_for_name,
            settings_screen::commands::save_speech_setting,
            settings_screen::commands::check_remote_stt,
            settings_screen::commands::installed_apps,
            settings_screen::commands::start_profile_model_download,
            settings_screen::commands::download_catalog_model,
            settings_screen::commands::find_local_llm_servers,
            settings_screen::commands::local_llm_models,
            settings_screen::commands::llm_memory_below_recommended,
            settings_screen::commands::store_and_check_api_key,
            settings_screen::commands::open_local_server_install,
            settings_screen::commands::prepare_settings_import,
            settings_screen::commands::apply_settings_import,
            settings_screen::commands::settings_history,
            settings_screen::commands::prepare_settings_undo,
            settings_screen::commands::apply_settings_undo,
            settings_screen::commands::prepare_settings_export,
            settings_screen::commands::apply_settings_export,
            playground::playground_start,
            playground::playground_utterances,
            playground::playground_estimate,
            playground::playground_prompt,
            playground::playground_run,
            playground::playground_record_start,
            playground::playground_record_stop,
            playground::playground_record_discard,
            playground::playground_save_check_plan,
            playground::playground_save_check,
            playground::playground_save,
            sync::sync_status,
            sync::sync_now,
            sync::sync_connect,
            sync::sync_leave_flow,
            sync::sync_preview_first,
            sync::sync_first,
            sync::sync_set_scope,
            sync::sync_set_recovery,
            sync::sync_link_code,
            sync::sync_copy_link_code,
            sync::sync_devices,
            sync::sync_revoke,
            sync::sync_rotate_key,
            sync::sync_recover_key,
            sync::sync_connect_recovery,
            sync::sync_disconnect,
            sync::sync_relay_offer,
            sync::sync_use_relay,
            sync::sync_shared_relays,
            sync::sync_relay_in_use,
            relay::relay_screen,
            relay::relay_connect,
            relay::relay_check,
            relay::relay_disconnect,
            about::about_view,
            about::license_notice,
            updater::update_status,
            updater::update_check,
            updater::update_restart,
        ])
        .events(collect_events![
            events::PillState,
            events::PillTranscriptChanged,
            events::PreviewPanelState,
            events::PreviewPanelChanged,
            events::AudioLevels,
            events::DictationFinished,
            events::Navigate,
            events::ReadinessChanged,
            events::ConfigReloaded,
            events::PlaygroundRecordingEnded,
            model_setup::ModelDownload,
            content_debug::ContentDebugStatus,
            ui_language::UiLanguageChanged,
            sync::SyncChanged,
            updater::UpdateChanged,
        ])
        // 설정 창 경로. 화면 라우터가 이 값을 쓴다(`events::route`).
        .constant("ROUTES", events::route::ROUTES)
        .constant("PLAYGROUND_RECORD_LIMIT_S", playground::RECORD_LIMIT_S)
}

/// TypeScript 바인딩 내용. 생성 파일의 머리말은 사람이 고치지 않게 알린다.
pub fn export_bindings(path: &str) -> Result<(), String> {
    specta_builder()
        .export(
            specta_typescript::Typescript::default()
                .header("// 이 파일은 `cargo run -p talkloft-app --example export_bindings` 가 만든다. 손으로 고치지 않는다.\n// @ts-nocheck"),
            path,
        )
        .map_err(|e| e.to_string())
}

pub fn run() {
    let builder = specta_builder();
    // 업데이터는 Rust 쪽 API 만 쓴다(`updater`). 화면에는 capability 권한을 열지 않는다.
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build());
    // Secure Input 대체 등록(`shell::secure_input`). 화면에서는 쓰지 않아 권한(capabilities)을 열지 않는다.
    #[cfg(target_os = "macos")]
    let app = app.plugin(tauri_plugin_global_shortcut::Builder::new().build());
    // macOS 만 아래에서 `app` 을 고친다(`set_activation_policy`).
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut app = app
        .manage(shell::Shell::default())
        .manage(settings_screen::Pending::default())
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app);
            shell::start(app.handle());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building talkloft-app");
    // `setup` 이 아니라 여기서 건다: `setup` 은 tao 가 실행 직후 정책을 적용한 뒤에 돌아 그 사이 Dock 아이콘이 보인다
    // (`shell::windows::ACTIVATION_POLICY`).
    #[cfg(target_os = "macos")]
    app.set_activation_policy(shell::windows::ACTIVATION_POLICY);
    app.run(|app, event| match event {
        // 설정 창을 닫아도 트레이 앱으로 계속 돈다. 끝내는 것은 트레이 「종료」(`exit(0)`, 코드가 있다)뿐이다.
        RunEvent::ExitRequested {
            code: None, api, ..
        } => api.prevent_exit(),
        // 트레이 「종료」·`restart` 모두 여기를 지난다. 로그 가드를 버려 남은 줄을 쓰고 닫는다 — 프로세스가
        // 끝나며 버려지지 않은 가드는 마지막 줄을 잃는다.
        RunEvent::Exit => {
            // 열린 미리보기 패널의 발화를 `Esc` 처럼 남긴다(D-52). 기록을 잠깐만 기다린다.
            if let Ok(services) = app.state::<shell::Shell>().services() {
                tauri::async_runtime::block_on(
                    services
                        .dictation
                        .close_preview_on_exit(std::time::Duration::from_secs(1)),
                );
            }
            // 녹음 중에 끝내도 멈춘 미디어·낮춘 볼륨을 되돌린다(D-89). 되돌릴 것이 없으면 바로 끝난다.
            if let Ok(services) = app.state::<shell::Shell>().services() {
                services.media.finish(std::time::Duration::from_secs(3));
            }
            // 받아 둔 업데이트를 설치한다(다음 시작부터 새 판, distribution.md 「자동 업데이트」). 받을 때 확인한 서명을
            // 설치 직전에 한 번 더 확인한다. 실패하면 지금 판이 그대로 남고, 까닭은 다음 실행의 「정보」가 보인다.
            if let Ok(services) = app.state::<shell::Shell>().services() {
                let _ = services.updater.install_pending();
            }
            if let Some(logging) = shell::lock(&app.state::<shell::Shell>().logging).take() {
                tracing::info!("app exiting");
                drop(logging);
            }
        }
        // 이미 도는 앱을 Finder·Spotlight 로 다시 열면 설정 창을 띄운다(`shell::windows::reopen`).
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => shell::windows::reopen(app),
        // 설정 창이 닫히면 플레이그라운드 녹음을 버린다(D-69 「떠나면 버림」). 화면도 떠날 때 버리지만 창이 그냥
        // 사라지는 길(앱 재시작 등)에서도 메모리에 남지 않게.
        RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::Destroyed,
            ..
        } if label == shell::windows::MAIN => {
            if let Ok(services) = app.state::<shell::Shell>().services() {
                // 마이크를 닫는 동안(정상 수 ms) 메인 스레드를 막지 않는다.
                let mic = std::sync::Arc::clone(&services.playground_mic);
                tauri::async_runtime::spawn_blocking(move || mic.discard());
            }
        }
        _ => {}
    });
}
