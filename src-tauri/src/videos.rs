//! The official videos of the library, and replacing them with the audio version of the song.

use crate::missing::missing_list_path;
use crate::repair::{TEMP_NAME, WRITING, remove_left_temp, write_tags_in_place};
use crate::songs::{Listed, Songs, follow};
use crate::types::{ReplaceRequest, Replaced, ReplacementPreview, VideoItem};
use music_varnisher::backend::duration::read_duration_seconds;
use music_varnisher::backend::id3_wrapper::{
    TagChanges, TrackTags, read_lyrics_text, read_track_tags, write_tags_of_replaced,
};
use music_varnisher::backend::loudness::measure_album;
use music_varnisher::backend::lrclib::Lrclib;
use music_varnisher::backend::lyrics::{Lyrics, LyricsState, load_lyrics};
use music_varnisher::backend::lyrics_lookup::{LyricsAnswer, SongQuery, find_lyrics_cached};
use music_varnisher::backend::missing_list::update_missing_list;
use music_varnisher::backend::video_list::{
    OfficialVideo, change_video_list, read_video_list, remove_from_video_list,
};
use music_varnisher::message::{Message, raw};
use music_varnisher::paths::{expand_tilde, get_only_audio_files};
use music_varnisher::{is_audio_and_supported, msg};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

async fn run<T: Send + 'static>(
    task: impl FnOnce() -> Result<T, Message> + Send + 'static,
) -> Result<T, Message> {
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|e| msg!("backend.error.crashed", reason = raw(e)))?
}

/// Songs that were moved are looked for in `library_folder`, and their new place is remembered.
#[tauri::command]
pub async fn list_videos(
    list_file: String,
    library_folder: String,
) -> Result<Vec<VideoItem>, Message> {
    run(move || {
        let list_file = expand_tilde(list_file.trim());
        let library = expand_tilde(library_folder.trim());
        // The songs can't be followed while they are being written
        let videos = match WRITING.try_lock() {
            Ok(_writing) if library.is_absolute() && library.is_dir() => {
                let songs = Songs::read(&library);
                change_video_list(&list_file, |videos| follow(videos, &songs))?
            }
            _ => read_video_list(&list_file)?,
        };
        let describe = |video: OfficialVideo| VideoItem {
            folder: video.file.parent().unwrap_or(Path::new("")).to_owned(),
            is_gone: !video.file.is_file(),
            video,
        };
        Ok(videos.into_iter().map(describe).collect())
    })
    .await
}

impl Listed for OfficialVideo {
    fn path(&self) -> &Path {
        &self.file
    }

    fn set_path(&mut self, path: PathBuf) {
        self.file = path;
    }

    fn places(&self, songs: &Songs) -> Vec<PathBuf> {
        let titles = [Some(self.title.as_str()), self.original_title.as_deref()];
        songs.find(
            self.artist.as_deref(),
            self.album.as_deref(),
            titles.into_iter().flatten(),
        )
    }
}

/// Only from the list, the file stays as it is.
#[tauri::command]
pub async fn remove_video(list_file: String, file: PathBuf) -> Result<(), Message> {
    run(move || remove_from_video_list(&expand_tilde(list_file.trim()), &file)).await
}

/// For the user to notice a wrong file before anything is changed.
#[tauri::command]
pub async fn preview_replacement(
    list_file: String,
    file: PathBuf,
    new_file: PathBuf,
) -> Result<ReplacementPreview, Message> {
    run(move || {
        find_listed(&expand_tilde(list_file.trim()), &file)?;
        check_files(&file, &new_file)?;
        Ok(ReplacementPreview {
            old_seconds: read_duration_seconds(&file),
            new_seconds: read_seconds(&new_file)?,
        })
    })
    .await
}

#[tauri::command]
pub async fn replace_video(
    app: tauri::AppHandle,
    req: ReplaceRequest,
) -> Result<Replaced, Message> {
    let missing_file = missing_list_path(&app)?;
    run(move || {
        let list_file = expand_tilde(req.list_file.trim());
        let seconds = read_seconds(&req.new_file)?;
        let lyrics_dir = expand_tilde(req.cache_file.trim()).with_file_name("lyrics");
        let find_lyrics = |tags: &TrackTags| {
            let (Some(artist), Some(title)) = (&tags.artist, &tags.title) else {
                return Ok(None);
            };
            if !req.find_lyrics {
                return Ok(None);
            }
            let song = SongQuery {
                artist: artist.clone(),
                title: title.clone(),
                album: tags.album.clone(),
                seconds: Some(seconds),
            };
            match find_lyrics_cached(&Lrclib, &lyrics_dir, &song) {
                Ok(LyricsAnswer::Found(lyrics)) => load_lyrics(&lyrics).map(Some),
                Ok(_) => Ok(None),
                Err(e) => Err(e.into_message()),
            }
        };
        let backup_dir = missing_file.with_file_name("replaced-videos");
        let mut replaced = replace(
            &list_file,
            &backup_dir,
            &req.file,
            &req.new_file,
            find_lyrics,
        )?;
        // What was filled in was for the other version
        let forgotten = update_missing_list(&missing_file, |list| list.forget_saved(&req.file));
        replaced.notes.extend(forgotten.err());
        Ok(replaced)
    })
    .await
}

fn cannot_read(path: &Path, reason: Message) -> Message {
    msg!("backend.reason.cannotRead", path = path, reason = reason)
}

/// Only what is on the list may be replaced.
fn find_listed(list_file: &Path, file: &Path) -> Result<OfficialVideo, Message> {
    read_video_list(list_file)?
        .into_iter()
        .find(|v| v.file == file)
        .ok_or_else(|| msg!("backend.missing.notListed", path = file))
}

fn read_seconds(file: &Path) -> Result<u32, Message> {
    read_duration_seconds(file).ok_or_else(|| msg!("backend.videos.noAudio", path = file))
}

fn check_files(file: &Path, new_file: &Path) -> Result<(), Message> {
    if !file.is_file() {
        return Err(msg!("backend.missing.gone", path = file));
    }
    if !new_file.is_file() || !is_audio_and_supported(new_file) {
        return Err(msg!("backend.videos.noAudio", path = new_file));
    }
    let real = |path: &Path| {
        fs::canonicalize(path).map_err(|e| cannot_read(path, Message::from_error(e.into())))
    };
    if real(file)? == real(new_file)? {
        return Err(msg!("backend.videos.sameFile"));
    }
    Ok(())
}

/// `file` gets the audio of `new_file` and keeps its name and tags. An `Err` means that nothing
/// was changed.
fn replace(
    list_file: &Path,
    backup_dir: &Path,
    file: &Path,
    new_file: &Path,
    find_lyrics: impl FnOnce(&TrackTags) -> Result<Option<Lyrics>, Message>,
) -> Result<Replaced, Message> {
    let video = find_listed(list_file, file)?;
    check_files(file, new_file)?;
    let read =
        |path: &Path| read_track_tags(path).map_err(|e| cannot_read(path, Message::from_error(e)));
    let mut old = read(file)?;
    read(new_file)?;
    old.title.get_or_insert(video.title);

    let mut notes = Vec::new();
    let found = find_lyrics(&old).unwrap_or_else(|e| {
        notes.push(e);
        None
    });
    let lyrics = pick_lyrics(file, new_file, found);

    let failed = |e: Box<dyn std::error::Error>| {
        msg!(
            "backend.videos.cannotReplace",
            path = file,
            reason = Message::from_error(e)
        )
    };
    let temp = file.with_file_name(TEMP_NAME);
    remove_left_temp(&temp).map_err(failed)?;
    let result = prepare(&temp, file, new_file, &old, lyrics.as_ref())
        .and_then(|()| back_up(file, backup_dir))
        .and_then(|backup| {
            fs::rename(&temp, file).inspect_err(|_| {
                let _ = fs::remove_file(&backup);
            })?;
            Ok(backup)
        });
    let backup = result.map_err(|e| {
        let _ = fs::remove_file(&temp);
        failed(e)
    })?;

    // The song is in its place, so from here on problems are only reported
    notes.extend(remove_from_video_list(list_file, file).err());
    if old.album_gain.is_some() || old.track_gain.is_some() {
        notes.extend(update_volume(file, &old).err());
    }
    Ok(Replaced { backup, notes })
}

/// Times only fit the version they were made for, but the words of the video are most likely
/// the same.
fn pick_lyrics(file: &Path, new_file: &Path, found: Option<Lyrics>) -> Option<Lyrics> {
    let lyrics_of = |path| Lyrics::parse(&read_lyrics_text(path).ok()??);
    let own = lyrics_of(new_file);
    let old = lyrics_of(file).and_then(|l| l.without_times());
    let mut all: Vec<Lyrics> = [own, found, old].into_iter().flatten().collect();
    let best = all.iter().position(|l| l.state() == LyricsState::Timed);
    (!all.is_empty()).then(|| all.swap_remove(best.unwrap_or(0)))
}

/// The finished song, next to the one it replaces.
fn prepare(
    temp: &Path,
    file: &Path,
    new_file: &Path,
    old: &TrackTags,
    lyrics: Option<&Lyrics>,
) -> Result<(), Box<dyn std::error::Error>> {
    // Not `fs::copy`, as downloads can have other permissions
    io::copy(&mut File::open(new_file)?, &mut File::create(temp)?)?;
    let title = old.title.as_deref().unwrap_or_default();
    write_tags_of_replaced(temp, file, title, lyrics)?;
    let metadata = fs::metadata(file)?;
    let written = File::options().write(true).open(temp)?;
    // Songs without numbers are ordered by it. Otherwise it's new, so that players notice it.
    if old.number.is_none() {
        written.set_modified(metadata.modified()?)?;
    }
    fs::set_permissions(temp, metadata.permissions())?;
    // On the disk before the original goes away
    written.sync_all()?;
    Ok(())
}

/// Copied, as the folder can be on another drive.
fn back_up(file: &Path, backup_dir: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    fs::create_dir_all(backup_dir)?;
    let name_of = |path: Option<&Path>| -> String {
        let name = path.and_then(Path::file_name).unwrap_or_default();
        name.to_string_lossy().into_owned()
    };
    let name = format!("{} - {}", name_of(file.parent()), name_of(Some(file)));
    let (stem, extension) = name.rsplit_once('.').unwrap_or((&name, "mp3"));
    let mut backup = backup_dir.join(&name);
    let mut number = 2;
    let mut target = loop {
        match File::create_new(&backup) {
            Ok(target) => break target,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                backup = backup_dir.join(format!("{stem} ({number}).{extension}"));
                number += 1;
            }
            Err(e) => return Err(e.into()),
        }
    };
    let mut copy = || -> io::Result<()> {
        let mut source = File::open(file)?;
        io::copy(&mut source, &mut target)?;
        target.set_modified(source.metadata()?.modified().unwrap_or(SystemTime::now()))?;
        target.sync_all()
    };
    if let Err(e) = copy() {
        let _ = fs::remove_file(&backup);
        return Err(e.into());
    }
    Ok(backup)
}

/// The volume of an album is the one of all its songs together, so the others change as well.
fn update_volume(file: &Path, old: &TrackTags) -> Result<(), Message> {
    let folder = file.parent().unwrap_or(Path::new(""));
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let entries = get_only_audio_files(folder);
    let mut names: Vec<String> = entries
        .iter()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    if old.album_gain.is_none() {
        names.retain(|n| *n == name);
    }
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let measured = measure_album(folder, &names, &AtomicBool::new(false))
        .and_then(|m| m.ok_or_else(|| msg!("backend.reason.silent")))
        .map_err(|e| msg!("backend.videos.noVolume", reason = e))?;
    for other in names {
        let path = folder.join(other);
        let is_new = other == name;
        let current = if is_new {
            old.album_gain
        } else {
            read_track_tags(&path).ok().and_then(|t| t.album_gain)
        };
        let has_changed = is_new || current != Some(measured.gain.gain_hundredths);
        let tags = TagChanges {
            album_gain: current.filter(|_| has_changed).map(|_| measured.gain),
            track_gain: old
                .track_gain
                .filter(|_| is_new)
                .and_then(|_| measured.track_gain(other)),
            ..Default::default()
        };
        if !tags.is_empty() {
            write_tags_in_place(&path, tags)
                .map_err(|e| msg!("backend.videos.noVolume", reason = e))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use music_varnisher::backend::id3_wrapper::write_tag_changes;
    use music_varnisher::backend::video_list::update_video_list;
    use std::collections::HashMap;
    use std::time::Duration;

    struct Library {
        root: PathBuf,
        list: PathBuf,
        old: PathBuf,
        new: PathBuf,
    }

    impl Drop for Library {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn old_time() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000)
    }

    fn create(test: &str, number: Option<u16>) -> Library {
        let root = std::env::temp_dir().join(format!("varnisher-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let old = root.join("Album/T001-Song.mp3");
        let new = root.join("Downloads/Band - Song (Audio) [x].mp3");
        for (file, audio) in [(&old, "video"), (&new, "audio")] {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, audio).unwrap();
        }
        let tags = TagChanges {
            artist: Some("Band".to_owned()),
            album: Some("Album".to_owned()),
            title: Some("Song".to_owned()),
            number,
            genres: Some(vec!["rock".to_owned(), "indie rock".to_owned()]),
            lyrics: Lyrics::parse("[00:01.00]La\n[00:02.00]Le"),
            ..Default::default()
        };
        write_tag_changes(&old, &tags).unwrap();
        let opened = File::options().write(true).open(&old).unwrap();
        opened.set_modified(old_time()).unwrap();
        let tags = TagChanges {
            artist: Some("BandVEVO".to_owned()),
            album: Some("Uploads".to_owned()),
            title: Some("Band - Song (Audio)".to_owned()),
            ..Default::default()
        };
        write_tag_changes(&new, &tags).unwrap();
        let list = root.join("videos.json");
        let video = OfficialVideo {
            artist: Some("Band".to_owned()),
            title: "Song".to_owned(),
            album: Some("Album".to_owned()),
            file: old.clone(),
            original_file_name: "Song (Official Video).mp3".to_owned(),
            original_title: None,
        };
        update_video_list(&list, vec![video], &HashMap::new()).unwrap();
        Library {
            root,
            list,
            old,
            new,
        }
    }

    #[test]
    fn the_new_song_takes_the_place_of_the_video() {
        let lib = create("videos-replace", Some(1));
        let backup_dir = lib.root.join("backup");
        let before = [&lib.old, &lib.new].map(|f| fs::read(f).unwrap());
        let replaced = replace(&lib.list, &backup_dir, &lib.old, &lib.new, |_| Ok(None)).unwrap();
        assert_eq!(replaced.notes, []);
        assert_eq!(replaced.backup, backup_dir.join("Album - T001-Song.mp3"));
        assert_eq!(fs::read(&replaced.backup).unwrap(), before[0]);
        assert_eq!(fs::read(&lib.new).unwrap(), before[1]);

        assert!(fs::read(&lib.old).unwrap().ends_with(b"audio"));
        let tags = read_track_tags(&lib.old).unwrap();
        assert_eq!(tags.artist.as_deref(), Some("Band"));
        assert_eq!(tags.album.as_deref(), Some("Album"));
        assert_eq!(tags.title.as_deref(), Some("Song"));
        assert_eq!(tags.number, Some(1));
        assert_eq!(tags.genres, ["rock", "indie rock"]);
        // The times were the ones of the video
        assert_eq!(
            read_lyrics_text(&lib.old).unwrap().as_deref(),
            Some("La\nLe")
        );
        assert!(fs::metadata(&lib.old).unwrap().modified().unwrap() > old_time());
        assert_eq!(fs::read_dir(lib.root.join("Album")).unwrap().count(), 1);
        assert_eq!(read_video_list(&lib.list).unwrap(), []);
        // It isn't on the list anymore
        assert!(replace(&lib.list, &backup_dir, &lib.old, &lib.new, |_| Ok(None)).is_err());
    }

    #[test]
    fn found_lyrics_are_used_and_the_order_is_kept() {
        let lib = create("videos-lyrics", None);
        let backup_dir = lib.root.join("backup");
        fs::create_dir_all(&backup_dir).unwrap();
        let taken = backup_dir.join("Album - T001-Song.mp3");
        fs::write(&taken, "earlier").unwrap();
        let timed = "[00:03.00]La";
        let replaced = replace(&lib.list, &backup_dir, &lib.old, &lib.new, |tags| {
            assert_eq!(tags.title.as_deref(), Some("Song"));
            Ok(Lyrics::parse(timed))
        })
        .unwrap();
        assert_eq!(read_lyrics_text(&lib.old).unwrap().as_deref(), Some(timed));
        assert_eq!(
            fs::metadata(&lib.old).unwrap().modified().unwrap(),
            old_time()
        );
        assert_eq!(fs::read(&taken).unwrap(), b"earlier");
        assert_eq!(
            replaced.backup,
            backup_dir.join("Album - T001-Song (2).mp3")
        );
    }

    #[test]
    fn moved_songs_are_found_by_their_names() {
        let lib = create("videos-moved", Some(1));
        let list = |library: &Path| {
            let songs = Songs::read(library);
            change_video_list(&lib.list, |v| follow(v, &songs)).unwrap()
        };
        let library = lib.root.join("Library");
        let moved = library.join("Band/Album/Renamed.mp3");
        fs::create_dir_all(moved.parent().unwrap()).unwrap();
        // Not in the library, but still there
        assert_eq!(list(&library)[0].file, lib.old);
        fs::rename(&lib.old, &moved).unwrap();
        assert_eq!(list(&library)[0].file, moved);
        assert_eq!(read_video_list(&lib.list).unwrap()[0].file, moved);

        // Another song has its old place now
        let elsewhere = library.join("Elsewhere.mp3");
        fs::rename(&moved, &elsewhere).unwrap();
        fs::copy(&lib.new, &moved).unwrap();
        assert_eq!(list(&library)[0].file, elsewhere);
        fs::rename(&elsewhere, &moved).unwrap();
        assert_eq!(list(&library)[0].file, moved);

        // The same song from an earlier copy, one on another album, and one that is gone
        let video = list(&library)[0].clone();
        let other = |file: &str, album: Option<&str>, title: &str| OfficialVideo {
            file: PathBuf::from(file),
            album: album.map(str::to_owned),
            title: title.to_owned(),
            ..video.clone()
        };
        let more = vec![
            other("/gone/1.mp3", None, "SONG"),
            other("/gone/2.mp3", Some("Live"), "Song"),
            other("/gone/3.mp3", Some("Album"), "Τραγούδι"),
        ];
        update_video_list(&lib.list, more, &HashMap::new()).unwrap();
        let files: Vec<PathBuf> = list(&library).into_iter().map(|v| v.file).collect();
        let expected = [moved.clone(), "/gone/2.mp3".into(), "/gone/3.mp3".into()];
        assert_eq!(files, expected);

        // Two songs that both could be it
        let copies = ["a.mp3", "b.mp3"].map(|n| library.join(n));
        for copy in &copies {
            fs::copy(&moved, copy).unwrap();
        }
        fs::remove_file(&moved).unwrap();
        assert_eq!(list(&library)[0].file, moved);
        fs::remove_file(&copies[0]).unwrap();
        assert_eq!(list(&library)[0].file, copies[1]);
    }

    #[test]
    fn nothing_changes_if_it_cannot_be_replaced() {
        let lib = create("videos-refused", Some(1));
        let before = fs::read(&lib.old).unwrap();
        let text = lib.root.join("Downloads/notes.txt");
        fs::write(&text, "text").unwrap();
        let blocked = lib.root.join("blocked");
        fs::write(&blocked, "a file, not a folder").unwrap();
        let backup_dir = lib.root.join("backup");
        for (backup_dir, file, new) in [
            (&backup_dir, &lib.old, &lib.old),
            (&backup_dir, &lib.old, &text),
            (&backup_dir, &lib.old, &lib.root.join("gone.mp3")),
            (&backup_dir, &lib.new, &lib.old),
            // Without a backup the video must stay
            (&blocked, &lib.old, &lib.new),
        ] {
            assert!(replace(&lib.list, backup_dir, file, new, |_| Ok(None)).is_err());
            assert_eq!(fs::read(&lib.old).unwrap(), before);
            assert_eq!(fs::read_dir(lib.root.join("Album")).unwrap().count(), 1);
            assert_eq!(read_video_list(&lib.list).unwrap().len(), 1);
        }
    }
}
