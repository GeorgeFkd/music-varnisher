use music_varnisher::actions::cover_art::CoverOption;
use music_varnisher::actions::library_repair::{
    CheckOptions, FixKind, FolderReport, LyricsQuery, RepairDecisions,
};
use music_varnisher::actions::name_shortener::default_noise_words;
use music_varnisher::backend::cover::CoverRef;
use music_varnisher::backend::lyrics::{LyricsRef, LyricsState};
use music_varnisher::backend::missing_list::MissingEntry;
use music_varnisher::backend::tag_rules::{TagRule, TagRules};
use music_varnisher::backend::video_list::OfficialVideo;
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
    /// Older versions had a second page with a folder of its own
    #[serde(default, skip_serializing)]
    pub repair_library_folder: String,
    /// Change the library itself instead of copying to the destination
    #[serde(default, alias = "repairInPlace")]
    pub in_place: bool,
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

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecuteProgress {
    pub current: usize,
    pub total: usize,
    pub message: Message,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckSettings {
    pub library_folder: String,
    /// The library itself is changed, instead of copying to a destination
    pub in_place: bool,
    /// Names of the enabled actions, as in the plugins of `GlobalSettings`
    pub actions: Vec<String>,
    pub noise_words: Vec<String>,
    /// Tags that go, the rules of the user
    #[serde(default)]
    pub tag_rules: Vec<TagRule>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckLibraryRequest {
    pub settings: CheckSettings,
    /// What was decided so far, by folder name. Empty for a new check.
    pub decisions: HashMap<String, RepairDecisions>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckFolderRequest {
    pub settings: CheckSettings,
    pub folder: String,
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
    /// Only the folders with tracks
    pub folders: Vec<CheckedFolder>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepairRequest {
    pub settings: CheckSettings,
    /// Not used in place
    pub destination_folder: String,
    /// By folder name. Folders that are not in here are not copied, or stay as they are.
    pub decisions: HashMap<String, RepairDecisions>,
    /// Where tracks are remembered that were official videos
    pub official_videos_file: String,
    /// What wasn't found online, by folder name
    #[serde(default)]
    pub searches: HashMap<String, FolderSearch>,
    /// Where that is remembered. Set by the command, empty for not at all.
    #[serde(skip)]
    pub missing_file: PathBuf,
}

/// The answers of the online lookups for a folder
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FolderSearch {
    pub artist: Option<String>,
    pub album: Option<String>,
    /// `None` if they weren't searched
    pub genres_missing: Option<bool>,
    /// The songs whose lyrics were searched
    pub songs: Vec<SearchedSong>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchedSong {
    pub file: String,
    pub artist: String,
    pub title: String,
    pub album: Option<String>,
    pub outcome: SongOutcome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SongOutcome {
    /// Timed lyrics, or the song has no words
    Found,
    /// Only without times
    Plain,
    Missing,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordRequest {
    pub library_folder: String,
    pub folder: String,
    pub search: FolderSearch,
}

/// An entry of the Repair page, with what the files have now
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingItem {
    #[serde(flatten)]
    pub entry: MissingEntry,
    pub folder: PathBuf,
    /// Only for songs
    pub lyrics: LyricsState,
    /// Only for folders, of all songs
    pub genres: Vec<String>,
    pub songs: usize,
    /// Why it can't be changed now
    pub problem: Option<Message>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepairResult {
    /// The library or the destination
    pub path: String,
    /// Copied, or changed in place
    pub folders: usize,
    pub files: usize,
    /// Folders where at least one problem is still there
    pub unrepaired_folders: Vec<String>,
    /// How many tracks were added to the list of official videos
    pub official_videos: usize,
    /// Links, which are not copied
    pub skipped_files: Vec<String>,
    /// Set if it stopped before everything was done
    pub error: Option<Message>,
    /// The files are fine, but the list of the Repair page could not be saved
    pub list_problem: Option<Message>,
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
    pub parent_folder: String,
    pub folder: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenreLookup {
    /// Empty if none were found
    pub genres: Vec<String>,
    /// The album had none with enough votes
    pub from_artist: bool,
    /// Not searched, as the user filled them in
    pub is_own: bool,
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
    /// Every song that was searched, without the ones after a failure
    pub songs: Vec<SearchedSong>,
    /// How many were found, or why it stopped
    pub message: Message,
    pub service_failed: bool,
}

impl CheckSettings {
    pub fn library(&self) -> PathBuf {
        expand_tilde(self.library_folder.trim())
    }

    pub fn check_options(&self) -> Result<CheckOptions, Message> {
        let is_on = |action: &str| self.actions.iter().any(|a| a == action);
        let kinds = [
            ("album_tagging", vec![FixKind::Artist, FixKind::Album]),
            ("cover_art", vec![FixKind::Cover]),
            ("name_shortening", vec![FixKind::Titles, FixKind::FileNames]),
            ("lyrics_lookup", vec![FixKind::Lyrics]),
            ("genre_lookup", vec![FixKind::Genres]),
            ("volume_normalisation", vec![FixKind::Volume]),
        ];
        Ok(CheckOptions {
            noise_words: self.noise_words.clone(),
            uniform_names: is_on("track_sorting"),
            artist_album_in: is_on("artist_album_folders").then(|| self.library()),
            track_gain: is_on("track_volume"),
            tag_rules: TagRules::compile(&self.tag_rules)?,
            order_by_time: !self.in_place,
            disabled: kinds
                .into_iter()
                .filter(|(action, _)| !is_on(action))
                .flat_map(|(_, kinds)| kinds)
                .collect(),
        })
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoItem {
    #[serde(flatten)]
    pub video: OfficialVideo,
    pub folder: PathBuf,
    /// The file isn't there right now
    pub is_gone: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplacementPreview {
    pub old_seconds: Option<u32>,
    pub new_seconds: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceRequest {
    /// The list of official videos
    pub list_file: String,
    /// The video version, in the library
    pub file: PathBuf,
    pub new_file: PathBuf,
    /// Look for lyrics that fit the new version
    pub find_lyrics: bool,
    /// The lyrics are remembered next to it
    pub cache_file: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Replaced {
    /// Where the video version is now
    pub backup: PathBuf,
    /// Things that didn't work, although the song was replaced
    pub notes: Vec<Message>,
}

/// What another search for the lyrics of a song has changed
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SearchAnswer {
    Timed,
    Plain,
    Instrumental,
    /// Or nothing better than what the song has
    NotFound,
}
