// Windows 릴리스 빌드는 콘솔 창 없이 뜬다. 그래서 콘솔 출력이 필요한 일은 CLI(`talkloft`)가 맡는다(D-21).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // 엔진 워커로 다시 띄운 호출이면 Tauri 를 띄우지 않고 워커로 돈다(workspace.md 「실행 파일」).
    if talkloft_engine::is_worker_invocation() {
        std::process::exit(talkloft_engine::run_worker());
    }
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running talkloft-app");
}
