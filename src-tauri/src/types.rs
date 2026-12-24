use music_varnisher::actions::cover_art::{CoverChoice, CoverOption, CoverReport};
use music_varnisher::actions::library_repair::CheckOptions;
use music_varnisher::actions::library_repair::{FolderReport, LyricsQuery, RepairDecisions};
use music_varnisher::actions::name_shortener::default_noise_words;
use music_varnisher::backend::cover::CoverRef;
use music_varnisher::backend::loudness::MeasuredGain;
use music_varnisher::backend::lyrics::{LyricsRef, LyricsState};
use music_varnisher::backend::tag_rules::{TagRule, TagRules};
use music_varnisher::message::Message;
use music_varnisher::paths::expand_tilde;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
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
    /// Tags the user doesn't want, removed from every track that is written
    #[serde(default)]
    pub tag_rules: Vec<TagRule>,
    /// Genres found online with fewer votes are left out
    #[serde(default = "default_genre_min_votes")]
    pub genre_min_votes: i32,
}

fn default_genre_min_votes() -> i32 {
    music_varnisher::backend::genre_lookup::DEFAULT_MIN_VOTES
}

/// What is remembered between runs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(default)]
    pub source_folder: String,
    /// The two folders of the repair page
    #[serde(default)]
    pub repair_library_folder: String,
    #[serde(default)]
    pub repair_destination_folder: String,
    /// Use the "T001-" form for all file names of the repaired copy
    #[serde(default)]
    pub repair_uniform_names: bool,
    /// Move the albums to "Artist/Album" folders when repairing
    #[serde(default)]
    pub repair_artist_album_folders: bool,
    /// Change the library itself instead of a copy
    #[serde(default)]
    pub repair_in_place: bool,
    /// Remembers online lookups. Empty for the default location.
    #[serde(default)]
    pub album_cache_file: String,
    /// Remembers which tracks were official videos. Empty for the default location.
    #[serde(default)]
    pub official_videos_file: String,
    /// As in the names of the files in `app/src/locales`. Empty for the one of the system.
    #[serde(default)]
    pub language: String,
    pub global: GlobalSettings,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedConfig {
    pub path: String,
    /// `None` if nothing was saved yet or the file could not be read
    pub config: Option<AppConfig>,
    pub error: Option<Message>,
    pub default_noise_words: Vec<String>,
    pub album_cache_file: String,
    pub official_videos_file: String,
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
    pub cover: Option<CoverChoice>,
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
    pub review_prompt: Option<Message>,
    /// What the source file has. `None` as well if lyrics are not handled.
    #[serde(default)]
    pub lyrics_state: LyricsState,
    /// Found online
    pub lyrics: Option<LyricsRef>,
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
    pub prompt: Option<Message>,
    #[serde(default)]
    pub tracks: Vec<PlannedTrack>,
    #[serde(default)]
    pub warnings: Vec<Message>,
    /// Kept apart from `warnings`, as the names can be picked in the UI
    #[serde(default)]
    pub conflicts: Vec<TagConflict>,
    /// No album tag in any file, so the UI should look the album up online
    #[serde(default)]
    pub needs_lookup: bool,
    /// `None` if covers are not handled
    pub cover: Option<CoverReport>,
    /// The songs don't all have the same album volume tags, so they should be measured
    #[serde(default)]
    pub needs_volume: bool,
    /// Of all songs together, set by the UI
    #[serde(default)]
    pub measured_gain: Option<MeasuredGain>,
    /// Tags that the rules of the user remove, how many songs have each
    #[serde(default)]
    pub unwanted_tags: Vec<UnwantedCount>,
    /// Found online, set by the UI. Written to all songs, replacing their genres.
    #[serde(default)]
    pub genres: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnwantedCount {
    /// As in `TXXX:purl`
    pub tag: String,
    pub songs: usize,
}

/// Calculated, UI-editable execution plan produced by `calculate_plan`
/// and consumed directly by `execute_plan`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub source_folder: PathBuf,
    pub global_prompt: Option<Message>,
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
    /// Where tracks are remembered that were official videos
    pub official_videos_file: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecuteProgress {
    pub current: usize,
    pub total: usize,
    pub message: Message,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckLibraryRequest {
    pub library_folder: String,
    pub noise_words: Vec<String>,
    /// Use the "T001-" form for all file names
    pub uniform_names: bool,
    /// Move albums to "Artist/Album" folders
    #[serde(default)]
    pub artist_album_folders: bool,
    /// Also write the volume tags of each track on its own
    #[serde(default)]
    pub track_volume: bool,
    /// Tags that go, the rules of the user
    #[serde(default)]
    pub tag_rules: Vec<TagRule>,
    /// What was decided so far, by folder name. Empty for a new check.
    pub decisions: HashMap<String, RepairDecisions>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckFolderRequest {
    pub library_folder: String,
    pub folder: String,
    pub noise_words: Vec<String>,
    /// Use the "T001-" form for all file names
    pub uniform_names: bool,
    /// Move albums to "Artist/Album" folders
    #[serde(default)]
    pub artist_album_folders: bool,
    /// Also write the volume tags of each track on its own
    #[serde(default)]
    pub track_volume: bool,
    /// Tags that go, the rules of the user
    #[serde(default)]
    pub tag_rules: Vec<TagRule>,
    pub decisions: RepairDecisions,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckedFolder {
    pub name: String,
    pub report: FolderReport,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryCheck {
    /// Name of the folder that the repaired copy will be in
    pub copy_name: String,
    pub total_bytes: u64,
    /// Only the folders with tracks
    pub folders: Vec<CheckedFolder>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepairRequest {
    pub library_folder: String,
    /// Not used for repairing in place
    pub destination_folder: String,
    pub noise_words: Vec<String>,
    /// Use the "T001-" form for all file names
    pub uniform_names: bool,
    /// Move albums to "Artist/Album" folders
    #[serde(default)]
    pub artist_album_folders: bool,
    /// Also write the volume tags of each track on its own
    #[serde(default)]
    pub track_volume: bool,
    /// Tags that go, the rules of the user
    #[serde(default)]
    pub tag_rules: Vec<TagRule>,
    /// By folder name. Folders that are not in here stay as they are.
    pub decisions: HashMap<String, RepairDecisions>,
    /// Where tracks are remembered that were official videos
    pub official_videos_file: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepairResult {
    pub path: String,
    pub repaired_folders: usize,
    /// Folders where at least one problem is still there
    pub unrepaired_folders: Vec<String>,
    pub copied_files: usize,
    /// How many tracks were added to the list of official videos
    pub official_videos: usize,
    pub skipped_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InPlaceResult {
    pub path: String,
    pub repaired_folders: usize,
    /// Folders where at least one problem is still there
    pub unrepaired_folders: Vec<String>,
    pub changed_files: usize,
    /// How many tracks were added to the list of official videos
    pub official_videos: usize,
    /// Set if it stopped before everything was done
    pub error: Option<Message>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumLookupRequest {
    pub parent_folder: String,
    pub folder: String,
    pub cache_file: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumLookup {
    pub album: Option<String>,
    /// Why no album was found
    pub message: Option<Message>,
    /// The service can't be reached, so trying other albums is pointless for now
    pub service_failed: bool,
    pub cache_problem: Option<Message>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverLookupRequest {
    pub artist: String,
    pub album: String,
    /// Covers are kept in a folder next to it
    pub cache_file: String,
    /// Asked for by the user, so a recent "none found" is not trusted
    #[serde(default)]
    pub retry: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverLookup {
    pub cover: Option<CoverOption>,
    /// Why no cover was found
    pub message: Option<Message>,
    pub service_failed: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenreLookupRequest {
    pub artist: String,
    pub album: String,
    /// Genres are kept in a folder next to it
    pub cache_file: String,
    pub min_votes: i32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenreLookup {
    /// Empty if none were found
    pub genres: Vec<String>,
    /// The album had none with enough votes
    pub from_artist: bool,
    /// Why none were found
    pub message: Option<Message>,
    pub service_failed: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadCoverRequest {
    pub parent_folder: String,
    pub folder: String,
    pub cover: CoverRef,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsLookupRequest {
    pub parent_folder: String,
    pub folder: String,
    pub tracks: Vec<LyricsQuery>,
    /// Lyrics are kept in a folder next to it
    pub cache_file: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsLookup {
    /// By file name
    pub found: BTreeMap<String, LyricsRef>,
    /// How many were found, or why it stopped
    pub message: Message,
    pub service_failed: bool,
}

/// The settings of a check, from the parts of a request.
fn check_options(
    noise_words: &[String],
    uniform_names: bool,
    artist_album_in: Option<PathBuf>,
    track_volume: bool,
    tag_rules: &[TagRule],
) -> Result<CheckOptions, Message> {
    Ok(CheckOptions {
        noise_words: noise_words.to_vec(),
        uniform_names,
        artist_album_in,
        track_gain: track_volume,
        tag_rules: TagRules::compile(tag_rules)?,
    })
}

macro_rules! impl_check_options {
    ($($request:ty),*) => {$(
        impl $request {
            pub fn check_options(&self) -> Result<CheckOptions, Message> {
                check_options(
                    &self.noise_words,
                    self.uniform_names,
                    self.artist_album_folders
                        .then(|| expand_tilde(self.library_folder.trim())),
                    self.track_volume,
                    &self.tag_rules,
                )
            }
        }
    )*};
}

impl_check_options!(CheckLibraryRequest, CheckFolderRequest, RepairRequest);
