//! Settings in a file that can be moved to another computer, unlike the config file, which has
//! folders of this one. Every part can be missing, and is left as it is when importing then.

use music_varnisher::backend::tag_rules::{TagRule, TagRules, check_rule};
use music_varnisher::message::{Message, raw};
use music_varnisher::msg;
use music_varnisher::paths::write_atomically;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_GENRE_VOTES: i32 = 100;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SettingsFile {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_settings: Option<LibrarySettings>,
    /// From older versions, which had a second page. Only read.
    #[serde(skip_serializing)]
    pub repair_settings: Option<RepairSettings>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<SharedSettings>,
}

/// The options of the Library page
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LibrarySettings {
    /// Whether each action is enabled, by the name of its plugin
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actions: Option<BTreeMap<String, bool>>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RepairSettings {
    pub artist_album_folders: Option<bool>,
}

/// The Settings page
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SharedSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub noise_words: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag_rules: Option<Vec<TagRule>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub genre_min_votes: Option<i32>,
}

impl SettingsFile {
    fn is_empty(&self) -> bool {
        let library = self.library_settings.clone().unwrap_or_default();
        let has_actions = library.actions.is_some_and(|a| !a.is_empty());
        !has_actions && self.settings.clone().unwrap_or_default() == SharedSettings::default()
    }
}

/// Checks a rule of the user, before it is saved.
#[tauri::command]
pub fn check_tag_rule(rule: TagRule) -> Result<(), Message> {
    check_rule(&rule)
}

#[tauri::command]
pub fn export_settings(path: PathBuf, settings: SettingsFile) -> Result<(), Message> {
    let describe =
        |e: std::io::Error| msg!("backend.config.cannotSave", path = &path, reason = raw(e));
    let text = serde_json::to_string_pretty(&settings).map_err(|e| describe(e.into()))?;
    write_atomically(&path, text + "\n").map_err(describe)
}

/// Only reads and checks the file. The UI applies it.
#[tauri::command]
pub fn read_settings_file(path: PathBuf) -> Result<SettingsFile, Message> {
    read(&path)
}

fn read(path: &Path) -> Result<SettingsFile, Message> {
    let text = fs::read_to_string(path)
        .map_err(|e| msg!("backend.error.cannotRead", path = path, reason = raw(e)))?;
    // Some editors on Windows add a mark at the start
    let mut file: SettingsFile = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| {
            msg!(
                "backend.error.invalidSettings",
                path = path,
                reason = raw(e)
            )
        })?;
    let old = file.repair_settings.take().unwrap_or_default();
    if let Some(is_on) = old.artist_album_folders {
        let library = file.library_settings.get_or_insert_default();
        let actions = library.actions.get_or_insert_default();
        actions
            .entry("artist_album_folders".to_owned())
            .or_insert(is_on);
    }
    if file.is_empty() {
        return Err(msg!("backend.error.noSettings", path = path));
    }
    if let Some(settings) = &mut file.settings {
        if let Some(rules) = &settings.tag_rules {
            TagRules::compile(rules)?;
        }
        if let Some(words) = &mut settings.noise_words {
            *words = cleaned_words(words);
        }
        if let Some(votes) = &mut settings.genre_min_votes {
            *votes = (*votes).clamp(0, MAX_GENRE_VOTES);
        }
    }
    Ok(file)
}

/// The same as when they are typed in: lower case, each one once, and none without letters.
fn cleaned_words(words: &[String]) -> Vec<String> {
    let mut cleaned: Vec<String> = Vec::new();
    for word in words {
        let word = word.trim().to_lowercase();
        if word.chars().any(char::is_alphanumeric) && !cleaned.contains(&word) {
            cleaned.push(word);
        }
    }
    cleaned
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_text(test: &str, text: &str) -> Result<SettingsFile, Message> {
        let path = std::env::temp_dir().join(format!("varnisher-{test}-{}", std::process::id()));
        fs::write(&path, text).unwrap();
        let result = read(&path);
        fs::remove_file(&path).unwrap();
        result
    }

    #[test]
    fn exported_settings_are_read_back() {
        let dir = std::env::temp_dir().join(format!("varnisher-export-{}", std::process::id()));
        let path = dir.join("settings.json");
        let settings = SettingsFile {
            library_settings: Some(LibrarySettings {
                actions: Some([("track_sorting".to_owned(), false)].into()),
            }),
            repair_settings: None,
            settings: Some(SharedSettings {
                noise_words: Some(vec!["karaoke".to_owned()]),
                tag_rules: Some(vec![TagRule {
                    frame: "COMM".to_owned(),
                    pattern: "https?://".to_owned(),
                }]),
                genre_min_votes: Some(3),
            }),
        };
        export_settings(path.clone(), settings.clone()).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        for part in ["librarySettings", "settings"] {
            assert!(text.contains(&format!("\"{part}\": {{")), "{text}");
        }
        assert!(!text.contains("repairSettings"));
        assert_eq!(read(&path).unwrap(), settings);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_part_is_enough_and_is_cleaned() {
        let file = read_text(
            "import-part",
            "\u{feff}{\"settings\": {\"noiseWords\": [\" HD \", \"hd\", \"-\", \"live\"], \
             \"genreMinVotes\": -5}, \"somethingNewer\": 1}",
        )
        .unwrap();
        assert_eq!((file.library_settings, file.repair_settings), (None, None));
        let settings = file.settings.unwrap();
        assert_eq!(settings.noise_words.unwrap(), ["hd", "live"]);
        assert_eq!(settings.genre_min_votes, Some(0));
        assert_eq!(settings.tag_rules, None);

        // An empty list is a setting as well
        let file = read_text("import-empty", r#"{"settings": {"tagRules": []}}"#).unwrap();
        assert_eq!(file.settings.unwrap().tag_rules, Some(Vec::new()));
    }

    #[test]
    fn files_of_the_version_with_a_repair_page_are_read() {
        for (library, expected) in [
            ("", true),
            (
                r#""librarySettings":{"actions":{"artist_album_folders":false}},"#,
                false,
            ),
        ] {
            let text = format!(
                r#"{{{library}"repairSettings":{{"uniformNames":true,"artistAlbumFolders":true}}}}"#
            );
            let file = read_text("import-old", &text).unwrap();
            let actions = file.library_settings.unwrap().actions.unwrap();
            assert_eq!(actions["artist_album_folders"], expected);
        }
    }

    #[test]
    fn files_that_are_wrong_are_refused() {
        for (text, id) in [
            ("no json", "invalidSettings"),
            (
                r#"{"repairSettings": {"uniformNames": true}}"#,
                "noSettings",
            ),
            (r#"{"settings": {"noiseWords": "hd"}}"#, "invalidSettings"),
            (
                r#"{"settings": {}, "librarySettings": {"actions": {}}}"#,
                "noSettings",
            ),
            (r#"{"global": {"noiseWords": []}}"#, "noSettings"),
            (
                r#"{"settings": {"tagRules": [{"frame": "COMM", "pattern": "("}]}}"#,
                "COMM",
            ),
            (
                r#"{"settings": {"tagRules": [{"frame": "APIC", "pattern": ""}]}}"#,
                "APIC",
            ),
        ] {
            let error = read_text("import-wrong", text).unwrap_err().to_string();
            assert!(error.contains(id), "{text}: {error}");
        }
    }
}
