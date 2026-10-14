// Windows 릴리스 빌드는 콘솔 창 없이 뜬다. 그래서 콘솔 출력이 필요한 일은 CLI(`talkloft`)가 맡는다(D-21).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running talkloft-app");
}
