pub mod commands;
pub mod config;
pub mod covers;
pub mod lookup;
pub mod repair;
mod settings_file;
pub mod types;
pub mod volume;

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
            commands::scan_music_folder,
            commands::calculate_plan,
            commands::remove_artist_from_tracks,
            commands::check_tag_rule,
            commands::execute_plan,
            lookup::look_up_album,
            lookup::look_up_cover,
            lookup::look_up_genres,
            lookup::look_up_lyrics,
            volume::measure_volume,
            volume::stop_measuring_volume,
            covers::load_cover,
            covers::inspect_image,
            repair::check_library,
            repair::check_library_folder,
            repair::create_repaired_copy,
            repair::repair_in_place,
            config::load_config,
            config::save_config,
            settings_file::export_settings,
            settings_file::read_settings_file
        ])
        .run(tauri::generate_context!())
        .expect("error while building tauri application");
}
