use music_varnisher::actions::name_shortener::default_noise_words;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginConfig {
    pub name: String,
    pub enabled: bool,
    #[serde(default)]
    pub options: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalSettings {
    pub destination_folder: String,
    pub plugins: Vec<PluginConfig>,
    /// Missing in config files saved by older versions
    #[serde(default = "default_noise_words")]
    pub noise_words: Vec<String>,
}

/// What is remembered between runs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(default)]
    pub source_folder: String,
    pub global: GlobalSettings,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedConfig {
    pub path: String,
    /// `None` if nothing was saved yet or the file could not be read
    pub config: Option<AppConfig>,
    pub error: Option<String>,
    pub default_noise_words: Vec<String>,
}

/// User-owned overrides and pinned values per subfolder hash ID.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FolderOverride {
    pub destination_folder: Option<String>,
    #[serde(default)]
    pub plugins: Vec<PluginConfig>,
    pub album: Option<String>,
    pub artist: Option<String>,
    #[serde(default)]
    pub pinned_album: bool,
    #[serde(default)]
    pub pinned_artist: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedTrack {
    /// Deterministic hash ID for the track
    pub id: String,
    pub source_file: String,
    pub track_number: u32,
    pub title: String,
    /// Titles edited by the user are kept as they are when recalculating
    #[serde(default)]
    pub title_edited: bool,
    pub target_relative_path: String,
    /// File name of the copy, before the track number is added to it
    pub target_name: String,
    #[serde(default = "default_true")]
    pub included: bool,
    #[serde(default)]
    pub needs_review: bool,
    pub review_prompt: Option<String>,
}

fn default_true() -> bool {
    true
}

/// The files of a folder disagree on a tag, so the user has to pick one of the names.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagConflict {
    pub field: ConflictField,
    pub names: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictField {
    Album,
    Artist,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedSubfolder {
    /// Deterministic hash ID matching the key in `overrides`
    pub id: String,
    pub name: String,
    pub album: String,
    pub artist: String,
    pub effective_destination: String,
    #[serde(default)]
    pub needs_review: bool,
    pub prompt: Option<String>,
    #[serde(default)]
    pub tracks: Vec<PlannedTrack>,
    #[serde(default)]
    pub warnings: Vec<String>,
    /// Kept apart from `warnings`, as the names can be picked in the UI
    #[serde(default)]
    pub conflicts: Vec<TagConflict>,
}

/// Calculated, UI-editable execution plan produced by `calculate_plan`
/// and consumed directly by `execute_plan`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub source_folder: PathBuf,
    pub global_prompt: Option<String>,
    #[serde(default)]
    pub highlight_destination: bool,
    /// Keyed by deterministic subfolder hash ID
    #[serde(default)]
    pub subfolders: HashMap<String, PlannedSubfolder>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalculatePlanRequest {
    pub source_folder: PathBuf,
    pub global: GlobalSettings,
    /// Keyed by deterministic subfolder hash ID
    #[serde(default)]
    pub overrides: HashMap<String, FolderOverride>,
    /// `None` initially; `Some(plan)` if recalculating an existing plan
    pub existing_plan: Option<Plan>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutePlanRequest {
    pub source_folder: PathBuf,
    pub global: GlobalSettings,
    #[serde(default)]
    pub overrides: HashMap<String, FolderOverride>,
    pub plan: Plan,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecuteProgress {
    pub current: usize,
    pub total: usize,
    pub message: String,
}
