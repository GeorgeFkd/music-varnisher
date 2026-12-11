use std::path::Path;

use music_varnisher::backend::scanner::{FolderScan, scan};
use music_varnisher::types::{CalculatePlanRequest, ExecutePlanRequest, Plan};
use tauri::Emitter;

#[tauri::command]
async fn scan_music_folder(folder_path: String) -> Result<FolderScan, String> {
    tauri::async_runtime::spawn_blocking(move || {
        scan(Path::new(&folder_path)).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn calculate_plan(req: CalculatePlanRequest) -> Result<Plan, String> {
    tauri::async_runtime::spawn_blocking(move || music_varnisher::calculate_plan_impl(req))
        .await
        .map_err(|e| format!("Plan calculation task failed: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn execute_plan(app: tauri::AppHandle, req: ExecutePlanRequest) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        music_varnisher::execute_plan_impl(req, |progress| {
            let _ = app.emit("execute-progress", progress);
        })
    })
    .await
    .map_err(|e| format!("Plan execution task failed: {e}"))?
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn greet_from_rust(name: Option<String>) -> String {
    music_varnisher::hello_world(name.as_deref())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            Ok(())
        })
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            greet_from_rust,
            scan_music_folder,
            calculate_plan,
            execute_plan
        ])
        .run(tauri::generate_context!())
        .expect("error while building tauri application");
}
