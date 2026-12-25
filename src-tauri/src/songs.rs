//! Finds songs of the lists by their names, for when they were moved by other programs.

use music_varnisher::backend::album_lookup::normalize;
use music_varnisher::backend::id3_wrapper::{SongNames, read_song_names};
use music_varnisher::is_audio_and_supported;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

/// Without case and punctuation. `None` if there is nothing to compare.
fn clean(text: Option<&str>) -> Option<String> {
    text.map(normalize).filter(|t| !t.is_empty())
}

struct Song {
    path: PathBuf,
    artist: Option<String>,
    album: Option<String>,
}

impl Song {
    /// The album only counts if both say one.
    fn is_by(&self, artist: &Option<String>, album: &Option<String>) -> bool {
        let is_album = album.is_none() || self.album.is_none() || self.album == *album;
        is_album && self.artist == *artist
    }
}

/// The songs of the library by their names
pub struct Songs {
    by_title: HashMap<String, Vec<Song>>,
    paths: HashSet<PathBuf>,
}

impl Songs {
    /// `Artist/Album/Song` is the deepest. Only files that have changed since the last time are
    /// read.
    pub fn read(library: &Path) -> Self {
        type Known = HashMap<PathBuf, (u64, Option<SystemTime>, SongNames)>;
        static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Default::default);
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        let mut current = Known::new();
        let mut folders = vec![(library.to_owned(), 0)];
        while let Some((folder, depth)) = folders.pop() {
            for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = entry.path();
                // Links are left out, they could lead back
                let Ok(metadata) = entry.metadata() else {
                    continue;
                };
                if metadata.is_dir() && depth < 2 {
                    folders.push((path, depth + 1));
                } else if metadata.is_file() && is_audio_and_supported(&path) {
                    let state = (metadata.len(), metadata.modified().ok());
                    let names = match known.remove(&path) {
                        Some((size, modified, names)) if (size, modified) == state => names,
                        _ => read_song_names(&path).unwrap_or_default(),
                    };
                    current.insert(path, (state.0, state.1, names));
                }
            }
        }
        let mut by_title: HashMap<String, Vec<Song>> = HashMap::new();
        for (path, (_, _, names)) in &current {
            let title = clean(names.title.as_deref()).unwrap_or_default();
            by_title.entry(title).or_default().push(Song {
                path: path.clone(),
                artist: clean(names.artist.as_deref()),
                album: clean(names.album.as_deref()),
            });
        }
        let paths = current.keys().cloned().collect();
        *known = current;
        Self { by_title, paths }
    }

    /// The files with one of these titles
    pub fn find<'a>(
        &self,
        artist: Option<&str>,
        album: Option<&str>,
        titles: impl Iterator<Item = &'a str>,
    ) -> Vec<PathBuf> {
        let (artist, album) = (clean(artist), clean(album));
        let titles: BTreeSet<String> = titles.filter_map(|t| clean(Some(t))).collect();
        titles
            .iter()
            .filter_map(|title| self.by_title.get(title))
            .flatten()
            .filter(|song| song.is_by(&artist, &album))
            .map(|song| song.path.clone())
            .collect()
    }

    /// The folders with songs of this album
    pub fn find_folders(&self, artist: Option<&str>, album: Option<&str>) -> Vec<PathBuf> {
        let (artist, album) = (clean(artist), clean(album));
        if artist.is_none() || album.is_none() {
            return Vec::new();
        }
        let folders: BTreeSet<PathBuf> = self
            .by_title
            .values()
            .flatten()
            .filter(|song| song.album == album && song.artist == artist)
            .filter_map(|song| song.path.parent().map(Path::to_owned))
            .collect();
        folders.into_iter().collect()
    }

    fn has(&self, path: &Path) -> bool {
        self.paths.contains(path) || self.paths.iter().any(|p| p.parent() == Some(path))
    }
}

/// Something that a list knows by its path, a song or a folder
pub trait Listed: Sized {
    fn path(&self) -> &Path;
    fn set_path(&mut self, path: PathBuf);
    /// Everything in the library that has the same names
    fn places(&self, songs: &Songs) -> Vec<PathBuf>;
    /// `other` was the same song at an earlier place.
    fn absorb(&mut self, _other: Self) {}
}

/// Finds what was moved or renamed by its names. True if the list has changed.
pub fn follow<T: Listed>(items: &mut Vec<T>, songs: &Songs) -> bool {
    // With the place that is certain, if there is one
    let mut checked: Vec<(T, Vec<PathBuf>, bool)> = std::mem::take(items)
        .into_iter()
        .map(|item| {
            let places = item.places(songs);
            let is_there = places.iter().any(|p| p == item.path());
            (item, places, is_there)
        })
        .collect();
    let mut taken: HashSet<PathBuf> = checked
        .iter()
        .filter(|(_, _, is_there)| *is_there)
        .map(|(item, _, _)| item.path().to_owned())
        .collect();
    let mut has_changed = false;
    let mut doubles: Vec<(PathBuf, T)> = Vec::new();
    let mut kept: Vec<(T, bool)> = Vec::new();
    for (mut item, places, mut is_there) in checked.drain(..) {
        let exists = item.path().exists();
        // Not if it's outside of the library, and still there
        if !is_there && !(exists && !songs.has(item.path())) {
            let free: Vec<&PathBuf> = places.iter().filter(|p| !taken.contains(*p)).collect();
            // Several could be different versions, then only the user can tell
            if let [path] = free[..] {
                taken.insert(path.clone());
                item.set_path(path.clone());
                has_changed = true;
                is_there = true;
            } else if let ([], [place, ..], false) = (&free[..], &places[..], exists) {
                // The song is on the list already, at its new place
                doubles.push((place.clone(), item));
                has_changed = true;
                continue;
            }
        }
        kept.push((item, is_there));
    }
    // Entries of other songs that were at a place where a listed one is now
    kept.retain(|(item, is_there)| *is_there || !taken.contains(item.path()));
    *items = kept.into_iter().map(|(item, _)| item).collect();
    for (path, double) in doubles {
        if let Some(item) = items.iter_mut().find(|i| i.path() == path) {
            item.absorb(double);
        }
    }
    has_changed
}
