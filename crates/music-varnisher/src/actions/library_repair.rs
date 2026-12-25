//! Finds problems in a folder of songs and works out how to fix them.
//!
//! Nothing is written here. `check_folder` is used both to show the fixes and to apply them,
//! so what the user sees is what is written.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

use serde::{Deserialize, Serialize};

use crate::{
    actions::{
        album_tagger::{NameTag, common_value},
        cover_art::{CoverChoice, CoverOption, CoverReport, CoverState, check_covers},
        name_shortener::{clean_title, split_number_prefix},
        numbered_name,
    },
    backend::{
        cover::{CoverInfo, CoverRef},
        id3_wrapper::{TagChanges, TrackNumber, read_track_tags},
        loudness::{MeasuredGain, ReplayGain, format_gain},
        lyrics::{LyricsRef, LyricsState},
        tag_rules::{FrameKey, TagRules, UnwantedTag},
    },
    is_audio_and_supported,
    message::{Message, Param},
    msg,
    paths::{artist_album_folder, sanitize_component},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FolderKind {
    Album,
    /// Tracks of different albums and artists, so those tags are left alone.
    Playlist,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FixKind {
    Artist,
    Album,
    Cover,
    Titles,
    FileNames,
    Numbers,
    Lyrics,
    Volume,
    /// Tags that rules of the user remove
    Tags,
    Genres,
    /// The folder is moved to "Artist/Album"
    Folder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NumberSource {
    Tags,
    FileNames,
    /// The order in which the files were saved, as for downloads
    Modified,
}

/// What the user typed in for a song. It wins over every fix.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrackEdit {
    pub title: Option<String>,
    pub number: Option<TrackNumber>,
    /// Not copied, or not changed in place
    pub left_out: bool,
}

/// What the user decided for a folder. By default only the obvious fixes are applied.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RepairDecisions {
    /// Guessed if `None`
    pub kind: Option<FolderKind>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub numbering: Option<NumberSource>,
    /// The result of an online lookup, which is offered as a choice
    pub online_album: Option<String>,
    pub cover: Option<CoverChoice>,
    /// A downloaded one, for folders without any cover
    pub online_cover: Option<CoverOption>,
    /// Downloaded ones, by file name
    pub online_lyrics: BTreeMap<String, LyricsRef>,
    /// Found online, for albums only
    pub online_genres: Option<Vec<String>>,
    /// Of all songs together
    pub measured_gain: Option<MeasuredGain>,
    pub skipped: Vec<FixKind>,
    /// By file name
    pub tracks: BTreeMap<String, TrackEdit>,
    /// Where this folder is copied to, instead of the destination of all
    pub destination: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub before: Param,
    pub after: Param,
}

/// Something about one file, as in "song.mp3: jazz".
fn about(file: &str, value: impl Into<Param>) -> Param {
    msg!("backend.change.file", file = file, value = value).into()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fix {
    pub kind: FixKind,
    pub problem: Message,
    /// False if there is one obvious answer
    pub can_choose: bool,
    /// True until the user picks one of the options (or types a name)
    pub needs_choice: bool,
    pub enabled: bool,
    pub names: Vec<String>,
    pub chosen_name: Option<String>,
    pub number_sources: Vec<NumberSource>,
    pub chosen_number_source: Option<NumberSource>,
    pub cover: Option<CoverReport>,
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CoverQuery {
    pub artist: String,
    pub album: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricsQuery {
    pub file: String,
    pub artist: String,
    pub title: String,
    pub album: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderReport {
    pub kind: FolderKind,
    pub track_count: usize,
    /// The names of an album as they will be, if they are known
    pub artist: Option<String>,
    pub album: Option<String>,
    /// An album without any album tag, so looking it up online could help
    pub is_album_missing: bool,
    /// Set if there is no cover anywhere, to look for one online
    pub cover_query: Option<CoverQuery>,
    /// What to search for when the user asks for a cover. Only for albums with known names.
    pub cover_search: Option<CoverQuery>,
    /// Tracks with words but without timed lyrics, to look for them online
    pub lyrics_queries: Vec<LyricsQuery>,
    /// The songs don't all have the same album volume tags, so they should be measured
    pub needs_volume: bool,
    /// Why the measured volume can't be used
    pub volume_problem: Option<Message>,
    /// Files with broken tags. They are ignored and stay as they are.
    pub unreadable: Vec<String>,
    /// Empty if the folder is fine
    pub fixes: Vec<Fix>,
    /// As they will be, by file name. Without the unreadable ones.
    pub songs: Vec<Song>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Song {
    pub file: String,
    pub target_name: String,
    pub title: Option<String>,
    pub number: Option<TrackNumber>,
    pub lyrics: LyricsState,
    pub left_out: bool,
}

#[derive(Debug, Clone)]
pub struct TrackRepair {
    pub file_name: String,
    pub target_name: String,
    /// What the tags are now
    pub old_tags: TagChanges,
    /// Without the cover and the lyrics, as those are not loaded yet
    pub tags: TagChanges,
    /// True if the track gets the cover of `FolderRepair`
    pub gets_cover: bool,
    pub lyrics: Option<LyricsRef>,
}

pub struct FolderRepair {
    pub report: FolderReport,
    /// Every readable track, including the ones without changes
    pub tracks: Vec<TrackRepair>,
    /// File names of the tracks that the user doesn't want
    pub left_out: Vec<String>,
    /// Not loaded yet, as that isn't needed for showing the fixes
    pub cover: Option<CoverRef>,
    /// Where the folder goes, relative to the library. `None` if it stays.
    pub target_folder: Option<String>,
}

struct Track {
    file_name: String,
    /// Number at the start of the file name as it is written there, e.g. "01. "
    prefix: String,
    file_number: Option<TrackNumber>,
    /// File name without the prefix and the extension
    name: String,
    extension: String,
    artist: Option<String>,
    album: Option<String>,
    title: Option<String>,
    tag_number: Option<TrackNumber>,
    cover: Option<CoverInfo>,
    lyrics: LyricsState,
    is_instrumental: bool,
    album_gain: Option<i32>,
    track_gain: Option<i32>,
    /// The ones that rules can remove
    frames: Vec<(FrameKey, String)>,
    genres: Vec<String>,
    modified: Option<SystemTime>,
}

const MISSING: &str = "–";

/// Sorted by file name. The second part are the files with unreadable tags.
fn load_tracks(dir: &Path) -> io::Result<(Vec<Track>, Vec<String>)> {
    let mut file_names = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        // Symlinks are not copied, so they are not checked either
        if entry.file_type()?.is_file() && is_audio_and_supported(&entry.path()) {
            file_names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    file_names.sort();

    let mut tracks = Vec::new();
    let mut unreadable = Vec::new();
    for file_name in file_names {
        let path = dir.join(&file_name);
        let Ok(tags) = read_track_tags(&path) else {
            unreadable.push(file_name);
            continue;
        };
        let part = |p: Option<&std::ffi::OsStr>| {
            p.map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        tracks.push(Track {
            prefix: String::new(),
            file_number: None,
            name: part(path.file_stem()),
            extension: part(path.extension()),
            file_name,
            artist: not_blank(tags.artist),
            album: not_blank(tags.album),
            title: not_blank(tags.title),
            tag_number: tags.number,
            cover: tags.cover,
            lyrics: tags.lyrics,
            is_instrumental: tags.is_instrumental,
            album_gain: tags.album_gain,
            track_gain: tags.track_gain,
            frames: tags.frames,
            genres: tags.genres,
            modified: fs::metadata(&path).and_then(|m| m.modified()).ok(),
        });
    }
    split_number_prefixes(&mut tracks);
    Ok((tracks, unreadable))
}

fn not_blank(text: Option<String>) -> Option<String> {
    text.filter(|t| !t.trim().is_empty())
}

/// "99 Luftballons" only starts with a track number if all the other files do as well.
fn split_number_prefixes(tracks: &mut [Track]) {
    let all_have_one = tracks
        .iter()
        .all(|t| split_number_prefix(&t.name).is_some());
    for track in tracks {
        let Some(found) = split_number_prefix(&track.name) else {
            continue;
        };
        if found.is_certain || all_have_one {
            track.file_number = Some(found.number);
            let name = track.name.split_off(found.length);
            track.prefix = std::mem::replace(&mut track.name, name);
        }
    }
}

/// It's a playlist if no artist has more than half of the tracks.
fn guess_kind(tracks: &[Track]) -> FolderKind {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for artist in tracks.iter().filter_map(|t| t.artist.as_deref()) {
        *counts.entry(artist.trim().to_lowercase()).or_default() += 1;
    }
    let total: usize = counts.values().sum();
    let most = counts.values().max().copied().unwrap_or(0);
    if total > 0 && most * 2 <= total {
        FolderKind::Playlist
    } else {
        FolderKind::Album
    }
}

/// The settings that a check of a folder depends on.
#[derive(Debug, Clone, Default)]
pub struct CheckOptions {
    pub noise_words: Vec<String>,
    /// All files get the "T001-" form that importing uses, even if their current names sort
    /// correctly
    pub uniform_names: bool,
    /// The library with the folder, if albums should be in "Artist/Album" folders inside it
    pub artist_album_in: Option<PathBuf>,
    /// Also the volume of each song on its own
    pub track_gain: bool,
    pub tag_rules: TagRules,
    /// Songs without any numbers are numbered in the order they were saved, and tags win over
    /// file names. Only right for new songs, as the times say nothing in an old library.
    pub order_by_time: bool,
    /// Problems that are not reported, as the user switched them off
    pub disabled: Vec<FixKind>,
}

/// Checks a folder and applies the decisions to the result.
pub fn check_folder(
    dir: &Path,
    decisions: &RepairDecisions,
    options: &CheckOptions,
) -> io::Result<FolderRepair> {
    let CheckOptions {
        noise_words: noise,
        uniform_names,
        artist_album_in,
        track_gain,
        tag_rules,
        order_by_time,
        disabled,
    } = options;
    let (uniform_names, track_gain) = (*uniform_names, *track_gain);
    let (loaded, unreadable) = load_tracks(dir)?;
    let edit_of = |t: &Track| decisions.tracks.get(&t.file_name);
    let (left_out, tracks): (Vec<Track>, Vec<Track>) = loaded
        .into_iter()
        .partition(|t| edit_of(t).is_some_and(|e| e.left_out));
    // They stay in the folder, so their names are taken
    let others: Vec<String> = unreadable
        .iter()
        .chain(left_out.iter().map(|t| &t.file_name))
        .cloned()
        .collect();
    let new_titles: Vec<Option<&str>> = tracks
        .iter()
        .map(|t| Some(edit_of(t)?.title.as_deref()?.trim()).filter(|t| !t.is_empty()))
        .collect();
    let typed_numbers: Vec<Option<TrackNumber>> = tracks
        .iter()
        .map(|t| edit_of(t)?.number.filter(|&n| n > 0))
        .collect();
    let kind = decisions.kind.unwrap_or_else(|| guess_kind(&tracks));
    let is_offered = |fix: FixKind| !disabled.contains(&fix);
    let is_enabled = |fix: FixKind| is_offered(fix) && !decisions.skipped.contains(&fix);

    let mut is_album_missing = false;
    let mut fixes = Vec::new();
    let mut album_artist = None;
    let mut new_artist = None;
    let mut new_album = None;
    let mut common_album = None;

    if kind == FolderKind::Album && !tracks.is_empty() {
        let artists: Vec<Option<&str>> = tracks.iter().map(|t| t.artist.as_deref()).collect();
        album_artist = shared_value(&artists);
        if is_offered(FixKind::Artist)
            && let Some(fix) = check_tag(
                FixKind::Artist,
                &tracks,
                &artists,
                decisions.artist.as_deref(),
                Vec::new(),
            )
        {
            album_artist = fix.chosen_name.clone();
            new_artist = album_artist.clone().filter(|_| is_enabled(FixKind::Artist));
            fixes.push(fix);
        }

        let albums: Vec<Option<&str>> = tracks.iter().map(|t| t.album.as_deref()).collect();
        let mut suggestions = Vec::new();
        if is_offered(FixKind::Album) && albums.iter().all(Option::is_none) {
            is_album_missing = true;
            suggestions.extend(decisions.online_album.clone());
            let folder_name = dir.file_name().map(|n| n.to_string_lossy().into_owned());
            suggestions.extend(folder_name.filter(|n| Some(n) != decisions.online_album.as_ref()));
        }
        common_album = shared_value(&albums);
        if is_offered(FixKind::Album)
            && let Some(fix) = check_tag(
                FixKind::Album,
                &tracks,
                &albums,
                decisions.album.as_deref(),
                suggestions,
            )
        {
            common_album = fix.chosen_name.clone();
            new_album = common_album.clone().filter(|_| is_enabled(FixKind::Album));
            fixes.push(fix);
        }
    }

    // Without any songs there is nothing to report
    let current_covers: Vec<_> = tracks
        .iter()
        .filter(|_| is_offered(FixKind::Cover))
        .map(|t| (t.file_name.as_str(), t.cover.as_ref()))
        .collect();
    let covers = check_covers(
        dir,
        &current_covers,
        kind == FolderKind::Playlist,
        decisions.cover.as_ref(),
        decisions.online_cover.as_ref(),
    )?;
    let is_cover_missing = covers.state == CoverState::Missing && !current_covers.is_empty();
    let cover_query = match (is_cover_missing, kind, &album_artist, &common_album) {
        (true, FolderKind::Album, Some(artist), Some(album)) => Some(CoverQuery {
            artist: artist.clone(),
            album: album.clone(),
        }),
        _ => None,
    };
    let cover_search = match (kind, &album_artist, &common_album) {
        (FolderKind::Album, Some(artist), Some(album)) => Some(CoverQuery {
            artist: artist.clone(),
            album: album.clone(),
        }),
        _ => None,
    };
    let new_cover = covers.chosen.clone().filter(|_| is_enabled(FixKind::Cover));
    let gets_cover = |track: &Track, cover: &CoverRef| {
        track
            .cover
            .as_ref()
            .is_none_or(|current| current.id != cover.id)
    };
    fixes.extend(cover_fix(covers, &tracks, gets_cover));

    let clean = |text: &str, track: &Track| clean_name(text, album_artist.as_deref(), track, noise);

    let titles: Vec<Option<String>> = tracks
        .iter()
        .zip(&new_titles)
        .map(|(t, typed)| match typed {
            Some(_) => None,
            None => t.title.as_deref().and_then(|title| clean(title, t)),
        })
        .collect();
    let title_changes = tracks.iter().zip(&titles).filter_map(|(track, title)| {
        Some(Change {
            before: track.title.clone()?.into(),
            after: title.clone()?.into(),
        })
    });
    fixes.extend(name_fix(
        FixKind::Titles,
        |count| msg!("backend.fix.titles", count = count),
        title_changes.collect(),
    ));

    let cleaned_names = without_collisions(
        &tracks,
        tracks
            .iter()
            .map(|t| clean(&t.name, t).unwrap_or_else(|| t.name.clone()))
            .collect(),
        &others,
    );
    let name_changes = tracks.iter().zip(&cleaned_names).filter_map(|(t, name)| {
        (t.name != *name).then(|| Change {
            before: t.file_name.clone().into(),
            after: full_name(&t.prefix, name, t).into(),
        })
    });
    fixes.extend(name_fix(
        FixKind::FileNames,
        |count| msg!("backend.fix.fileNames", count = count),
        name_changes.collect(),
    ));

    let lyrics_queries = tracks
        .iter()
        .enumerate()
        .filter(|(_, track)| track.lyrics != LyricsState::Timed && !track.is_instrumental)
        .filter_map(|(i, track)| {
            let title = new_titles[i]
                .or(titles[i].as_deref())
                .or(track.title.as_deref());
            Some(LyricsQuery {
                file: track.file_name.clone(),
                artist: album_artist.clone().or_else(|| track.artist.clone())?,
                title: title.unwrap_or(&cleaned_names[i]).to_owned(),
                album: common_album.clone().or_else(|| track.album.clone()),
            })
        })
        .collect();

    let names: Vec<String> = if is_enabled(FixKind::FileNames) {
        cleaned_names
    } else {
        tracks.iter().map(|t| t.name.clone()).collect()
    };
    let mut target_names: Vec<String> = tracks
        .iter()
        .zip(&names)
        .map(|(t, name)| full_name(&t.prefix, name, t))
        .collect();
    let mut new_numbers = typed_numbers.clone();
    let order = NumberOptions {
        decided: decisions.numbering,
        uniform_names,
        order_by_time: *order_by_time,
    };
    if let Some((fix, numbering)) =
        check_numbers(&tracks, &names, &target_names, &typed_numbers, &order)
    {
        if let Some(numbering) = numbering.filter(|_| is_enabled(FixKind::Numbers)) {
            target_names = numbering.file_names;
            new_numbers = numbering.numbers.into_iter().map(Some).collect();
        }
        fixes.push(fix);
    }

    let new_lyrics: Vec<Option<&LyricsRef>> = tracks
        .iter()
        .map(|t| {
            let found = decisions.online_lyrics.get(&t.file_name);
            found.filter(|f| f.improves(t.lyrics) && !t.is_instrumental)
        })
        .collect();
    fixes.extend(lyrics_fix(&tracks, &new_lyrics));

    let unwanted: Vec<Vec<UnwantedTag>> = tracks
        .iter()
        .map(|t| tag_rules.unwanted(&t.frames))
        .collect();
    fixes.extend(tags_fix(&tracks, &unwanted));

    // Songs of a playlist each have their own genres
    let new_genres = decisions
        .online_genres
        .as_ref()
        .filter(|g| kind == FolderKind::Album && !g.is_empty());
    let gets_genres: Vec<bool> = tracks
        .iter()
        .map(|t| new_genres.is_some_and(|g| &t.genres != g))
        .collect();
    if let Some(genres) = new_genres {
        fixes.extend(genres_fix(&tracks, genres, &gets_genres));
    }

    let needs_volume = is_offered(FixKind::Volume)
        && needs_volume(
            tracks.iter().map(|t| (t.album_gain, t.track_gain)),
            track_gain,
        );
    // The other files were measured as well, as they belong to the album
    let all_files: Vec<&str> = tracks
        .iter()
        .map(|t| t.file_name.as_str())
        .chain(others.iter().map(String::as_str))
        .collect();
    let (new_gain, volume_problem) = match &decisions.measured_gain {
        Some(measured) if needs_volume => match measured.is_current(dir, &all_files) {
            true => (Some(measured), None),
            false => (None, Some(msg!("backend.reason.songsChanged"))),
        },
        _ => (None, None),
    };
    let new_gains: Vec<VolumeChange> = tracks
        .iter()
        .map(|track| VolumeChange {
            album: new_gain
                .as_ref()
                .map(|m| m.gain)
                .filter(|g| track.album_gain != Some(g.gain_hundredths)),
            track: new_gain
                .as_ref()
                .filter(|_| track_gain)
                .and_then(|m| m.track_gain(&track.file_name))
                .filter(|g| track.track_gain != Some(g.gain_hundredths)),
        })
        .collect();
    if new_gain.is_some() {
        fixes.extend(volume_fix(&tracks, &new_gains, track_gain));
    }

    // Only with names that all songs have in the end
    let is_common = |fix: FixKind| is_enabled(fix) || fixes.iter().all(|f| f.kind != fix);
    let new_folder = match (artist_album_in, &album_artist, &common_album) {
        (Some(library), Some(artist), Some(album))
            if is_common(FixKind::Artist) && is_common(FixKind::Album) =>
        {
            let current = dir.strip_prefix(library).unwrap_or(dir);
            artist_album_folder(artist, album)
                .filter(|new| Path::new(new) != current)
                .map(|new| (current.to_string_lossy().replace('\\', "/"), new))
        }
        _ => None,
    };
    if let Some((current, new)) = &new_folder {
        let mut fix = new_fix(FixKind::Folder, msg!("backend.fix.folder"));
        fix.changes.push(Change {
            before: current.clone().into(),
            after: new.clone().into(),
        });
        fixes.push(fix);
    }

    fixes.retain(|f| is_offered(f.kind));
    for fix in &mut fixes {
        let is_kept = fix.cover.as_ref().is_some_and(|c| c.is_kept);
        // A cover that was only offered, while the tracks keep the one they share
        let changes_nothing = fix.cover.is_some() && fix.changes.is_empty();
        fix.enabled = !fix.needs_choice && !is_kept && !changes_nothing && is_enabled(fix.kind);
    }

    let different = |new: &Option<String>, old: &Option<String>| new.clone().filter(|_| new != old);
    let repairs: Vec<TrackRepair> = tracks
        .iter()
        .enumerate()
        .map(|(i, track)| TrackRepair {
            file_name: track.file_name.clone(),
            target_name: target_names[i].clone(),
            old_tags: TagChanges {
                artist: track.artist.clone(),
                album: track.album.clone(),
                title: track.title.clone(),
                number: track.tag_number,
                cover: None,
                lyrics: None,
                instrumental: None,
                album_gain: None,
                track_gain: None,
                remove: Vec::new(),
                genres: None,
            },
            tags: TagChanges {
                artist: different(&new_artist, &track.artist),
                album: different(&new_album, &track.album),
                title: match new_titles[i] {
                    Some(typed) => different(&Some(typed.to_owned()), &track.title),
                    None => titles[i].clone().filter(|_| is_enabled(FixKind::Titles)),
                },
                number: new_numbers[i].filter(|_| new_numbers[i] != track.tag_number),
                cover: None,
                lyrics: None,
                instrumental: None,
                album_gain: new_gains[i].album.filter(|_| is_enabled(FixKind::Volume)),
                track_gain: new_gains[i].track.filter(|_| is_enabled(FixKind::Volume)),
                remove: match is_enabled(FixKind::Tags) {
                    true => unwanted[i].iter().map(|u| u.key.clone()).collect(),
                    false => Vec::new(),
                },
                genres: new_genres
                    .filter(|_| gets_genres[i] && is_enabled(FixKind::Genres))
                    .cloned(),
            },
            gets_cover: new_cover.as_ref().is_some_and(|c| gets_cover(track, c)),
            lyrics: new_lyrics[i]
                .filter(|_| is_enabled(FixKind::Lyrics))
                .cloned(),
        })
        .collect();

    let mut songs: Vec<Song> = repairs
        .iter()
        .zip(&tracks)
        .map(|(repair, track)| Song {
            file: track.file_name.clone(),
            target_name: repair.target_name.clone(),
            title: repair.tags.title.clone().or_else(|| track.title.clone()),
            number: repair.tags.number.or(track.tag_number),
            lyrics: repair.lyrics.as_ref().map_or(track.lyrics, |l| l.state),
            left_out: false,
        })
        .chain(left_out.iter().map(|track| Song {
            file: track.file_name.clone(),
            target_name: track.file_name.clone(),
            title: track.title.clone(),
            number: track.tag_number,
            lyrics: track.lyrics,
            left_out: true,
        }))
        .collect();
    songs.sort_by(|a, b| a.file.cmp(&b.file));

    Ok(FolderRepair {
        report: FolderReport {
            kind,
            track_count: songs.len() + unreadable.len(),
            is_album_missing,
            cover_query,
            cover_search,
            artist: album_artist.clone(),
            album: common_album.clone(),
            lyrics_queries,
            needs_volume: needs_volume && !tracks.is_empty(),
            volume_problem,
            unreadable,
            fixes,
            songs,
        },
        tracks: repairs,
        left_out: left_out.into_iter().map(|t| t.file_name).collect(),
        cover: new_cover,
        target_folder: new_folder
            .map(|(_, new)| new)
            .filter(|_| is_enabled(FixKind::Folder)),
    })
}

fn new_fix(kind: FixKind, problem: Message) -> Fix {
    Fix {
        kind,
        problem,
        can_choose: false,
        needs_choice: false,
        enabled: true,
        names: Vec::new(),
        chosen_name: None,
        number_sources: Vec::new(),
        chosen_number_source: None,
        cover: None,
        changes: Vec::new(),
    }
}

fn lyrics_fix(tracks: &[Track], new_lyrics: &[Option<&LyricsRef>]) -> Option<Fix> {
    let describe = |state| -> Param {
        match state {
            LyricsState::None => MISSING.into(),
            LyricsState::Plain => msg!("backend.change.plainLyrics").into(),
            LyricsState::Timed => msg!("backend.change.timedLyrics").into(),
        }
    };
    let changes: Vec<Change> = tracks
        .iter()
        .zip(new_lyrics)
        .filter_map(|(track, new)| {
            let line = |state| about(&track.file_name, describe(state));
            Some(Change {
                before: line(track.lyrics),
                after: line(new.as_ref()?.state),
            })
        })
        .collect();
    if changes.is_empty() {
        return None;
    }
    let problem = msg!("backend.fix.lyrics", count = changes.len());
    let mut fix = new_fix(FixKind::Lyrics, problem);
    fix.changes = changes;
    Some(fix)
}

fn tags_fix(tracks: &[Track], unwanted: &[Vec<UnwantedTag>]) -> Option<Fix> {
    let changes: Vec<Change> = tracks
        .iter()
        .zip(unwanted)
        .filter(|(_, unwanted)| !unwanted.is_empty())
        .map(|(track, unwanted)| {
            let tags: Vec<String> = unwanted
                .iter()
                .map(|u| format!("{} “{}”", u.key.label(), u.value))
                .collect();
            Change {
                before: about(&track.file_name, tags.join(", ")),
                after: about(&track.file_name, msg!("backend.change.removed")),
            }
        })
        .collect();
    if changes.is_empty() {
        return None;
    }
    let problem = msg!("backend.fix.tags", count = changes.len());
    let mut fix = new_fix(FixKind::Tags, problem);
    fix.changes = changes;
    Some(fix)
}

fn genres_fix(tracks: &[Track], genres: &[String], gets_genres: &[bool]) -> Option<Fix> {
    let describe = |genres: &[String]| match genres.is_empty() {
        true => MISSING.to_owned(),
        false => genres.join("; "),
    };
    let changes: Vec<Change> = tracks
        .iter()
        .zip(gets_genres)
        .filter(|(_, gets)| **gets)
        .map(|(track, _)| Change {
            before: about(&track.file_name, describe(&track.genres)),
            after: about(&track.file_name, describe(genres)),
        })
        .collect();
    if changes.is_empty() {
        return None;
    }
    let problem = msg!("backend.fix.genres", genres = genres.join(", "));
    let mut fix = new_fix(FixKind::Genres, problem);
    fix.changes = changes;
    Some(fix)
}

/// True if the songs should be measured: they don't all have the same album gain, or, with
/// `track_gain`, some have no track gain. Takes the album and track gain of each song.
pub fn needs_volume(
    gains: impl IntoIterator<Item = (Option<i32>, Option<i32>)>,
    track_gain: bool,
) -> bool {
    let mut first_album = None;
    gains.into_iter().enumerate().any(|(i, (album, track))| {
        if i == 0 {
            first_album = album;
        }
        album.is_none() || album != first_album || (track_gain && track.is_none())
    })
}

/// The new gains of a song, `None` where it stays as it is.
struct VolumeChange {
    album: Option<ReplayGain>,
    track: Option<ReplayGain>,
}

fn volume_fix(tracks: &[Track], new: &[VolumeChange], track_gain: bool) -> Option<Fix> {
    let text = |gain: Option<i32>| gain.map_or(MISSING.to_owned(), format_gain);
    let line = |track: &Track, album: Option<i32>, track_value: Option<i32>| match track_gain {
        true => about(
            &track.file_name,
            msg!(
                "backend.change.gains",
                album = text(album),
                track = text(track_value)
            ),
        ),
        false => about(&track.file_name, text(album)),
    };
    let changes: Vec<Change> = tracks
        .iter()
        .zip(new)
        .filter(|(_, new)| new.album.is_some() || new.track.is_some())
        .map(|(t, new)| Change {
            before: line(t, t.album_gain, t.track_gain),
            after: line(
                t,
                new.album.map_or(t.album_gain, |g| Some(g.gain_hundredths)),
                new.track.map_or(t.track_gain, |g| Some(g.gain_hundredths)),
            ),
        })
        .collect();

    let mut problems = Vec::new();
    let without = tracks.iter().filter(|t| t.album_gain.is_none()).count();
    let first = tracks.first().and_then(|t| t.album_gain);
    match without {
        0 if tracks.iter().any(|t| t.album_gain != first) => {
            problems.push(msg!("backend.fix.albumGainDiffers"))
        }
        0 => {}
        n if n == tracks.len() => problems.push(msg!("backend.fix.noAlbumGain")),
        n => problems.push(msg!("backend.fix.albumGainMissing", count = n)),
    }
    let without = tracks.iter().filter(|t| t.track_gain.is_none()).count();
    match without {
        0 => {}
        _ if !track_gain => {}
        n if n == tracks.len() => problems.push(msg!("backend.fix.noTrackGain")),
        n => problems.push(msg!("backend.fix.trackGainMissing", count = n)),
    }

    if changes.is_empty() {
        return None;
    }
    // At most one about the album and one about the tracks
    let problem = problems
        .into_iter()
        .reduce(|first, second| msg!("backend.sentences", first = first, second = second))?;
    let mut fix = new_fix(FixKind::Volume, problem);
    fix.changes = changes;
    Some(fix)
}

/// `None` if there is nothing to do, or nothing that could be done.
fn cover_fix(
    report: CoverReport,
    tracks: &[Track],
    gets_cover: impl Fn(&Track, &CoverRef) -> bool,
) -> Option<Fix> {
    let count = tracks.iter().filter(|t| t.cover.is_none()).count();
    let problem = match report.state {
        CoverState::Same if report.options.len() < 2 => return None,
        CoverState::Same => {
            msg!("backend.fix.coverOffered")
        }
        CoverState::Missing if report.options.is_empty() && report.problem.is_none() => {
            return None;
        }
        CoverState::Missing => msg!("backend.fix.noCover"),
        // It might be one in a format that can't be copied
        CoverState::Incomplete if report.options.is_empty() => return None,
        CoverState::Incomplete => msg!("backend.fix.coverMissing", count = count),
        CoverState::Different if count == tracks.len() => {
            msg!("backend.fix.severalImages")
        }
        CoverState::Different => msg!("backend.fix.differentCovers"),
        CoverState::Playlist => msg!("backend.fix.ownCovers"),
    };
    let mut fix = new_fix(FixKind::Cover, problem);
    fix.can_choose = true;
    fix.needs_choice = report.needs_choice;
    if let Some(chosen) = &report.chosen {
        let new = report.options.iter().find(|o| o.id == chosen.id);
        let after = new.map_or(String::new(), |o| format!("{}×{}", o.width, o.height));
        fix.changes = tracks
            .iter()
            .filter(|t| gets_cover(t, chosen))
            .map(|t| {
                let before: Param = match t.cover.as_ref().map(|c| c.size) {
                    None => MISSING.into(),
                    Some(None) => msg!("backend.change.unknownImage").into(),
                    Some(Some((w, h))) => format!("{w}×{h}").into(),
                };
                Change {
                    before: about(&t.file_name, before),
                    after: about(
                        &t.file_name,
                        msg!("backend.change.chosenCover", size = &after),
                    ),
                }
            })
            .collect();
    }
    fix.cover = Some(report);
    Some(fix)
}

/// The value that all songs have.
fn shared_value(values: &[Option<&str>]) -> Option<String> {
    let first = *values.first()?;
    first
        .filter(|_| values.iter().all(|v| *v == first))
        .map(str::to_owned)
}

/// `None` if all the tracks of the album have the same value, and the user wants no other one.
fn check_tag(
    kind: FixKind,
    tracks: &[Track],
    values: &[Option<&str>],
    decided: Option<&str>,
    suggestions: Vec<String>,
) -> Option<Fix> {
    let tag = if kind == FixKind::Artist {
        NameTag::Artist
    } else {
        NameTag::Album
    };
    let decided = decided
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(str::to_owned);
    let missing = values.iter().filter(|v| v.is_none()).count();

    let mut fix = match common_value(values.iter().flatten().map(|v| v.to_string()), tag) {
        Ok(Some(value)) if missing == 0 => {
            let decided = decided.filter(|d| values.iter().any(|v| *v != Some(d)))?;
            let mut fix = new_fix(
                kind,
                match tag {
                    NameTag::Artist => msg!("backend.fix.artistTyped"),
                    NameTag::Album => msg!("backend.fix.albumTyped"),
                },
            );
            fix.names = vec![value];
            fix.chosen_name = Some(decided);
            fix
        }
        Ok(Some(value)) => {
            let mut fix = new_fix(
                kind,
                match tag {
                    NameTag::Artist => msg!("backend.fix.artistMissing", count = missing),
                    NameTag::Album => msg!("backend.fix.albumMissing", count = missing),
                },
            );
            fix.chosen_name = decided.or(Some(value));
            fix
        }
        Ok(None) => {
            let mut fix = new_fix(
                kind,
                match tag {
                    NameTag::Artist => msg!("backend.fix.noArtist"),
                    NameTag::Album => msg!("backend.fix.noAlbum"),
                },
            );
            fix.can_choose = true;
            fix.names = suggestions;
            fix.chosen_name = decided;
            fix
        }
        Err(conflict) => {
            let mut fix = new_fix(
                kind,
                match tag {
                    NameTag::Artist => msg!("backend.fix.differentArtists"),
                    NameTag::Album => msg!("backend.fix.differentAlbums"),
                },
            );
            fix.can_choose = true;
            fix.names = conflict.conflicting_names;
            fix.chosen_name = decided;
            fix
        }
    };
    fix.needs_choice = fix.chosen_name.is_none();
    if let Some(chosen) = &fix.chosen_name {
        fix.changes = tracks
            .iter()
            .zip(values)
            .filter(|(_, value)| **value != Some(chosen))
            .map(|(track, value)| Change {
                before: about(&track.file_name, value.unwrap_or(MISSING)),
                after: about(&track.file_name, chosen),
            })
            .collect();
    }
    Some(fix)
}

fn name_fix(
    kind: FixKind,
    problem: impl Fn(usize) -> Message,
    changes: Vec<Change>,
) -> Option<Fix> {
    if changes.is_empty() {
        return None;
    }
    let mut fix = new_fix(kind, problem(changes.len()));
    fix.changes = changes;
    Some(fix)
}

/// `None` if there is nothing to remove. Only different whitespace is not worth a change.
fn clean_name(
    text: &str,
    album_artist: Option<&str>,
    track: &Track,
    noise: &[String],
) -> Option<String> {
    let mut cleaned = clean_title(text, None, noise);
    // The track's own artist might be written differently than the one of the album
    for artist in [album_artist, track.artist.as_deref()]
        .into_iter()
        .flatten()
    {
        let first = artist.split('\0').next().unwrap_or_default();
        cleaned = clean_title(&cleaned, Some(first), noise);
        cleaned = clean_title(&cleaned, Some(&sanitize_component(first)), noise);
    }
    let original = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (cleaned != original).then_some(cleaned)
}

fn full_name(prefix: &str, name: &str, track: &Track) -> String {
    format!("{prefix}{name}.{}", track.extension)
}

/// "Song (Audio)" and "Song (Video)" can't both become "Song", so those keep their names.
/// Case is ignored, as it is in the file systems of Windows and macOS.
fn without_collisions(tracks: &[Track], mut names: Vec<String>, others: &[String]) -> Vec<String> {
    loop {
        let targets: Vec<String> = tracks
            .iter()
            .zip(&names)
            .map(|(t, name)| full_name(&t.prefix, name, t).to_lowercase())
            .collect();
        let mut counts: HashMap<&str, usize> = HashMap::new();
        let others: Vec<String> = others.iter().map(|o| o.to_lowercase()).collect();
        for target in targets.iter().chain(&others) {
            *counts.entry(target).or_default() += 1;
        }
        let mut reverted = false;
        for (i, track) in tracks.iter().enumerate() {
            if counts[targets[i].as_str()] > 1 && names[i] != track.name {
                names[i] = track.name.clone();
                reverted = true;
            }
        }
        if !reverted {
            return names;
        }
    }
}

struct Numbering {
    numbers: Vec<TrackNumber>,
    file_names: Vec<String>,
}

/// The numbers, if every track has its own.
fn complete(numbers: impl Iterator<Item = Option<TrackNumber>>) -> Option<Vec<TrackNumber>> {
    let numbers: Vec<TrackNumber> = numbers
        .map(|n| n.filter(|&n| n > 0))
        .collect::<Option<_>>()?;
    let distinct: HashSet<_> = numbers.iter().collect();
    (distinct.len() == numbers.len()).then_some(numbers)
}

fn order_by<T: Ord>(count: usize, key: impl Fn(usize) -> T) -> Vec<usize> {
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by_key(|&i| key(i));
    order
}

struct NumberOptions {
    decided: Option<NumberSource>,
    uniform_names: bool,
    order_by_time: bool,
}

/// `names` are the file names without number and extension, `current` the complete ones, and
/// `typed` are the numbers from the user. Songs without any numbers are left alone, unless the
/// time they were saved gives their order.
fn check_numbers(
    tracks: &[Track],
    names: &[String],
    current: &[String],
    typed: &[Option<TrackNumber>],
    options: &NumberOptions,
) -> Option<(Fix, Option<Numbering>)> {
    let count = tracks.len();
    if count == 0 || count > TrackNumber::MAX as usize {
        return None;
    }
    let is_typed = typed.iter().any(Option::is_some);
    let from_tags = complete(tracks.iter().map(|t| t.tag_number));
    let from_names = complete(tracks.iter().map(|t| t.file_number));
    // Typing in what is missing is enough
    let all_typed: Option<Vec<TrackNumber>> = tracks
        .iter()
        .zip(typed)
        .map(|(t, typed)| typed.or(t.tag_number.filter(|&n| n > 0)))
        .collect();

    let mut problem = None;
    // Replaced by `problem` once that is known
    let mut fix = new_fix(FixKind::Numbers, msg!("backend.fix.wrongOrder"));
    let decided = options.decided.filter(|d| *d != NumberSource::Modified);
    let source = match (&from_tags, &from_names) {
        (Some(tags), Some(names)) if tags != names => {
            problem = Some(msg!("backend.fix.numbersDisagree"));
            fix.can_choose = true;
            fix.number_sources = vec![NumberSource::Tags, NumberSource::FileNames];
            decided.or((options.order_by_time || is_typed).then_some(NumberSource::Tags))
        }
        (Some(_), _) => Some(NumberSource::Tags),
        (None, Some(_)) => {
            problem = Some(msg!("backend.fix.numbersIncomplete"));
            Some(NumberSource::FileNames)
        }
        (None, None) if options.order_by_time => {
            problem = Some(msg!("backend.fix.numbersFromTime"));
            Some(NumberSource::Modified)
        }
        (None, None) if is_typed && all_typed.is_some() => Some(NumberSource::Tags),
        (None, None) => return None,
    };
    if is_typed {
        problem = Some(msg!("backend.fix.numbersTyped"));
    }
    fix.chosen_number_source = source;
    let has_problem = problem.is_some();
    if let Some(problem) = problem {
        fix.problem = problem;
    }
    let Some(source) = source else {
        fix.needs_choice = true;
        return Some((fix, None));
    };

    let mut numbers = match source {
        NumberSource::Tags => from_tags.or(all_typed)?,
        NumberSource::FileNames => from_names.clone()?,
        NumberSource::Modified => {
            let mut numbers = vec![0; count];
            let order = order_by(count, |i| (tracks[i].modified, i));
            for (position, i) in order.into_iter().enumerate() {
                numbers[i] = position as TrackNumber + 1;
            }
            numbers
        }
    };
    for (number, typed) in numbers.iter_mut().zip(typed) {
        *number = typed.unwrap_or(*number);
    }

    // Players that ignore the tags sort by name, where "10." comes before "2."
    let is_sorted = order_by(count, |i| current[i].clone()) == order_by(count, |i| numbers[i]);
    let names_disagree = from_names.is_some_and(|n| n != numbers);
    let file_names: Vec<String> = if is_sorted && !names_disagree && !options.uniform_names {
        current.to_vec()
    } else {
        (0..count)
            .map(|i| numbered_name(numbers[i] as usize, &full_name("", &names[i], &tracks[i])))
            .collect()
    };
    if !has_problem && is_sorted {
        fix.problem = msg!("backend.fix.otherNumberForm");
    }

    fix.changes = (0..count)
        .filter(|&i| tracks[i].tag_number != Some(numbers[i]) || file_names[i] != current[i])
        .map(|i| {
            let old = tracks[i]
                .tag_number
                .map_or(MISSING.to_owned(), |n| n.to_string());
            Change {
                before: format!("{old} · {}", current[i]).into(),
                after: format!("{} · {}", numbers[i], file_names[i]).into(),
            }
        })
        .collect();
    if fix.changes.is_empty() {
        return None;
    }
    let numbering = Numbering {
        numbers,
        file_names,
    };
    Some((fix, Some(numbering)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        actions::name_shortener::default_noise_words, backend::id3_wrapper::write_tag_changes,
    };
    use std::path::PathBuf;

    struct TempDir(PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// (file name, artist, album, title, number), where "" and 0 are missing tags
    type TestTrack<'a> = (&'a str, &'a str, &'a str, &'a str, u16);

    fn folder(test: &str, tracks: &[TestTrack]) -> TempDir {
        let root = std::env::temp_dir().join(format!("varnisher-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Folder")).unwrap();
        for &(file, artist, album, title, number) in tracks {
            let path = root.join("Folder").join(file);
            fs::write(&path, b"").unwrap();
            let text = |t: &str| (!t.is_empty()).then(|| t.to_owned());
            let tags = TagChanges {
                artist: text(artist),
                album: text(album),
                title: text(title),
                number: (number > 0).then_some(number),
                ..Default::default()
            };
            if !tags.is_empty() {
                write_tag_changes(&path, &tags).unwrap();
            }
        }
        TempDir(root)
    }

    fn options() -> CheckOptions {
        CheckOptions {
            noise_words: default_noise_words(),
            ..Default::default()
        }
    }

    fn check(dir: &TempDir, decisions: &RepairDecisions) -> FolderRepair {
        check_folder(&dir.0.join("Folder"), decisions, &options()).unwrap()
    }

    fn check_uniform(dir: &TempDir, decisions: &RepairDecisions) -> FolderRepair {
        let options = CheckOptions {
            uniform_names: true,
            ..options()
        };
        check_folder(&dir.0.join("Folder"), decisions, &options).unwrap()
    }

    fn kinds(repair: &FolderRepair) -> Vec<FixKind> {
        repair.report.fixes.iter().map(|f| f.kind).collect()
    }

    fn targets(repair: &FolderRepair) -> Vec<&str> {
        repair
            .tracks
            .iter()
            .map(|t| t.target_name.as_str())
            .collect()
    }

    #[test]
    fn songs_without_the_same_album_volume_get_the_measured_one() {
        use crate::backend::loudness::MeasuredFile;
        let dir = folder(
            "repair-volume",
            &[
                ("01. One.mp3", "A", "B", "One", 1),
                ("02. Two.mp3", "A", "B", "Two", 2),
            ],
        );
        let path = dir.0.join("Folder");
        let files = ["01. One.mp3", "02. Two.mp3"];
        let gain = ReplayGain {
            gain_hundredths: -652,
            peak_millionths: 988_312,
        };
        let measure = || MeasuredGain {
            gain,
            files: files.map(|f| MeasuredFile::read(&path, f).unwrap()).into(),
            tracks: vec![None, None],
        };
        let volume = |decisions: &RepairDecisions| {
            let repair = check(&dir, decisions);
            let report = &repair.report;
            let fix = report.fixes.iter().find(|f| f.kind == FixKind::Volume);
            let tags: Vec<_> = repair.tracks.iter().map(|t| t.tags.album_gain).collect();
            let problem = fix.map(|f| f.problem.clone());
            (
                report.needs_volume,
                problem,
                tags,
                report.volume_problem.is_some(),
            )
        };

        // Measured later, in the background
        let none = RepairDecisions::default();
        assert_eq!(volume(&none), (true, None, vec![None, None], false));

        let mut decisions = RepairDecisions {
            measured_gain: Some(measure()),
            ..Default::default()
        };
        let problem = Some(msg!("backend.fix.noAlbumGain"));
        let all = vec![Some(gain); 2];
        assert_eq!(volume(&decisions), (true, problem, all, false));
        decisions.skipped = vec![FixKind::Volume];
        assert_eq!(volume(&decisions).2, [None, None]);

        // One song is done, and both were changed since they were measured
        let changes = TagChanges {
            album_gain: Some(gain),
            ..Default::default()
        };
        write_tag_changes(&path.join(files[0]), &changes).unwrap();
        assert_eq!(volume(&none), (true, None, vec![None, None], false));
        let decisions = RepairDecisions {
            measured_gain: Some(measure()),
            ..Default::default()
        };
        let problem = Some(msg!("backend.fix.albumGainMissing", count = 1usize));
        assert_eq!(
            volume(&decisions),
            (true, problem, vec![None, Some(gain)], false)
        );

        // Done, so a measurement isn't needed any more
        write_tag_changes(&path.join(files[1]), &changes).unwrap();
        assert_eq!(volume(&decisions), (false, None, vec![None, None], false));

        // A different value in one of them
        let other = TagChanges {
            album_gain: Some(ReplayGain {
                gain_hundredths: 100,
                ..gain
            }),
            ..Default::default()
        };
        write_tag_changes(&path.join(files[1]), &other).unwrap();
        assert_eq!(volume(&decisions), (true, None, vec![None, None], true));
        let decisions = RepairDecisions {
            measured_gain: Some(measure()),
            ..Default::default()
        };
        let problem = Some(msg!("backend.fix.albumGainDiffers"));
        assert_eq!(
            volume(&decisions),
            (true, problem, vec![None, Some(gain)], false)
        );
    }

    #[test]
    fn track_volume_is_added_only_when_asked_for() {
        use crate::backend::loudness::MeasuredFile;
        let dir = folder(
            "repair-track-volume",
            &[
                ("01. One.mp3", "A", "B", "One", 1),
                ("02. Two.mp3", "A", "B", "Two", 2),
            ],
        );
        let path = dir.0.join("Folder");
        let files = ["01. One.mp3", "02. Two.mp3"];
        let gain = |gain_hundredths| ReplayGain {
            gain_hundredths,
            peak_millionths: 900_000,
        };
        // Both already have the same album gain
        let changes = TagChanges {
            album_gain: Some(gain(-652)),
            ..Default::default()
        };
        for file in files {
            write_tag_changes(&path.join(file), &changes).unwrap();
        }
        let measure = || MeasuredGain {
            gain: gain(-652),
            files: files.map(|f| MeasuredFile::read(&path, f).unwrap()).into(),
            tracks: vec![Some(gain(-500)), Some(gain(-700))],
        };
        let check = |decisions: &RepairDecisions, track_gain| {
            let options = CheckOptions {
                track_gain,
                ..options()
            };
            check_folder(&path, decisions, &options).unwrap()
        };

        let none = RepairDecisions::default();
        assert!(!check(&none, false).report.needs_volume);
        assert!(check(&none, true).report.needs_volume);

        let decisions = RepairDecisions {
            measured_gain: Some(measure()),
            ..Default::default()
        };
        // Without track gains there is nothing to do
        assert!(check(&decisions, false).report.fixes.is_empty());

        let repair = check(&decisions, true);
        let fix = &repair.report.fixes[0];
        assert_eq!(fix.problem, msg!("backend.fix.noTrackGain"));
        let gains_of_one = |track: &str| {
            let gains = msg!("backend.change.gains", album = "-6.52 dB", track = track);
            about("01. One.mp3", gains)
        };
        assert_eq!(
            (fix.changes[0].before.clone(), fix.changes[0].after.clone()),
            (gains_of_one("–"), gains_of_one("-5.00 dB"))
        );
        let tags: Vec<_> = repair
            .tracks
            .iter()
            .map(|t| (t.tags.album_gain, t.tags.track_gain))
            .collect();
        assert_eq!(tags, [(None, Some(gain(-500))), (None, Some(gain(-700)))]);

        // Done
        for (file, track) in files.iter().zip([-500, -700]) {
            let changes = TagChanges {
                track_gain: Some(gain(track)),
                ..Default::default()
            };
            write_tag_changes(&path.join(file), &changes).unwrap();
        }
        assert!(!check(&none, true).report.needs_volume);
    }

    #[test]
    fn a_cover_found_online_is_only_offered_if_the_tracks_share_one() {
        use crate::actions::cover_art::{CoverChoice, option_from_image};
        use crate::backend::cover::{CoverRef, CoverSource, test_image, to_cover};
        let dir = folder(
            "repair-online-cover",
            &[
                ("01. One.mp3", "A", "B", "One", 1),
                ("02. Two.mp3", "A", "B", "Two", 2),
            ],
        );
        let path = dir.0.join("Folder");
        let shared = TagChanges {
            cover: Some(std::sync::Arc::new(to_cover(test_image(1)).unwrap())),
            ..Default::default()
        };
        for file in ["01. One.mp3", "02. Two.mp3"] {
            write_tag_changes(&path.join(file), &shared).unwrap();
        }
        let repair = check(&dir, &RepairDecisions::default());
        assert!(repair.report.fixes.is_empty());
        let search = repair.report.cover_search.as_ref().unwrap();
        assert_eq!((search.artist.as_str(), search.album.as_str()), ("A", "B"));

        // Downloads are kept outside of the library
        let image = dir.0.join("download.png");
        fs::write(&image, test_image(5)).unwrap();
        let mut online = option_from_image(&image).unwrap();
        online.source = CoverSource::Download { path: image };
        let mut decisions = RepairDecisions {
            online_cover: Some(online.clone()),
            ..Default::default()
        };
        let repair = check(&dir, &decisions);
        let fix = &repair.report.fixes[0];
        assert_eq!(fix.kind, FixKind::Cover);
        assert!(!fix.enabled && !fix.needs_choice && fix.changes.is_empty());
        assert!(repair.tracks.iter().all(|t| !t.gets_cover));

        decisions.cover = Some(CoverChoice::Use(CoverRef {
            id: online.id.clone(),
            source: online.source.clone(),
        }));
        let repair = check(&dir, &decisions);
        let fix = &repair.report.fixes[0];
        assert!(fix.enabled && fix.changes.len() == 2);
        assert!(repair.tracks.iter().all(|t| t.gets_cover));
    }

    #[test]
    fn tags_that_rules_match_are_removed() {
        use crate::backend::tag_rules::TagRule;
        use id3::{TagLike, Version, frame::Comment};
        let dir = folder(
            "repair-unwanted",
            &[
                ("01. One.mp3", "A", "B", "One", 1),
                ("02. Two.mp3", "A", "B", "Two", 2),
            ],
        );
        let path = dir.0.join("Folder");
        let one = path.join("01. One.mp3");
        let mut tag = id3::Tag::read_from_path(&one).unwrap();
        tag.add_frame(Comment {
            lang: "eng".to_owned(),
            description: String::new(),
            text: "https://www.youtube.com/watch?v=1".to_owned(),
        });
        tag.write_to_path(&one, Version::Id3v24).unwrap();

        let rules = [TagRule {
            frame: "COMM".to_owned(),
            pattern: "youtube".to_owned(),
        }];
        let with_rules = CheckOptions {
            tag_rules: TagRules::compile(&rules).unwrap(),
            ..options()
        };
        let check =
            |decisions: &RepairDecisions| check_folder(&path, decisions, &with_rules).unwrap();

        // Without rules nothing is unwanted
        assert!(
            !kinds(&check_folder(&path, &RepairDecisions::default(), &options()).unwrap())
                .contains(&FixKind::Tags)
        );

        let repair = check(&RepairDecisions::default());
        let fix = repair
            .report
            .fixes
            .iter()
            .find(|f| f.kind == FixKind::Tags)
            .unwrap();
        assert_eq!(fix.problem, msg!("backend.fix.tags", count = 1usize));
        assert_eq!(
            fix.changes[0].before,
            about("01. One.mp3", "COMM “https://www.youtube.com/watch?v=1”")
        );
        assert_eq!(
            fix.changes[0].after,
            about("01. One.mp3", msg!("backend.change.removed"))
        );
        let removed: Vec<usize> = repair.tracks.iter().map(|t| t.tags.remove.len()).collect();
        assert_eq!(removed, [1, 0]);

        let skipped = RepairDecisions {
            skipped: vec![FixKind::Tags],
            ..Default::default()
        };
        assert!(
            check(&skipped)
                .tracks
                .iter()
                .all(|t| t.tags.remove.is_empty())
        );

        write_tag_changes(&one, &repair.tracks[0].tags).unwrap();
        assert!(!kinds(&check(&RepairDecisions::default())).contains(&FixKind::Tags));
    }

    #[test]
    fn found_genres_replace_the_old_ones_of_albums_only() {
        use id3::{TagLike, Version};
        let dir = folder(
            "repair-genres",
            &[
                ("01. One.mp3", "A", "B", "One", 1),
                ("02. Two.mp3", "A", "B", "Two", 2),
            ],
        );
        let path = dir.0.join("Folder");
        let one = path.join("01. One.mp3");
        let mut tag = id3::Tag::read_from_path(&one).unwrap();
        tag.set_genre("Music");
        tag.write_to_path(&one, Version::Id3v24).unwrap();
        let check =
            |decisions: &RepairDecisions| check_folder(&path, decisions, &options()).unwrap();

        let found = RepairDecisions {
            online_genres: Some(vec!["jazz".to_owned(), "cool jazz".to_owned()]),
            ..Default::default()
        };
        let repair = check(&found);
        let fix = repair
            .report
            .fixes
            .iter()
            .find(|f| f.kind == FixKind::Genres)
            .unwrap();
        assert_eq!(
            fix.problem,
            msg!("backend.fix.genres", genres = "jazz, cool jazz")
        );
        let lines: Vec<(Param, Param)> = fix
            .changes
            .iter()
            .map(|c| (c.before.clone(), c.after.clone()))
            .collect();
        assert_eq!(
            lines,
            [
                (
                    about("01. One.mp3", "Music"),
                    about("01. One.mp3", "jazz; cool jazz")
                ),
                (
                    about("02. Two.mp3", "–"),
                    about("02. Two.mp3", "jazz; cool jazz")
                ),
            ]
        );

        let skipped = RepairDecisions {
            skipped: vec![FixKind::Genres],
            ..found.clone()
        };
        assert!(
            check(&skipped)
                .tracks
                .iter()
                .all(|t| t.tags.genres.is_none())
        );
        let playlist = RepairDecisions {
            kind: Some(FolderKind::Playlist),
            ..found.clone()
        };
        assert!(!kinds(&check(&playlist)).contains(&FixKind::Genres));

        for track in &repair.tracks {
            write_tag_changes(&path.join(&track.file_name), &track.tags).unwrap();
        }
        let written = id3::Tag::read_from_path(&one).unwrap();
        assert_eq!(written.genres(), Some(vec!["jazz", "cool jazz"]));
        assert!(!kinds(&check(&found)).contains(&FixKind::Genres));
    }

    #[test]
    fn instrumental_songs_need_no_lyrics() {
        let dir = folder(
            "repair-instrumental",
            &[
                ("01. One.mp3", "A", "B", "One", 1),
                ("02. Two.mp3", "A", "B", "Two", 2),
            ],
        );
        let tags = TagChanges {
            instrumental: Some(true),
            ..Default::default()
        };
        write_tag_changes(&dir.0.join("Folder/01. One.mp3"), &tags).unwrap();
        // Found before it was marked
        let found = LyricsRef {
            id: String::new(),
            path: PathBuf::from("found"),
            state: LyricsState::Timed,
        };
        let decisions = RepairDecisions {
            online_lyrics: [("01. One.mp3".to_owned(), found)].into(),
            ..Default::default()
        };
        let repair = check(&dir, &decisions);
        let queries = &repair.report.lyrics_queries;
        assert_eq!(queries.len(), 1);
        assert_eq!(queries[0].title, "Two");
        assert!(repair.tracks.iter().all(|t| t.lyrics.is_none()));
    }

    #[test]
    fn found_lyrics_are_used_if_they_are_better() {
        use crate::backend::lyrics::Lyrics;
        let dir = folder(
            "repair-lyrics",
            &[
                ("01. One.mp3", "A", "B", "A - One", 1),
                ("02. Two.mp3", "A", "B", "Two", 2),
                ("03. Three.mp3", "A", "B", "Three", 3),
            ],
        );
        let files = ["01. One.mp3", "02. Two.mp3", "03. Three.mp3"];
        for (file, text) in [(files[1], "Words"), (files[2], "[00:01.00]Words")] {
            let lyrics = Lyrics::parse(text);
            let tags = TagChanges {
                lyrics,
                ..Default::default()
            };
            write_tag_changes(&dir.0.join("Folder").join(file), &tags).unwrap();
        }
        let queries = check(&dir, &RepairDecisions::default())
            .report
            .lyrics_queries;
        let searched: Vec<_> = queries
            .iter()
            .map(|q| (q.file.as_str(), q.title.as_str()))
            .collect();
        assert_eq!(searched, [(files[0], "One"), (files[1], "Two")]);

        for (state, expected) in [
            (LyricsState::Plain, [true, false, false]),
            (LyricsState::Timed, [true, true, false]),
        ] {
            let found = |file: &str| LyricsRef {
                id: String::new(),
                path: PathBuf::from(file),
                state,
            };
            let mut decisions = RepairDecisions {
                online_lyrics: files.map(|f| (f.to_owned(), found(f))).into(),
                ..Default::default()
            };
            let repair = check(&dir, &decisions);
            let gets_lyrics = |r: &FolderRepair| -> Vec<bool> {
                r.tracks.iter().map(|t| t.lyrics.is_some()).collect()
            };
            assert_eq!(gets_lyrics(&repair), expected);
            let fix = repair.report.fixes.last().unwrap();
            assert_eq!((fix.kind, fix.needs_choice), (FixKind::Lyrics, false));
            decisions.skipped = vec![FixKind::Lyrics];
            assert_eq!(gets_lyrics(&check(&dir, &decisions)), [false; 3]);
        }
    }

    #[test]
    fn healthy_folder_has_no_fixes() {
        let dir = folder(
            "repair-healthy",
            &[
                ("01. One.mp3", "A", "B", "One", 1),
                ("02. Searching....mp3", "A", "B", "Searching...", 2),
            ],
        );
        let repair = check(&dir, &RepairDecisions::default());
        assert!(repair.report.fixes.is_empty(), "{:?}", repair.report.fixes);
        assert!(repair.tracks.iter().all(|t| t.tags.is_empty()));
        assert_eq!(targets(&repair), ["01. One.mp3", "02. Searching....mp3"]);
    }

    #[test]
    fn missing_tags_are_filled_in_but_conflicts_need_a_choice() {
        let dir = folder(
            "repair-tags",
            &[
                ("1. X.mp3", "Band", "First", "X", 1),
                ("2. Y.mp3", "", "Second", "Y", 2),
                ("3. Z.mp3", "Band", "First", "Z", 3),
            ],
        );
        let repair = check(&dir, &RepairDecisions::default());
        assert_eq!(kinds(&repair), [FixKind::Artist, FixKind::Album]);
        assert!(repair.report.fixes[0].enabled);
        assert!(repair.report.fixes[1].needs_choice && !repair.report.fixes[1].enabled);
        assert_eq!(repair.report.fixes[1].names, ["First", "Second"]);
        assert_eq!(repair.tracks[1].tags.artist.as_deref(), Some("Band"));
        assert!(repair.tracks.iter().all(|t| t.tags.album.is_none()));

        let decisions = RepairDecisions {
            album: Some("First".to_owned()),
            skipped: vec![FixKind::Artist],
            ..Default::default()
        };
        let repair = check(&dir, &decisions);
        assert_eq!(repair.tracks[1].tags.album.as_deref(), Some("First"));
        assert!(repair.tracks[0].tags.is_empty(), "already has the album");
        assert!(repair.tracks[1].tags.artist.is_none(), "was skipped");
    }

    #[test]
    fn playlist_keeps_its_artists_and_cleans_titles_with_the_one_of_each_track() {
        let dir = folder(
            "repair-playlist",
            &[
                ("01. Muse - Uprising.mp3", "Muse", "P", "Muse - Uprising", 1),
                ("02. Yellow.mp3", "Coldplay", "Q", "Yellow (HD)", 2),
            ],
        );
        let repair = check(&dir, &RepairDecisions::default());
        assert_eq!(repair.report.kind, FolderKind::Playlist);
        assert_eq!(kinds(&repair), [FixKind::Titles, FixKind::FileNames]);
        assert_eq!(targets(&repair), ["01. Uprising.mp3", "02. Yellow.mp3"]);
        assert_eq!(repair.tracks[0].tags.title.as_deref(), Some("Uprising"));
        assert_eq!(repair.tracks[1].tags.title.as_deref(), Some("Yellow"));

        let as_album = RepairDecisions {
            kind: Some(FolderKind::Album),
            ..Default::default()
        };
        assert_eq!(kinds(&check(&dir, &as_album))[0], FixKind::Artist);
    }

    #[test]
    fn one_complete_numbering_is_used_for_the_other() {
        let dir = folder(
            "repair-numbers-names",
            &[
                ("T001-B.mp3", "A", "C", "B", 0),
                ("T002-A.mp3", "A", "C", "A", 7),
            ],
        );
        let repair = check(&dir, &RepairDecisions::default());
        assert_eq!(kinds(&repair), [FixKind::Numbers]);
        assert_eq!(targets(&repair), ["T001-B.mp3", "T002-A.mp3"]);
        assert_eq!(repair.tracks[0].tags.number, Some(1));
        assert_eq!(repair.tracks[1].tags.number, Some(2));

        let dir = folder(
            "repair-numbers-tags",
            &[
                ("99 Luftballons.mp3", "A", "C", "99 Luftballons", 2),
                ("Zebra.mp3", "A", "C", "Zebra", 1),
            ],
        );
        let repair = check(&dir, &RepairDecisions::default());
        let expected = ["T002-99 Luftballons.mp3", "T001-Zebra.mp3"];
        assert_eq!(targets(&repair), expected);
    }

    #[test]
    fn file_names_that_sort_wrong_get_sortable_numbers() {
        let names: Vec<String> = (1..=10).map(|n| format!("{n}. Song.mp3")).collect();
        let tracks: Vec<TestTrack> = names
            .iter()
            .zip(1..)
            .map(|(name, n)| (name.as_str(), "A", "B", "Song", n))
            .collect();
        let dir = folder("repair-numbers-sort", &tracks);
        let repair = check(&dir, &RepairDecisions::default());
        assert_eq!(kinds(&repair), [FixKind::Numbers]);
        for track in &repair.tracks {
            let number: usize = track.file_name.split('.').next().unwrap().parse().unwrap();
            assert_eq!(track.target_name, format!("T{number:03}-Song.mp3"));
        }
    }

    #[test]
    fn uniform_names_replace_every_other_form() {
        let dir = folder(
            "repair-uniform",
            &[
                ("01. A - One.mp3", "A", "B", "One", 1),
                ("02 - Two.mp3", "A", "B", "Two", 2),
                ("T003-Three.mp3", "A", "B", "Three", 3),
            ],
        );
        assert!(!kinds(&check(&dir, &RepairDecisions::default())).contains(&FixKind::Numbers));

        let repair = check_uniform(&dir, &RepairDecisions::default());
        let expected = ["T001-One.mp3", "T002-Two.mp3", "T003-Three.mp3"];
        assert_eq!(kinds(&repair), [FixKind::FileNames, FixKind::Numbers]);
        assert_eq!(targets(&repair), expected);
        assert!(repair.tracks.iter().all(|t| t.tags.is_empty()));
        assert_eq!(repair.report.fixes[1].changes.len(), 2);

        let skipped = RepairDecisions {
            skipped: vec![FixKind::Numbers],
            ..Default::default()
        };
        assert_eq!(targets(&check_uniform(&dir, &skipped))[0], "01. One.mp3");
    }

    #[test]
    fn uniform_names_are_not_changed_again_and_never_guess_an_order() {
        let dir = folder(
            "repair-uniform-done",
            &[
                ("T001-One.mp3", "A", "B", "One", 1),
                ("T002-Two.mp3", "A", "B", "Two", 2),
            ],
        );
        let repair = check_uniform(&dir, &RepairDecisions::default());
        assert!(repair.report.fixes.is_empty(), "{:?}", repair.report.fixes);

        let dir = folder(
            "repair-uniform-none",
            &[("a.mp3", "A", "B", "a", 0), ("b.mp3", "A", "B", "b", 0)],
        );
        let repair = check_uniform(&dir, &RepairDecisions::default());
        assert!(repair.report.fixes.is_empty(), "{:?}", repair.report.fixes);
        assert_eq!(targets(&repair), ["a.mp3", "b.mp3"]);
    }

    #[test]
    fn disagreeing_or_missing_numbers_need_a_choice() {
        let dir = folder(
            "repair-numbers-disagree",
            &[
                ("T001-X.mp3", "A", "B", "X", 2),
                ("T002-Y.mp3", "A", "B", "Y", 1),
            ],
        );
        let repair = check(&dir, &RepairDecisions::default());
        assert!(repair.report.fixes[0].needs_choice);
        assert_eq!(targets(&repair), ["T001-X.mp3", "T002-Y.mp3"]);
        let decisions = RepairDecisions {
            numbering: Some(NumberSource::Tags),
            ..Default::default()
        };
        let repair = check(&dir, &decisions);
        assert_eq!(targets(&repair), ["T002-X.mp3", "T001-Y.mp3"]);

        // New songs are copied without a question, but it can still be changed
        let options = CheckOptions {
            order_by_time: true,
            ..options()
        };
        let check_new = |decisions: &RepairDecisions| {
            check_folder(&dir.0.join("Folder"), decisions, &options).unwrap()
        };
        let repair = check_new(&RepairDecisions::default());
        assert!(repair.report.fixes[0].can_choose && repair.report.fixes[0].enabled);
        assert_eq!(targets(&repair), ["T002-X.mp3", "T001-Y.mp3"]);
        let repair = check_new(&RepairDecisions {
            numbering: Some(NumberSource::FileNames),
            ..Default::default()
        });
        assert_eq!(targets(&repair), ["T001-X.mp3", "T002-Y.mp3"]);
        assert_eq!(repair.tracks[0].tags.number, Some(1));
    }

    #[test]
    fn songs_without_numbers_are_ordered_by_time_only_when_they_are_new() {
        use std::time::Duration;
        let dir = folder(
            "repair-numbers-time",
            &[
                ("a.mp3", "A", "B", "a", 0),
                ("b.mp3", "A", "B", "b", 7),
                ("c.mp3", "A", "B", "c", 0),
            ],
        );
        for (file, seconds) in [("a.mp3", 300), ("b.mp3", 100), ("c.mp3", 200)] {
            let path = dir.0.join("Folder").join(file);
            let file = fs::File::options().write(true).open(path).unwrap();
            let time = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
            file.set_modified(time).unwrap();
        }
        let repair = check(&dir, &RepairDecisions::default());
        assert!(repair.report.fixes.is_empty(), "{:?}", repair.report.fixes);

        let options = CheckOptions {
            order_by_time: true,
            uniform_names: true,
            ..options()
        };
        let mut decisions = RepairDecisions::default();
        let path = dir.0.join("Folder");
        let repair = check_folder(&path, &decisions, &options).unwrap();
        assert_eq!(kinds(&repair), [FixKind::Numbers]);
        assert!(repair.report.fixes[0].enabled);
        assert_eq!(targets(&repair), ["T003-a.mp3", "T001-b.mp3", "T002-c.mp3"]);

        // Without the first one, the others move up
        let left_out = TrackEdit {
            left_out: true,
            ..Default::default()
        };
        decisions.tracks.insert("b.mp3".to_owned(), left_out);
        let repair = check_folder(&path, &decisions, &options).unwrap();
        assert_eq!(targets(&repair), ["T002-a.mp3", "T001-c.mp3"]);
        assert_eq!(repair.left_out, ["b.mp3"]);
        assert_eq!(repair.report.track_count, 3);
        let songs: Vec<bool> = repair.report.songs.iter().map(|s| s.left_out).collect();
        assert_eq!(songs, [false, true, false]);
    }

    #[test]
    fn what_the_user_typed_wins() {
        let dir = folder(
            "repair-typed",
            &[
                ("01. X (HD).mp3", "A", "B", "X (HD)", 1),
                ("02. Y.mp3", "A", "B", "Y", 2),
            ],
        );
        let edit = |title: Option<&str>, number| TrackEdit {
            title: title.map(str::to_owned),
            number,
            left_out: false,
        };
        let mut decisions = RepairDecisions {
            artist: Some(" Other ".to_owned()),
            ..Default::default()
        };
        // Would be removed as noise, if it wasn't typed in
        let keep = edit(Some("X (HD)"), None);
        decisions.tracks.insert("01. X (HD).mp3".to_owned(), keep);
        let new = edit(Some("New"), Some(5));
        decisions.tracks.insert("02. Y.mp3".to_owned(), new);
        let repair = check(&dir, &decisions);
        let expected = [FixKind::Artist, FixKind::FileNames, FixKind::Numbers];
        assert_eq!(kinds(&repair), expected);
        assert_eq!(targets(&repair), ["T001-X.mp3", "T005-Y.mp3"]);
        let tags: Vec<&TagChanges> = repair.tracks.iter().map(|t| &t.tags).collect();
        assert_eq!((tags[0].title.as_deref(), tags[0].number), (None, None));
        assert_eq!(tags[1].title.as_deref(), Some("New"));
        assert_eq!(tags[1].number, Some(5));
        assert!(tags.iter().all(|t| t.artist.as_deref() == Some("Other")));
        assert_eq!(repair.report.songs[1].title.as_deref(), Some("New"));

        // The same as before is not a change
        let same = RepairDecisions {
            artist: Some("A".to_owned()),
            ..Default::default()
        };
        assert!(!kinds(&check(&dir, &same)).contains(&FixKind::Artist));
    }

    #[test]
    fn problems_that_are_switched_off_are_not_reported() {
        use crate::backend::cover::test_image;
        let dir = folder(
            "repair-disabled",
            &[
                ("01. X (HD).mp3", "A", "", "X (HD)", 1),
                ("02. Y.mp3", "A", "", "Y", 2),
                ("03. Z.mp3", "C", "", "Z", 3),
            ],
        );
        fs::write(dir.0.join("Folder/cover.jpg"), test_image(1)).unwrap();
        let all = [
            FixKind::Artist,
            FixKind::Album,
            FixKind::Cover,
            FixKind::Titles,
            FixKind::FileNames,
        ];
        assert_eq!(kinds(&check(&dir, &RepairDecisions::default())), all);
        let options = CheckOptions {
            disabled: all.to_vec(),
            ..options()
        };
        let path = dir.0.join("Folder");
        let repair = check_folder(&path, &RepairDecisions::default(), &options).unwrap();
        assert!(repair.report.fixes.is_empty(), "{:?}", repair.report.fixes);
        assert!(!repair.report.is_album_missing && repair.cover.is_none());
        assert!(
            repair
                .tracks
                .iter()
                .all(|t| t.tags.is_empty() && !t.gets_cover)
        );
    }

    #[test]
    fn names_that_would_become_the_same_are_kept() {
        let dir = folder(
            "repair-collision",
            &[
                ("Song (Audio).mp3", "A", "B", "Song", 1),
                ("Song (Video).mp3", "A", "B", "Song", 2),
            ],
        );
        let repair = check(&dir, &RepairDecisions::default());
        assert!(repair.report.fixes.is_empty());
        assert_eq!(targets(&repair), ["Song (Audio).mp3", "Song (Video).mp3"]);
    }

    #[test]
    fn album_found_online_is_only_a_suggestion() {
        let dir = folder("repair-online", &[("01. X.mp3", "A", "", "X", 1)]);
        let repair = check(&dir, &RepairDecisions::default());
        assert!(repair.report.is_album_missing);
        assert_eq!(repair.report.fixes[0].names, ["Folder"]);

        let decisions = RepairDecisions {
            online_album: Some("Found".to_owned()),
            ..Default::default()
        };
        let repair = check(&dir, &decisions);
        assert_eq!(repair.report.fixes[0].names, ["Found", "Folder"]);
        assert!(repair.report.fixes[0].needs_choice);
        assert!(repair.tracks[0].tags.is_empty());
    }

    #[test]
    fn covers_are_filled_in_and_playlists_ask_for_an_image() {
        use crate::backend::cover::{test_image, to_cover};
        let dir = folder(
            "repair-covers",
            &[
                ("01. X.mp3", "A", "B", "X", 1),
                ("02. Y.mp3", "A", "B", "Y", 2),
                ("03. Z.mp3", "A", "B", "Z", 3),
            ],
        );
        let query = check(&dir, &RepairDecisions::default()).report.cover_query;
        let expected = CoverQuery {
            artist: "A".to_owned(),
            album: "B".to_owned(),
        };
        assert_eq!(query, Some(expected));

        let set_cover = |file: &str, variant| {
            let changes = TagChanges {
                cover: Some(to_cover(test_image(variant)).unwrap().into()),
                ..Default::default()
            };
            write_tag_changes(&dir.0.join("Folder").join(file), &changes).unwrap();
        };
        set_cover("02. Y.mp3", 1);
        let repair = check(&dir, &RepairDecisions::default());
        assert_eq!(kinds(&repair), [FixKind::Cover]);
        assert!(repair.report.fixes[0].enabled && repair.cover.is_some());
        let changed: Vec<bool> = repair.tracks.iter().map(|t| t.gets_cover).collect();
        assert_eq!(changed, [true, false, true]);

        set_cover("01. X.mp3", 2);
        set_cover("03. Z.mp3", 3);
        let repair = check(&dir, &RepairDecisions::default());
        assert!(repair.report.fixes[0].needs_choice && repair.cover.is_none());
        let state = repair.report.fixes[0].cover.as_ref().unwrap().state;
        assert_eq!(state, CoverState::Playlist);

        let keep = RepairDecisions {
            cover: Some(CoverChoice::Keep),
            ..Default::default()
        };
        let fix = &check(&dir, &keep).report.fixes[0];
        assert!(!fix.needs_choice && !fix.enabled);
    }
}
