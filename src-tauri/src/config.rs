//! Remembers the user's choices between runs, in a JSON file in the config folder of the OS:
//! - Linux: `~/.config/music-varnisher/config.json` (or under `$XDG_CONFIG_HOME`)
//! - macOS: `~/Library/Application Support/music-varnisher/config.json`
//! - Windows: `%APPDATA%\music-varnisher\config.json`

use crate::types::{AppConfig, LoadedConfig};
use music_varnisher::actions::name_shortener::default_noise_words;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use tauri::Manager;

fn config_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .config_dir()
        .map_err(|e| format!("Cannot find the config folder: {e}"))?;
    Ok(dir.join("music-varnisher").join("config.json"))
}

/// Ok(None) if nothing has been saved yet.
fn read_config(path: &Path) -> Result<Option<AppConfig>, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Cannot read the config file {path:?}: {e}")),
    };
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|e| format!("The config file {path:?} is not valid: {e}"))
}

/// Replaces the file in one step, so a crash can't leave a half written one behind.
fn write_config(path: &Path, config: &AppConfig) -> Result<(), String> {
    let describe = |e: std::io::Error| format!("Cannot save the config file {path:?}: {e}");
    let text = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(describe)?;
    }
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, text).map_err(describe)?;
    fs::rename(&temp, path).map_err(describe)
}

/// An unreadable file is reported inside the result, as the path is still worth showing.
#[tauri::command]
pub fn load_config(app: tauri::AppHandle) -> Result<LoadedConfig, String> {
    let path = config_path(&app)?;
    let (config, error) = match read_config(&path) {
        Ok(config) => (config, None),
        Err(e) => (None, Some(e)),
    };
    Ok(LoadedConfig {
        path: path.to_string_lossy().into_owned(),
        config,
        error,
        default_noise_words: default_noise_words(),
    })
}

/// Not async on purpose: such commands run one at a time, so the last change always wins.
#[tauri::command]
pub fn save_config(app: tauri::AppHandle, config: AppConfig) -> Result<(), String> {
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
            global: GlobalSettings {
                destination_folder: "/organized".to_owned(),
                plugins: vec![PluginConfig {
                    name: "album_lookup".to_owned(),
                    enabled: false,
                    options: vec![],
                }],
                noise_words: vec!["karaoke".to_owned()],
            },
        };
        write_config(&path, &config).unwrap();
        config.global.plugins[0].enabled = true;
        write_config(&path, &config).unwrap();

        let loaded = read_config(&path).unwrap().unwrap();
        assert_eq!(loaded.source_folder, "/music");
        assert_eq!(loaded.global.destination_folder, "/organized");
        assert!(loaded.global.plugins[0].enabled);
        assert_eq!(loaded.global.noise_words, ["karaoke"]);
        clean_up(&path);
    }

    #[test]
    fn config_from_before_noise_words_gets_the_default_ones() {
        let text = r#"{"sourceFolder":"/music","global":{"destinationFolder":"","plugins":[]}}"#;
        let config: AppConfig = serde_json::from_str(text).unwrap();
        assert_eq!(config.global.noise_words, default_noise_words());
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
