//! Remembers what wasn't found online, so that the user can fill it in later.

use std::{
    collections::HashMap,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde::{Deserialize, Serialize};

use crate::{
    message::{Message, raw},
    msg,
    paths::write_atomically,
};

/// Held while reading and writing the file.
static FILE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MissingKind {
    /// Of all songs of a folder, the path is the one of the folder
    Genres,
    /// Of one song, the path is the one of the file. Also if it only has plain lyrics.
    Lyrics,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MissingState {
    #[default]
    Open,
    /// Filled in by the user
    Saved,
    /// The user doesn't want it to be listed
    NotNeeded,
    /// The user marked the song in its tags as one without words
    Instrumental,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingEntry {
    pub kind: MissingKind,
    pub path: PathBuf,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub title: Option<String>,
    #[serde(default)]
    pub state: MissingState,
    /// When the user last searched for it again without success, in seconds since 1970
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub searched_at: Option<u64>,
}

impl MissingEntry {
    pub fn is(&self, kind: MissingKind, path: &Path) -> bool {
        self.kind == kind && self.path == path
    }
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MissingList {
    pub entries: Vec<MissingEntry>,
}

impl MissingList {
    pub fn find(&self, kind: MissingKind, path: &Path) -> Option<&MissingEntry> {
        self.entries.iter().find(|e| e.is(kind, path))
    }

    /// What the user decided about an entry stays, only its names are updated.
    pub fn add(&mut self, entry: MissingEntry) {
        match self
            .entries
            .iter_mut()
            .find(|e| e.is(entry.kind, &entry.path))
        {
            Some(known) => {
                *known = MissingEntry {
                    state: known.state,
                    searched_at: known.searched_at,
                    ..entry
                }
            }
            None => self.entries.push(entry),
        }
    }

    /// It was found after all.
    pub fn remove_open(&mut self, kind: MissingKind, path: &Path) {
        self.entries
            .retain(|e| !(e.is(kind, path) && e.state == MissingState::Open));
    }

    /// For files that were just created. What the user filled in was for an earlier file.
    pub fn forget_saved(&mut self, path: &Path) {
        self.entries.retain(|e| {
            let is_in_file = matches!(e.state, MissingState::Saved | MissingState::Instrumental);
            !(e.path == path && is_in_file)
        });
    }

    /// Follows renamed files and folders (old path → new path).
    pub fn follow(&mut self, renamed: &HashMap<PathBuf, PathBuf>) {
        // An entry of something that is in the place of another one now
        let moved: Vec<(MissingKind, &PathBuf)> = self
            .entries
            .iter()
            .filter_map(|e| Some((e.kind, renamed.get(&e.path)?)))
            .collect();
        let is_replaced = |e: &MissingEntry| {
            !renamed.contains_key(&e.path) && moved.iter().any(|(kind, path)| e.is(*kind, path))
        };
        let kept: Vec<bool> = self.entries.iter().map(|e| !is_replaced(e)).collect();
        let mut kept = kept.into_iter();
        self.entries.retain(|_| kept.next().unwrap_or(true));
        for entry in &mut self.entries {
            if let Some(new_path) = renamed.get(&entry.path) {
                entry.path = new_path.clone();
            }
        }
    }
}

fn read(list_file: &Path) -> Result<MissingList, Message> {
    match fs::read_to_string(list_file) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|e| msg!("backend.missing.invalid", path = list_file, reason = raw(e))),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(MissingList::default()),
        Err(e) => Err(msg!(
            "backend.missing.cannotRead",
            path = list_file,
            reason = raw(e)
        )),
    }
}

pub fn read_missing_list(list_file: &Path) -> Result<MissingList, Message> {
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    read(list_file)
}

/// A file that can't be read is never overwritten.
pub fn update_missing_list(
    list_file: &Path,
    update: impl FnOnce(&mut MissingList),
) -> Result<(), Message> {
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = read(list_file)?;
    let before = MissingList {
        entries: list.entries.clone(),
    };
    update(&mut list);
    if list == before {
        return Ok(());
    }
    serde_json::to_string_pretty(&list)
        .map_err(std::io::Error::from)
        .and_then(|text| write_atomically(list_file, &text))
        .map_err(|e| {
            msg!(
                "backend.missing.cannotSave",
                path = list_file,
                reason = raw(e)
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lyrics(path: &str) -> MissingEntry {
        MissingEntry {
            kind: MissingKind::Lyrics,
            path: PathBuf::from(path),
            artist: Some("Band".to_owned()),
            album: None,
            title: Some("Song".to_owned()),
            state: MissingState::Open,
            searched_at: None,
        }
    }

    #[test]
    fn decisions_survive_another_search() {
        let mut list = MissingList::default();
        for path in ["/m/1.mp3", "/m/1.mp3", "/m/2.mp3", "/m/3.mp3"] {
            list.add(lyrics(path));
        }
        assert_eq!(list.entries.len(), 3);
        list.entries[1].state = MissingState::Saved;
        list.entries[1].searched_at = Some(5);
        list.entries[2].state = MissingState::NotNeeded;
        let states = [
            MissingState::Open,
            MissingState::Saved,
            MissingState::NotNeeded,
        ];
        for path in ["/m/1.mp3", "/m/2.mp3", "/m/3.mp3"] {
            let title = Some("Better".to_owned());
            list.add(MissingEntry {
                title,
                ..lyrics(path)
            });
        }
        assert!(list.entries.iter().map(|e| e.state).eq(states));
        assert_eq!(list.entries[1].title.as_deref(), Some("Better"));
        assert_eq!(list.entries[1].searched_at, Some(5));

        for path in ["/m/1.mp3", "/m/2.mp3", "/m/3.mp3"] {
            list.remove_open(MissingKind::Genres, Path::new(path));
            list.remove_open(MissingKind::Lyrics, Path::new(path));
        }
        assert_eq!(list.entries.len(), 2);
        list.forget_saved(Path::new("/m/2.mp3"));
        list.forget_saved(Path::new("/m/3.mp3"));
        assert_eq!(list.entries[0].path, Path::new("/m/3.mp3"));
        assert_eq!(list.entries.len(), 1);
    }

    #[test]
    fn renames_are_followed() {
        let mut list = MissingList::default();
        for path in ["/m/1.mp3", "/m/2.mp3", "/m/old.mp3", "/m/new.mp3"] {
            list.add(lyrics(path));
        }
        let renamed = [
            ("/m/1.mp3", "/m/2.mp3"),
            ("/m/2.mp3", "/m/1.mp3"),
            ("/m/old.mp3", "/m/new.mp3"),
        ]
        .map(|(from, to)| (PathBuf::from(from), PathBuf::from(to)));
        list.follow(&HashMap::from(renamed));
        let paths: Vec<&Path> = list.entries.iter().map(|e| e.path.as_path()).collect();
        assert_eq!(paths, ["/m/2.mp3", "/m/1.mp3", "/m/new.mp3"].map(Path::new));
    }

    #[test]
    fn broken_list_is_not_overwritten() {
        let dir = std::env::temp_dir().join(format!("varnisher-missing-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let file = dir.join("nested/missing.json");
        assert_eq!(read_missing_list(&file).unwrap(), MissingList::default());
        update_missing_list(&file, |list| list.add(lyrics("/m/1.mp3"))).unwrap();
        assert_eq!(read_missing_list(&file).unwrap().entries.len(), 1);

        fs::write(&file, "something else").unwrap();
        assert!(update_missing_list(&file, |list| list.add(lyrics("/m/2.mp3"))).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "something else");
        fs::remove_dir_all(&dir).unwrap();
    }
}
