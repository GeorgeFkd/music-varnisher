pub mod config;
pub mod covers;
pub mod lookup;
pub mod missing;
pub mod repair;
mod settings_file;
mod songs;
pub mod types;
pub mod videos;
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
            settings_file::check_tag_rule,
            lookup::look_up_album,
            lookup::look_up_cover,
            lookup::look_up_genres,
            lookup::look_up_lyrics,
            volume::measure_volume,
            volume::stop_measuring_volume,
            covers::load_cover,
            covers::inspect_image,
            videos::list_videos,
            videos::remove_video,
            videos::preview_replacement,
            videos::replace_video,
            missing::list_missing,
            missing::record_missing,
            missing::save_missing_genres,
            missing::save_missing_lyrics,
            missing::current_lyrics,
            missing::search_lyrics_again,
            missing::load_lyrics_text,
            missing::set_missing_state,
            missing::mark_instrumental,
            missing::remove_missing,
            repair::check_library,
            repair::check_library_folder,
            repair::copy_to_destination,
            repair::repair_in_place,
            config::load_config,
            config::save_config,
            settings_file::export_settings,
            settings_file::read_settings_file
        ])
        .run(tauri::generate_context!())
        .expect("error while building tauri application");
}
