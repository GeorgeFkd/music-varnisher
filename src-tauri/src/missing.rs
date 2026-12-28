//! The Repair page: what wasn't found online, and filling it in by hand.

use crate::repair::{WRITING, write_tags_in_place};
use crate::songs::{Listed, Songs, follow};
use crate::types::{FolderSearch, MissingItem, RecordRequest, SearchAnswer, SongOutcome};
use music_varnisher::backend::duration::read_duration_seconds;
use music_varnisher::backend::id3_wrapper::{TagChanges, read_lyrics_text, read_track_tags};
use music_varnisher::backend::lrclib::Lrclib;
use music_varnisher::backend::lyrics::{Lyrics, LyricsState, load_lyrics, read_lyrics};
use music_varnisher::backend::lyrics_lookup::{
    LyricsAnswer, LyricsCatalog, SongQuery, find_lyrics_again,
};
use music_varnisher::backend::missing_list::{
    MissingEntry, MissingKind, MissingList, MissingState, read_missing_list, update_missing_list,
};
use music_varnisher::message::{Message, raw};
use music_varnisher::paths::{expand_tilde, get_only_audio_files, is_folder_path, is_plain_name};
use music_varnisher::{is_audio_and_supported, msg};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use tauri::Manager;

/// More than that is most likely a mistake.
const MAX_TYPED_GENRES: usize = 10;

pub fn missing_list_path(app: &tauri::AppHandle) -> Result<PathBuf, Message> {
    let dir = app
        .path()
        .data_dir()
        .map_err(|e| msg!("backend.config.noDataFolder", reason = raw(e)))?;
    Ok(dir.join("music-varnisher").join("missing.json"))
}

/// Reading and writing files would block the window.
async fn run<T: Send + 'static>(
    app: tauri::AppHandle,
    task: impl FnOnce(&Path) -> Result<T, Message> + Send + 'static,
) -> Result<T, Message> {
    let list_file = missing_list_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || task(&list_file))
        .await
        .map_err(|e| msg!("backend.error.crashed", reason = raw(e)))?
}

#[tauri::command]
pub async fn list_missing(
    app: tauri::AppHandle,
    library_folder: String,
) -> Result<Vec<MissingItem>, Message> {
    run(app, move |list| {
        let library = expand_tilde(library_folder.trim());
        // The songs can't be followed while they are being written
        if let Ok(_writing) = WRITING.try_lock()
            && library.is_absolute()
            && library.is_dir()
        {
            follow_missing(list, &library)?;
        }
        list_impl(list)
    })
    .await
}

/// Songs and albums that were moved are looked for in the library by their names.
fn follow_missing(list_file: &Path, library: &Path) -> Result<(), Message> {
    let songs = Songs::read(library);
    update_missing_list(list_file, |list| {
        follow(&mut list.entries, &songs);
    })
}

impl Listed for MissingEntry {
    fn path(&self) -> &Path {
        &self.path
    }

    fn set_path(&mut self, path: PathBuf) {
        self.path = path;
    }

    fn places(&self, songs: &Songs) -> Vec<PathBuf> {
        let (artist, album) = (self.artist.as_deref(), self.album.as_deref());
        match self.kind {
            MissingKind::Genres => songs.find_folders(artist, album),
            MissingKind::Lyrics => songs.find(artist, album, self.title.as_deref().into_iter()),
        }
    }

    /// What the user decided about it still counts.
    fn absorb(&mut self, other: Self) {
        if self.state == MissingState::Open {
            self.state = other.state;
        }
        self.searched_at = self.searched_at.max(other.searched_at);
    }
}

/// For songs that stay where they are, as soon as they were searched.
#[tauri::command]
pub async fn record_missing(app: tauri::AppHandle, req: RecordRequest) -> Result<(), Message> {
    run(app, move |list| record_impl(list, &req)).await
}

/// All songs of the folder get the genres.
#[tauri::command]
pub async fn save_missing_genres(
    app: tauri::AppHandle,
    path: PathBuf,
    genres: String,
) -> Result<(), Message> {
    run(app, move |list| save_genres_impl(list, &path, &genres)).await
}

#[tauri::command]
pub async fn save_missing_lyrics(
    app: tauri::AppHandle,
    path: PathBuf,
    text: String,
) -> Result<(), Message> {
    run(app, move |list| save_lyrics_impl(list, &path, &text)).await
}

/// Asks again for the lyrics of one song, and writes them if they are better than what it has.
#[tauri::command]
pub async fn search_lyrics_again(
    app: tauri::AppHandle,
    path: PathBuf,
    cache_file: String,
) -> Result<SearchAnswer, Message> {
    run(app, move |list| {
        let cache_dir = expand_tilde(cache_file.trim()).with_file_name("lyrics");
        search_again(list, &path, &cache_dir, &Lrclib)
    })
    .await
}

/// The lyrics that a song of the list has now.
#[tauri::command]
pub async fn current_lyrics(app: tauri::AppHandle, path: PathBuf) -> Result<String, Message> {
    run(app, move |list| {
        listed(list, MissingKind::Lyrics, &path)?;
        read_lyrics_text(&path)
            .map(Option::unwrap_or_default)
            .map_err(|e| cannot_read(&path, e))
    })
    .await
}

/// From a file that the user chose.
#[tauri::command]
pub async fn load_lyrics_text(path: PathBuf) -> Result<String, Message> {
    read_lyrics(&path).map(|lyrics| lyrics.text)
}

#[tauri::command]
pub async fn set_missing_state(
    app: tauri::AppHandle,
    kind: MissingKind,
    paths: Vec<PathBuf>,
    state: MissingState,
) -> Result<(), Message> {
    run(app, move |list| set_state(list, kind, &paths, state)).await
}

/// `false` removes the mark and lists the songs again.
#[tauri::command]
pub async fn mark_instrumental(
    app: tauri::AppHandle,
    paths: Vec<PathBuf>,
    is_instrumental: bool,
) -> Result<(), Message> {
    run(app, move |list| {
        mark_instrumental_impl(list, &paths, is_instrumental)
    })
    .await
}

#[tauri::command]
pub async fn remove_missing(
    app: tauri::AppHandle,
    kind: MissingKind,
    path: PathBuf,
) -> Result<(), Message> {
    run(app, move |list_file| {
        update_missing_list(list_file, |list| {
            list.entries.retain(|e| !e.is(kind, &path));
        })
    })
    .await
}

fn cannot_read(path: &Path, reason: Box<dyn std::error::Error>) -> Message {
    msg!(
        "backend.reason.cannotRead",
        path = path,
        reason = Message::from_error(reason)
    )
}

fn set_state(
    list_file: &Path,
    kind: MissingKind,
    paths: &[PathBuf],
    state: MissingState,
) -> Result<(), Message> {
    update_missing_list(list_file, |list| {
        for entry in &mut list.entries {
            if entry.kind == kind && paths.contains(&entry.path) {
                entry.state = state;
            }
        }
    })
}

/// Only what is on the list may be read or changed.
fn listed(list_file: &Path, kind: MissingKind, path: &Path) -> Result<MissingEntry, Message> {
    read_missing_list(list_file)?
        .find(kind, path)
        .cloned()
        .ok_or_else(|| msg!("backend.missing.notListed", path = path))
}

/// What the files have now decides, as they can be changed by other programs.
fn list_impl(list_file: &Path) -> Result<Vec<MissingItem>, Message> {
    let list = read_missing_list(list_file)?;
    let items = list
        .entries
        .into_iter()
        .filter(|e| e.state != MissingState::Saved && !is_named_instrumental(e))
        .map(|entry| match entry.kind {
            MissingKind::Genres => Some(describe_folder(entry)),
            MissingKind::Lyrics => describe_song(entry),
        })
        .flatten()
        .collect();
    Ok(items)
}

/// The online service only knows some of them, but often the name says it.
fn is_named_instrumental(entry: &MissingEntry) -> bool {
    let names = [&entry.title, &entry.album];
    entry.kind == MissingKind::Lyrics
        && names.into_iter().flatten().any(|name| {
            name.to_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .any(|word| matches!(word, "instrumental" | "instrumentals"))
        })
}

/// `None` if it has timed lyrics now, or other programs marked it as instrumental.
fn describe_song(mut entry: MissingEntry) -> Option<MissingItem> {
    let folder = entry.path.parent().unwrap_or(Path::new("")).to_owned();
    let (lyrics, problem) = if entry.path.is_file() {
        match read_track_tags(&entry.path) {
            Ok(tags) if tags.lyrics == LyricsState::Timed => return None,
            Ok(tags) => {
                match entry.state {
                    MissingState::Open if tags.is_instrumental => return None,
                    // The mark was removed by another program
                    MissingState::Instrumental if !tags.is_instrumental => {
                        entry.state = MissingState::Open;
                    }
                    _ => {}
                }
                (tags.lyrics, None)
            }
            Err(e) => (LyricsState::None, Some(cannot_read(&entry.path, e))),
        }
    } else {
        let gone = msg!("backend.missing.gone", path = &entry.path);
        (LyricsState::None, Some(gone))
    };
    Some(MissingItem {
        entry,
        folder,
        lyrics,
        genres: Vec::new(),
        songs: 1,
        problem,
    })
}

fn describe_folder(entry: MissingEntry) -> MissingItem {
    let files = songs_in(&entry.path);
    let mut genres: Vec<String> = Vec::new();
    for file in &files {
        // Songs that can't be read are reported when saving
        for genre in read_track_tags(file).map(|t| t.genres).unwrap_or_default() {
            if !genres.contains(&genre) {
                genres.push(genre);
            }
        }
    }
    let problem = files
        .is_empty()
        .then(|| msg!("backend.missing.gone", path = &entry.path));
    MissingItem {
        folder: entry.path.clone(),
        entry,
        lyrics: LyricsState::None,
        genres,
        songs: files.len(),
        problem,
    }
}

fn songs_in(folder: &Path) -> Vec<PathBuf> {
    if !folder.is_dir() {
        return Vec::new();
    }
    let mut files: Vec<PathBuf> = get_only_audio_files(folder)
        .iter()
        .map(|e| e.path())
        .collect();
    files.sort();
    files
}

fn record_impl(list_file: &Path, req: &RecordRequest) -> Result<(), Message> {
    let folder = expand_tilde(req.library_folder.trim()).join(&req.folder);
    let songs = &req.search.songs;
    if !is_folder_path(&req.folder) || !songs.iter().all(|s| is_plain_name(&s.file)) {
        return Err(msg!("backend.error.invalidFolder", path = &folder));
    }
    let mut search = req.search.clone();
    // Lyrics that were found but not written yet are no reason to list a song
    search.songs.retain(|song| {
        song.outcome != SongOutcome::Plain
            || read_track_tags(&folder.join(&song.file))
                .is_ok_and(|tags| tags.lyrics != LyricsState::None)
    });
    update_missing_list(list_file, |list| {
        record_search(list, &search, &folder, |file| Some(folder.join(file)));
    })
}

/// `place_of` gives the path of a song, `None` for the ones that weren't written.
pub fn record_search(
    list: &mut MissingList,
    search: &FolderSearch,
    folder: &Path,
    place_of: impl Fn(&str) -> Option<PathBuf>,
) {
    if let Some(is_missing) = search.genres_missing {
        if is_missing {
            list.add(MissingEntry {
                kind: MissingKind::Genres,
                path: folder.to_owned(),
                artist: search.artist.clone(),
                album: search.album.clone(),
                title: None,
                state: MissingState::Open,
                searched_at: None,
            });
        } else {
            list.remove_open(MissingKind::Genres, folder);
        }
    }
    for song in &search.songs {
        let Some(path) = place_of(&song.file) else {
            continue;
        };
        if song.outcome == SongOutcome::Found {
            list.remove_open(MissingKind::Lyrics, &path);
            continue;
        }
        list.add(MissingEntry {
            kind: MissingKind::Lyrics,
            path,
            artist: Some(song.artist.clone()),
            album: song.album.clone(),
            title: Some(song.title.clone()),
            state: MissingState::Open,
            searched_at: None,
        });
    }
}

/// As in "rock, indie rock". The same genre in another case counts as the same.
fn parse_genres(text: &str) -> Result<Vec<String>, Message> {
    let mut seen = HashSet::new();
    let genres: Vec<String> = text
        .split([',', ';', '\n'])
        .map(str::trim)
        .filter(|g| !g.is_empty() && seen.insert(g.to_lowercase()))
        .map(str::to_owned)
        .collect();
    let is_bad = |g: &String| g.len() > 100 || g.chars().any(char::is_control);
    if genres.is_empty() || genres.len() > MAX_TYPED_GENRES || genres.iter().any(is_bad) {
        return Err(msg!(
            "backend.missing.invalidGenres",
            max = MAX_TYPED_GENRES
        ));
    }
    Ok(genres)
}

fn save_genres_impl(list_file: &Path, folder: &Path, genres: &str) -> Result<(), Message> {
    let genres = parse_genres(genres)?;
    listed(list_file, MissingKind::Genres, folder)?;
    let files = songs_in(folder);
    if files.is_empty() {
        return Err(msg!("backend.missing.gone", path = folder));
    }
    let tags = TagChanges {
        genres: Some(genres),
        ..Default::default()
    };
    // Writing replaces the tags of a file that can't be read, so all are read first
    for file in &files {
        read_track_tags(file).map_err(|e| cannot_read(file, e))?;
    }
    for file in &files {
        write_tags_in_place(file, tags.clone())?;
    }
    set_state(
        list_file,
        MissingKind::Genres,
        &[folder.to_owned()],
        MissingState::Saved,
    )
}

fn search_again(
    list_file: &Path,
    file: &Path,
    cache_dir: &Path,
    catalog: &dyn LyricsCatalog,
) -> Result<SearchAnswer, Message> {
    let entry = listed(list_file, MissingKind::Lyrics, file)?;
    check_song(file)?;
    let tags = read_track_tags(file).map_err(|e| cannot_read(file, e))?;
    let (Some(artist), Some(title)) = (tags.artist.or(entry.artist), tags.title.or(entry.title))
    else {
        return Ok(SearchAnswer::NotFound);
    };
    let song = SongQuery {
        artist,
        title,
        album: tags.album.or(entry.album),
        seconds: read_duration_seconds(file),
    };
    // Only if there was nothing, `None` removes the time of an earlier search
    let set_searched = |time: Option<SystemTime>| {
        let seconds = time.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok());
        update_missing_list(list_file, |list| {
            for entry in &mut list.entries {
                if entry.is(MissingKind::Lyrics, file) {
                    entry.searched_at = seconds.map(|s| s.as_secs());
                }
            }
        })
    };
    let is_done = |answer| {
        update_missing_list(list_file, |list| {
            list.remove_open(MissingKind::Lyrics, file);
        })
        .map(|()| answer)
    };
    match find_lyrics_again(catalog, cache_dir, &song).map_err(|e| e.into_message())? {
        LyricsAnswer::Found(found) if found.improves(tags.lyrics) => {
            let changes = TagChanges {
                lyrics: Some(load_lyrics(&found)?),
                ..Default::default()
            };
            write_tags_in_place(file, changes)?;
            match found.state {
                LyricsState::Timed => is_done(SearchAnswer::Timed),
                // Still on the list, with the other ones that have no times
                _ => set_searched(None).map(|()| SearchAnswer::Plain),
            }
        }
        LyricsAnswer::Instrumental => is_done(SearchAnswer::Instrumental),
        LyricsAnswer::Found(_) | LyricsAnswer::NotFound => {
            set_searched(Some(SystemTime::now())).map(|()| SearchAnswer::NotFound)
        }
    }
}

/// Writes it to the tags, or removes it from them.
fn mark_instrumental_impl(
    list_file: &Path,
    files: &[PathBuf],
    is_instrumental: bool,
) -> Result<(), Message> {
    for file in files {
        listed(list_file, MissingKind::Lyrics, file)?;
        check_song(file)?;
    }
    let tags = TagChanges {
        instrumental: Some(is_instrumental),
        ..Default::default()
    };
    let mut done = 0;
    let mut result = Ok(());
    for file in files {
        result = write_tags_in_place(file, tags.clone());
        if result.is_err() {
            break;
        }
        done += 1;
    }
    let state = match is_instrumental {
        true => MissingState::Instrumental,
        false => MissingState::Open,
    };
    // Also if it stopped halfway
    set_state(list_file, MissingKind::Lyrics, &files[..done], state)?;
    result
}

/// Writing would replace the tags of a file that can't be read.
fn check_song(file: &Path) -> Result<(), Message> {
    if !file.is_file() || !is_audio_and_supported(file) {
        return Err(msg!("backend.missing.gone", path = file));
    }
    read_track_tags(file)
        .map(|_| ())
        .map_err(|e| cannot_read(file, e))
}

fn save_lyrics_impl(list_file: &Path, file: &Path, text: &str) -> Result<(), Message> {
    let lyrics = Lyrics::parse(text).ok_or_else(|| msg!("backend.missing.emptyLyrics"))?;
    listed(list_file, MissingKind::Lyrics, file)?;
    check_song(file)?;
    let tags = TagChanges {
        lyrics: Some(lyrics),
        ..Default::default()
    };
    write_tags_in_place(file, tags)?;
    set_state(
        list_file,
        MissingKind::Lyrics,
        &[file.to_owned()],
        MissingState::Saved,
    )
}

/// The user filled in the genres of this folder, so they aren't replaced by found ones.
pub fn has_own_genres(list_file: &Path, folder: &Path) -> bool {
    read_missing_list(list_file).is_ok_and(|list| {
        list.find(MissingKind::Genres, folder)
            .is_some_and(|e| e.state == MissingState::Saved)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SearchedSong;
    use music_varnisher::backend::id3_wrapper::{ErrorType, write_tag_changes};
    use music_varnisher::backend::lyrics_lookup::SongLyrics;
    use std::fs;
    use std::time::Duration;

    struct TempDir(PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn old_time() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000)
    }

    fn create_library(test: &str) -> TempDir {
        let root = std::env::temp_dir().join(format!("varnisher-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for title in ["One", "Two", "Three"] {
            let file = root.join("Album").join(format!("{title}.mp3"));
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, b"audio").unwrap();
            let tags = TagChanges {
                title: Some(title.to_owned()),
                genres: Some(vec!["Music".to_owned()]),
                ..Default::default()
            };
            write_tag_changes(&file, &tags).unwrap();
            let opened = fs::OpenOptions::new().write(true).open(&file).unwrap();
            opened.set_modified(old_time()).unwrap();
        }
        TempDir(root)
    }

    fn request(root: &TempDir, songs: &[(&str, SongOutcome)]) -> RecordRequest {
        RecordRequest {
            library_folder: root.0.to_string_lossy().into_owned(),
            folder: "Album".to_owned(),
            search: FolderSearch {
                artist: Some("Band".to_owned()),
                album: Some("Album".to_owned()),
                genres_missing: Some(true),
                songs: songs
                    .iter()
                    .map(|(title, outcome)| SearchedSong {
                        file: format!("{title}.mp3"),
                        artist: "Band".to_owned(),
                        title: title.to_string(),
                        album: None,
                        outcome: *outcome,
                    })
                    .collect(),
            },
        }
    }

    fn listed_titles(list: &Path) -> Vec<(String, LyricsState)> {
        list_impl(list)
            .unwrap()
            .into_iter()
            .map(|i| (i.entry.title.unwrap_or("genres".to_owned()), i.lyrics))
            .collect()
    }

    #[test]
    fn saving_fills_in_the_songs_and_nothing_else() {
        let root = create_library("missing-save");
        let list = root.0.join("missing.json");
        let req = request(
            &root,
            &[
                ("One", SongOutcome::Missing),
                ("Two", SongOutcome::Missing),
                // Found, but not in the file yet
                ("Three", SongOutcome::Plain),
            ],
        );
        record_impl(&list, &req).unwrap();
        let none = LyricsState::None;
        let titles = |names: &[&str]| -> Vec<(String, LyricsState)> {
            names.iter().map(|n| (n.to_string(), none)).collect()
        };
        assert_eq!(listed_titles(&list), titles(&["genres", "One", "Two"]));
        assert_eq!(list_impl(&list).unwrap()[0].genres, ["Music"]);

        let folder = root.0.join("Album");
        let file = |title: &str| folder.join(format!("{title}.mp3"));
        save_genres_impl(&list, &folder, " rock,indie rock; Rock,").unwrap();
        save_lyrics_impl(&list, &file("One"), "[00:01.00]La\n[00:02.00]Le").unwrap();
        save_lyrics_impl(&list, &file("Two"), "La\nLe").unwrap();
        for (title, lyrics) in [
            ("One", LyricsState::Timed),
            ("Two", LyricsState::Plain),
            ("Three", LyricsState::None),
        ] {
            let tags = read_track_tags(&file(title)).unwrap();
            assert_eq!(tags.genres, ["rock", "indie rock"]);
            assert_eq!(tags.title.as_deref(), Some(title));
            assert_eq!(tags.lyrics, lyrics);
            assert!(fs::read(file(title)).unwrap().ends_with(b"audio"));
            let modified = fs::metadata(file(title)).unwrap().modified().unwrap();
            assert_eq!(modified, old_time());
        }
        assert_eq!(
            read_lyrics_text(&file("Two")).unwrap().as_deref(),
            Some("La\nLe")
        );
        assert!(has_own_genres(&list, &folder));

        // Another check doesn't list them again
        record_impl(&list, &req).unwrap();
        assert_eq!(listed_titles(&list), []);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 3);
    }

    #[test]
    fn the_files_decide_what_is_listed() {
        let root = create_library("missing-list");
        let list = root.0.join("missing.json");
        let songs = ["One", "Two", "Three"].map(|t| (t, SongOutcome::Missing));
        record_impl(&list, &request(&root, &songs)).unwrap();
        // Other programs changed them
        let write = |title: &str, text: &str| {
            let tags = TagChanges {
                lyrics: Lyrics::parse(text),
                ..Default::default()
            };
            write_tag_changes(&root.0.join(format!("Album/{title}.mp3")), &tags).unwrap();
        };
        write("One", "[00:01.00]La");
        write("Two", "La");
        fs::remove_file(root.0.join("Album/Three.mp3")).unwrap();
        let items = list_impl(&list).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[1].lyrics, LyricsState::Plain);
        assert!(items[1].problem.is_none() && items[2].problem.is_some());

        let two = root.0.join("Album/Two.mp3");
        set_state(&list, MissingKind::Lyrics, &[two], MissingState::NotNeeded).unwrap();
        record_impl(&list, &request(&root, &songs)).unwrap();
        let state = list_impl(&list).unwrap()[1].entry.state;
        assert_eq!(state, MissingState::NotNeeded);

        let mut found = request(&root, &[("Three", SongOutcome::Found)]);
        found.search.genres_missing = Some(false);
        record_impl(&list, &found).unwrap();
        assert_eq!(list_impl(&list).unwrap().len(), 1);
    }

    #[test]
    fn songs_that_say_they_are_instrumental_are_left_out() {
        let root = create_library("missing-instrumental");
        let list = root.0.join("missing.json");
        let songs = ["One", "Two", "Three"].map(|t| (t, SongOutcome::Missing));
        let mut req = request(&root, &songs);
        req.search.songs[0].title = "One (INSTRUMENTAL)".to_owned();
        req.search.songs[1].album = Some("Beats: Instrumentals".to_owned());
        req.search.songs[2].title = "Instrumentality".to_owned();
        record_impl(&list, &req).unwrap();
        let titles: Vec<String> = listed_titles(&list).into_iter().map(|t| t.0).collect();
        assert_eq!(titles, ["genres", "Instrumentality"]);
    }

    #[test]
    fn instrumental_songs_are_marked_in_their_tags() {
        let root = create_library("missing-mark");
        let list = root.0.join("missing.json");
        let songs = ["One", "Two", "Three"].map(|t| (t, SongOutcome::Missing));
        record_impl(&list, &request(&root, &songs)).unwrap();
        let file = |title: &str| root.0.join(format!("Album/{title}.mp3"));
        let states = || -> Vec<(String, MissingState)> {
            let songs = list_impl(&list).unwrap().into_iter();
            songs
                .filter_map(|i| Some((i.entry.title?, i.entry.state)))
                .collect()
        };
        let state_of = |title: &str| states().into_iter().find(|s| s.0 == title).map(|s| s.1);

        mark_instrumental_impl(&list, &[file("One"), file("Two")], true).unwrap();
        assert_eq!(state_of("One"), Some(MissingState::Instrumental));
        assert_eq!(state_of("Three"), Some(MissingState::Open));
        let tags = read_track_tags(&file("One")).unwrap();
        assert!(tags.is_instrumental);
        assert_eq!(
            (tags.title.as_deref(), tags.genres),
            (Some("One"), vec!["Music".to_owned()])
        );
        let modified = fs::metadata(file("One")).unwrap().modified().unwrap();
        assert_eq!(modified, old_time());

        mark_instrumental_impl(&list, &[file("One")], false).unwrap();
        assert!(!read_track_tags(&file("One")).unwrap().is_instrumental);
        assert_eq!(state_of("One"), Some(MissingState::Open));

        // By other programs
        let mark = |title: &str, value| {
            let tags = TagChanges {
                instrumental: Some(value),
                ..Default::default()
            };
            write_tag_changes(&file(title), &tags).unwrap();
        };
        mark("Two", false);
        assert_eq!(state_of("Two"), Some(MissingState::Open));
        mark("Three", true);
        assert_eq!(state_of("Three"), None);

        // Nothing is changed if one of them can't be
        fs::remove_file(file("Three")).unwrap();
        assert!(mark_instrumental_impl(&list, &[file("One"), file("Three")], true).is_err());
        assert!(!read_track_tags(&file("One")).unwrap().is_instrumental);
    }

    #[test]
    fn moved_songs_and_albums_keep_their_entries() {
        let root = create_library("missing-moved");
        let list = root.0.join("missing.json");
        let folder = root.0.join("Album");
        for title in ["One", "Two", "Three"] {
            let tags = TagChanges {
                artist: Some("Band".to_owned()),
                album: Some("Album".to_owned()),
                ..Default::default()
            };
            write_tag_changes(&folder.join(format!("{title}.mp3")), &tags).unwrap();
        }
        let songs = ["One", "Two"].map(|t| (t, SongOutcome::Missing));
        record_impl(&list, &request(&root, &songs)).unwrap();
        save_genres_impl(&list, &folder, "rock").unwrap();
        let two = [folder.join("Two.mp3")];
        set_state(&list, MissingKind::Lyrics, &two, MissingState::NotNeeded).unwrap();

        // Copied to the library, the first ones are still there
        let library = root.0.join("Library");
        let moved = library.join("Band/Renamed");
        fs::create_dir_all(&moved).unwrap();
        for title in ["One", "Two", "Three"] {
            let file = format!("{title}.mp3");
            fs::copy(folder.join(&file), moved.join(format!("T-{file}"))).unwrap();
        }
        let before = read_missing_list(&list).unwrap();
        follow_missing(&list, &library).unwrap();
        assert_eq!(read_missing_list(&list).unwrap(), before);

        // The library was checked before the first ones were deleted
        let mut req = request(&root, &[("T-Two", SongOutcome::Missing)]);
        req.library_folder = library.to_string_lossy().into_owned();
        req.folder = "Band/Renamed".to_owned();
        req.search.songs[0].title = "Two".to_owned();
        req.search.genres_missing = None;
        record_impl(&list, &req).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        follow_missing(&list, &library).unwrap();
        let entries = read_missing_list(&list).unwrap().entries;
        assert_eq!(entries.len(), 3);
        let state_of = |kind, path: &Path| {
            let entry = entries.iter().find(|e| e.is(kind, path));
            entry.map(|e| e.state)
        };
        let lyrics = |file: &str| state_of(MissingKind::Lyrics, &moved.join(file));
        assert_eq!(
            state_of(MissingKind::Genres, &moved),
            Some(MissingState::Saved)
        );
        assert_eq!(lyrics("T-One.mp3"), Some(MissingState::Open));
        assert_eq!(lyrics("T-Two.mp3"), Some(MissingState::NotNeeded));
        assert!(has_own_genres(&list, &moved));
    }

    struct Catalog(Vec<SongLyrics>);

    impl LyricsCatalog for Catalog {
        fn find_exact(&self, _: &SongQuery) -> Result<Option<SongLyrics>, ErrorType> {
            Ok(None)
        }

        fn search(&self, song: &SongQuery) -> Result<Vec<SongLyrics>, ErrorType> {
            if song.title == "Three" {
                return Err("offline".into());
            }
            Ok(self.0.clone())
        }
    }

    #[test]
    fn lyrics_that_were_added_online_are_written() {
        let root = create_library("missing-again");
        let list = root.0.join("missing.json");
        let cache = root.0.join("lyrics");
        let songs = ["One", "Two", "Three"].map(|t| (t, SongOutcome::Missing));
        record_impl(&list, &request(&root, &songs)).unwrap();
        let song = |title: &str, is_instrumental| SongLyrics {
            artist: "Band".to_owned(),
            title: title.to_owned(),
            is_instrumental,
            plain: (!is_instrumental).then(|| "La".to_owned()),
            ..Default::default()
        };
        let search = |title: &str, catalog: Vec<SongLyrics>| {
            let file = root.0.join(format!("Album/{title}.mp3"));
            search_again(&list, &file, &cache, &Catalog(catalog))
        };
        let searched_at = |title: &str| {
            let items = list_impl(&list).unwrap().into_iter();
            let mut entries = items.map(|i| i.entry);
            let entry = entries.find(|e| e.title.as_deref() == Some(title));
            entry.unwrap().searched_at
        };
        assert_eq!(search("One", vec![]), Ok(SearchAnswer::NotFound));
        assert!(searched_at("One").is_some_and(|t| t > 1_700_000_000));
        let added = || vec![song("One", false), song("Two", true)];
        assert_eq!(search("One", added()), Ok(SearchAnswer::Plain));
        assert_eq!(searched_at("One"), None);
        let file = root.0.join("Album/One.mp3");
        assert_eq!(read_lyrics_text(&file).unwrap().as_deref(), Some("La"));
        assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), old_time());
        // Nothing better than what it has now
        assert_eq!(search("One", added()), Ok(SearchAnswer::NotFound));
        assert_eq!(search("Two", added()), Ok(SearchAnswer::Instrumental));
        assert!(search("Three", added()).is_err());
        // There was no answer
        assert_eq!(searched_at("Three"), None);
        assert!(search("Four", added()).is_err());
        let expected = [
            ("genres", LyricsState::None),
            ("One", LyricsState::Plain),
            ("Three", LyricsState::None),
        ];
        assert_eq!(
            listed_titles(&list),
            expected.map(|(t, l)| (t.to_owned(), l))
        );
    }

    #[test]
    fn only_listed_files_are_changed() {
        let root = create_library("missing-refused");
        let list = root.0.join("missing.json");
        let folder = root.0.join("Album");
        let file = folder.join("One.mp3");
        let before = fs::read(&file).unwrap();
        for error in [
            save_genres_impl(&list, &folder, "rock").unwrap_err(),
            save_lyrics_impl(&list, &file, "La").unwrap_err(),
            mark_instrumental_impl(&list, &[file.clone()], true).unwrap_err(),
        ] {
            assert_eq!(error.id, "backend.missing.notListed");
        }
        record_impl(&list, &request(&root, &[("One", SongOutcome::Missing)])).unwrap();
        let too_many: Vec<String> = (0..11).map(|n| n.to_string()).collect();
        for genres in [" , ", "a\0b", &too_many.join(",")] {
            assert!(save_genres_impl(&list, &folder, genres).is_err());
        }
        assert!(save_lyrics_impl(&list, &file, " \n").is_err());
        assert_eq!(fs::read(&file).unwrap(), before);
        assert_eq!(listed_titles(&list).len(), 2);

        let mut outside = request(&root, &[]);
        outside.folder = "../Album".to_owned();
        assert!(record_impl(&list, &outside).is_err());
    }
}
