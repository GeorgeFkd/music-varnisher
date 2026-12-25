//! Remembers which tracks were official videos before that was removed from their names.
//! Videos often have extra parts that the album version doesn't, so the user might want to
//! replace them later.

use std::{
    collections::HashMap,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde::{Deserialize, Serialize};

use crate::{
    actions::name_shortener::is_official_video,
    message::{Message, raw},
    msg,
    paths::write_atomically,
};

/// Held while reading and writing the file.
static FILE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialVideo {
    pub artist: Option<String>,
    pub title: String,
    pub album: Option<String>,
    /// Where the track is now
    pub file: PathBuf,
    pub original_file_name: String,
    pub original_title: Option<String>,
}

impl OfficialVideo {
    /// True if the file name or the title said that it's an official video, but not anymore.
    pub fn lost_its_marker(&self) -> bool {
        let name = self.file.file_name().unwrap_or_default().to_string_lossy();
        let lost =
            |before: &str, after: &str| is_official_video(before) && !is_official_video(after);
        lost(&self.original_file_name, &name)
            || self
                .original_title
                .as_deref()
                .is_some_and(|title| lost(title, &self.title))
    }
}

#[derive(Default, Serialize, Deserialize)]
struct VideoList {
    tracks: Vec<OfficialVideo>,
}

fn read(list_file: &Path) -> Result<VideoList, Message> {
    if !list_file.is_absolute() {
        return Err(msg!("backend.videos.needsCompletePath", path = list_file));
    }
    match fs::read_to_string(list_file) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|e| msg!("backend.videos.invalid", path = list_file, reason = raw(e))),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(VideoList::default()),
        Err(e) => Err(msg!(
            "backend.videos.cannotRead",
            path = list_file,
            reason = raw(e)
        )),
    }
}

fn save(list_file: &Path, list: &VideoList) -> Result<(), Message> {
    serde_json::to_string_pretty(list)
        .map_err(std::io::Error::from)
        .and_then(|text| write_atomically(list_file, &text))
        .map_err(|e| {
            msg!(
                "backend.videos.cannotSave",
                path = list_file,
                reason = raw(e)
            )
        })
}

pub fn read_video_list(list_file: &Path) -> Result<Vec<OfficialVideo>, Message> {
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    Ok(read(list_file)?.tracks)
}

/// `update` returns true if it changed something.
pub fn change_video_list(
    list_file: &Path,
    update: impl FnOnce(&mut Vec<OfficialVideo>) -> bool,
) -> Result<Vec<OfficialVideo>, Message> {
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = read(list_file)?;
    if update(&mut list.tracks) {
        save(list_file, &list)?;
    }
    Ok(list.tracks)
}

/// The file itself stays as it is.
pub fn remove_from_video_list(list_file: &Path, file: &Path) -> Result<(), Message> {
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = read(list_file)?;
    list.tracks.retain(|t| t.file != file);
    save(list_file, &list)
}

/// Adds tracks, and follows the ones that are renamed (old path → new path).
pub fn update_video_list(
    list_file: &Path,
    added: Vec<OfficialVideo>,
    renamed: &HashMap<PathBuf, PathBuf>,
) -> Result<(), Message> {
    if added.is_empty() && renamed.is_empty() {
        return Ok(());
    }
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = read(list_file)?;

    let before = list.tracks.clone();
    for track in &mut list.tracks {
        if let Some(new_path) = renamed.get(&track.file) {
            track.file = new_path.clone();
        }
    }
    for video in added {
        list.tracks.retain(|t| t.file != video.file);
        list.tracks.push(video);
    }
    if list.tracks == before {
        return Ok(());
    }
    save(list_file, &list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(file: &str) -> OfficialVideo {
        OfficialVideo {
            artist: Some("Band".to_owned()),
            title: "Song".to_owned(),
            album: None,
            file: PathBuf::from(file),
            original_file_name: "Song (Official Video).mp3".to_owned(),
            original_title: None,
        }
    }

    #[test]
    fn only_tracks_that_lost_the_marker_count() {
        assert!(video("/m/Song.mp3").lost_its_marker());
        assert!(!video("/m/Song (Official Video).mp3").lost_its_marker());
        let mut only_title = video("/m/Song.mp3");
        only_title.original_file_name = "Song.mp3".to_owned();
        assert!(!only_title.lost_its_marker());
        only_title.original_title = Some("Song [Official Music Video]".to_owned());
        assert!(only_title.lost_its_marker());
    }

    #[test]
    fn list_has_every_track_once_and_follows_renames() {
        let dir = std::env::temp_dir().join(format!("varnisher-videos-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let file = dir.join("nested/list.json");
        let none = HashMap::new();
        let paths = || -> Vec<PathBuf> {
            let text = fs::read_to_string(&file).unwrap();
            let list: VideoList = serde_json::from_str(&text).unwrap();
            list.tracks.into_iter().map(|t| t.file).collect()
        };

        for _ in 0..2 {
            update_video_list(&file, vec![video("/m/1.mp3"), video("/m/2.mp3")], &none).unwrap();
        }
        assert_eq!(paths(), ["/m/1.mp3", "/m/2.mp3"].map(PathBuf::from));

        // Two tracks that swap their names
        let swap = [("/m/1.mp3", "/m/2.mp3"), ("/m/2.mp3", "/m/1.mp3")]
            .map(|(from, to)| (PathBuf::from(from), PathBuf::from(to)));
        update_video_list(&file, vec![], &HashMap::from(swap)).unwrap();
        assert_eq!(paths(), ["/m/2.mp3", "/m/1.mp3"].map(PathBuf::from));

        fs::write(&file, "something else").unwrap();
        assert!(update_video_list(&file, vec![video("/m/3.mp3")], &none).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "something else");
        fs::remove_dir_all(&dir).unwrap();
    }
}
