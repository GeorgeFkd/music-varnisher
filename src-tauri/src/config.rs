//! Remembers the user's choices between runs, in a JSON file in the config folder of the OS:
//! - Linux: `~/.config/music-varnisher/config.json` (or under `$XDG_CONFIG_HOME`)
//! - macOS: `~/Library/Application Support/music-varnisher/config.json`
//! - Windows: `%APPDATA%\music-varnisher\config.json`

use crate::types::{AppConfig, LoadedConfig};
use music_varnisher::actions::name_shortener::default_noise_words;
use music_varnisher::message::{Message, raw};
use music_varnisher::msg;
use music_varnisher::paths::write_atomically;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use tauri::Manager;

fn config_path(app: &tauri::AppHandle) -> Result<PathBuf, Message> {
    let dir = app
        .path()
        .config_dir()
        .map_err(|e| msg!("backend.config.noConfigFolder", reason = raw(e)))?;
    Ok(dir.join("music-varnisher").join("config.json"))
}

/// Not next to the config, as it can be deleted at any time without losing settings.
fn default_album_cache_path(app: &tauri::AppHandle) -> Result<String, Message> {
    let dir = app
        .path()
        .cache_dir()
        .map_err(|e| msg!("backend.config.noCacheFolder", reason = raw(e)))?;
    let path = dir.join("music-varnisher").join("album-lookups.json");
    Ok(path.to_string_lossy().into_owned())
}

/// Unlike the cache, this can't be created again.
fn default_official_videos_path(app: &tauri::AppHandle) -> Result<String, Message> {
    let dir = app
        .path()
        .data_dir()
        .map_err(|e| msg!("backend.config.noDataFolder", reason = raw(e)))?;
    let path = dir.join("music-varnisher").join("official-videos.json");
    Ok(path.to_string_lossy().into_owned())
}

/// Ok(None) if nothing has been saved yet.
fn read_config(path: &Path) -> Result<Option<AppConfig>, Message> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(msg!(
                "backend.config.cannotRead",
                path = path,
                reason = raw(e)
            ));
        }
    };
    let mut config: AppConfig = serde_json::from_str(&text)
        .map_err(|e| msg!("backend.config.invalid", path = path, reason = raw(e)))?;
    if config.source_folder.is_empty() {
        config.source_folder = std::mem::take(&mut config.repair_library_folder);
    }
    Ok(Some(config))
}

fn write_config(path: &Path, config: &AppConfig) -> Result<(), Message> {
    let describe =
        |e: std::io::Error| msg!("backend.config.cannotSave", path = path, reason = raw(e));
    let text = serde_json::to_string_pretty(config).map_err(|e| describe(e.into()))?;
    write_atomically(path, &text).map_err(describe)
}

/// An unreadable file is reported inside the result, as the path is still worth showing.
#[tauri::command]
pub fn load_config(app: tauri::AppHandle) -> Result<LoadedConfig, Message> {
    let path = config_path(&app)?;
    let (config, error) = match read_config(&path) {
        Ok(config) => (config, None),
        Err(e) => (None, Some(e)),
    };
    let album_cache_file = match &config {
        Some(config) if !config.album_cache_file.trim().is_empty() => {
            config.album_cache_file.clone()
        }
        _ => default_album_cache_path(&app)?,
    };
    let official_videos_file = match &config {
        Some(config) if !config.official_videos_file.trim().is_empty() => {
            config.official_videos_file.clone()
        }
        _ => default_official_videos_path(&app)?,
    };
    Ok(LoadedConfig {
        path: path.to_string_lossy().into_owned(),
        config,
        error,
        default_noise_words: default_noise_words(),
        album_cache_file,
        official_videos_file,
    })
}

/// Not async on purpose: such commands run one at a time, so the last change always wins.
#[tauri::command]
pub fn save_config(app: tauri::AppHandle, config: AppConfig) -> Result<(), Message> {
    write_config(&config_path(&app)?, &config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{GlobalSettings, PluginConfig};

    fn temp_config_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("varnisher-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("nested").join("config.json")
    }

    fn clean_up(path: &Path) {
        fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn saved_config_is_read_back() {
        let path = temp_config_path("roundtrip");
        let mut config = AppConfig {
            source_folder: "/music".to_owned(),
            repair_library_folder: String::new(),
            in_place: true,
            album_cache_file: String::new(),
            official_videos_file: String::new(),
            language: "el".to_owned(),
            global: GlobalSettings {
                destination_folder: "/organized".to_owned(),
                plugins: vec![PluginConfig {
                    name: "album_lookup".to_owned(),
                    enabled: false,
                    options: vec![],
                }],
                noise_words: vec!["karaoke".to_owned()],
                tag_rules: vec![music_varnisher::backend::tag_rules::TagRule {
                    frame: "COMM".to_owned(),
                    pattern: "youtube".to_owned(),
                }],
                genre_min_votes: 4,
            },
        };
        write_config(&path, &config).unwrap();
        config.global.plugins[0].enabled = true;
        write_config(&path, &config).unwrap();

        let loaded = read_config(&path).unwrap().unwrap();
        assert_eq!(loaded.source_folder, "/music");
        assert_eq!(loaded.language, "el");
        assert!(loaded.in_place);
        assert_eq!(loaded.global.destination_folder, "/organized");
        assert!(loaded.global.plugins[0].enabled);
        assert_eq!(loaded.global.noise_words, ["karaoke"]);
        assert_eq!(loaded.global.tag_rules, config.global.tag_rules);
        assert_eq!(loaded.global.genre_min_votes, 4);
        clean_up(&path);
    }

    #[test]
    fn config_from_before_noise_words_gets_the_default_ones() {
        let text = r#"{"sourceFolder":"/music","global":{"destinationFolder":"","plugins":[]}}"#;
        let config: AppConfig = serde_json::from_str(text).unwrap();
        assert_eq!(config.global.noise_words, default_noise_words());
    }

    #[test]
    fn config_with_the_folder_of_the_old_repair_page_is_read() {
        let path = temp_config_path("repair");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        for (source, expected) in [("", "/old"), ("/music", "/music")] {
            let text = format!(
                r#"{{"sourceFolder":"{source}","repairLibraryFolder":"/old",
                "repairDestinationFolder":"/copies","repairUniformNames":true,
                "repairInPlace":true,"global":{{"destinationFolder":"","plugins":[]}}}}"#
            );
            fs::write(&path, text).unwrap();
            let config = read_config(&path).unwrap().unwrap();
            assert_eq!(config.source_folder, expected);
            assert!(config.in_place);
        }
        clean_up(&path);
    }

    #[test]
    fn missing_config_is_not_an_error() {
        assert!(read_config(&temp_config_path("missing")).unwrap().is_none());
    }

    #[test]
    fn invalid_config_is_an_error() {
        let path = temp_config_path("invalid");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{ not json").unwrap();
        assert!(read_config(&path).is_err());
        clean_up(&path);
    }
}
