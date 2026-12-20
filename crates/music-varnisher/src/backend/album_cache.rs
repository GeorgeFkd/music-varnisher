//! Remembers albums that were looked up online, as every lookup takes several seconds.

use std::{
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    path::Path,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::{
    backend::album_lookup::{
        LookupError, MusicCatalog, TrackQuery, find_album, pick_tracks_to_search,
    },
    paths::write_atomically,
};

/// An album that is missing today might be added to the catalog later.
const FORGET_NOT_FOUND_AFTER_SECONDS: u64 = 30 * 24 * 60 * 60;

/// Held while reading and writing the file, but not during a lookup.
static FILE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Default, Serialize, Deserialize)]
struct CacheFile {
    /// By the tracks that were searched
    albums: BTreeMap<String, CachedLookup>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedLookup {
    /// `None` if the tracks don't belong to any album
    album: Option<String>,
    #[serde(default)]
    reason: Option<String>,
    looked_up_at: u64,
}

pub struct CachedResult {
    pub album: Result<String, LookupError>,
    /// The cache is optional, so a problem with it doesn't make the lookup fail.
    pub cache_problem: Option<String>,
}

/// The same as `find_album`, but looks into the file first and adds new results to it.
pub fn find_album_cached(
    catalog: &dyn MusicCatalog,
    cache_file: &Path,
    tracks: &[TrackQuery],
    tracks_in_folder: usize,
) -> CachedResult {
    let key = cache_key(tracks, tracks_in_folder);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());

    let cached = {
        let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        read_cache(cache_file)
    };
    let mut cache_problem = None;
    match cached {
        Ok(cache) => {
            if let Some(entry) = cache.albums.get(&key).filter(|e| is_valid(e, now)) {
                let album = entry.album.clone().ok_or_else(|| {
                    let reason = entry.reason.clone();
                    LookupError::NoMatch(reason.unwrap_or("no album was found".to_owned()))
                });
                return CachedResult {
                    album,
                    cache_problem,
                };
            }
        }
        Err(e) => cache_problem = Some(e),
    }

    let album = find_album(catalog, tracks, tracks_in_folder);
    let entry = match &album {
        Ok(album) => Some((Some(album.clone()), None)),
        Err(LookupError::NoMatch(reason)) => Some((None, Some(reason.clone()))),
        // Might work the next time
        Err(LookupError::Catalog(_)) => None,
    };
    if let (Some((album, reason)), None) = (entry, &cache_problem) {
        let entry = CachedLookup {
            album,
            reason,
            looked_up_at: now,
        };
        cache_problem = add_to_cache(cache_file, key, entry).err();
    }
    CachedResult {
        album,
        cache_problem,
    }
}

fn is_valid(entry: &CachedLookup, now: u64) -> bool {
    entry.album.is_some() || now.saturating_sub(entry.looked_up_at) < FORGET_NOT_FOUND_AFTER_SECONDS
}

/// Everything the result depends on. Readable, so single entries can be found and deleted.
fn cache_key(tracks: &[TrackQuery], tracks_in_folder: usize) -> String {
    let searched: Vec<String> = pick_tracks_to_search(tracks)
        .iter()
        .map(|t| format!("{} - {}", t.artist.as_deref().unwrap_or("?"), t.title))
        .collect();
    format!("{tracks_in_folder} tracks: {}", searched.join(" | "))
}

fn read_cache(path: &Path) -> Result<CacheFile, String> {
    if !path.is_absolute() {
        return Err(format!("The album cache needs a complete path: {path:?}"));
    }
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|e| format!("The album cache {path:?} is not valid, so it is not used: {e}")),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(CacheFile::default()),
        Err(e) => Err(format!("Cannot read the album cache {path:?}: {e}")),
    }
}

fn add_to_cache(path: &Path, key: String, entry: CachedLookup) -> Result<(), String> {
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // Read again, as another lookup could have finished in the meantime
    let mut cache = read_cache(path)?;
    cache.albums.insert(key, entry);

    let describe = |e: std::io::Error| format!("Cannot save the album cache {path:?}: {e}");
    let text = serde_json::to_string_pretty(&cache).map_err(|e| e.to_string())?;
    write_atomically(path, &text).map_err(describe)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::album_lookup::{AlbumAppearance, ErrorType};
    use std::{cell::Cell, path::PathBuf};

    struct Catalog {
        answer: Result<&'static str, &'static str>,
        searches: Cell<usize>,
    }

    impl MusicCatalog for Catalog {
        fn find_appearances(&self, t: &TrackQuery) -> Result<Vec<AlbumAppearance>, ErrorType> {
            self.searches.set(self.searches.get() + 1);
            let album = self.answer?;
            Ok((!album.is_empty())
                .then(|| AlbumAppearance {
                    album_id: album.to_owned(),
                    album_title: album.to_owned(),
                    track_title: t.title.clone(),
                    is_studio_album: true,
                    track_count: None,
                })
                .into_iter()
                .collect())
        }
    }

    fn catalog(answer: Result<&'static str, &'static str>) -> Catalog {
        Catalog {
            answer,
            searches: Cell::new(0),
        }
    }

    struct TempCache(PathBuf);

    impl TempCache {
        fn new(test: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("varnisher-{test}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }

        fn file(&self) -> PathBuf {
            self.0.join("albums.json")
        }

        fn look_up(&self, catalog: &Catalog) -> CachedResult {
            let track = TrackQuery {
                title: "Song".to_owned(),
                artist: Some("Band".to_owned()),
            };
            find_album_cached(catalog, &self.file(), &[track], 1)
        }
    }

    impl Drop for TempCache {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn results_are_searched_only_once() {
        for (test, answer, expected) in [
            ("cache-found", "Album", Some("Album")),
            ("cache-not-found", "", None),
        ] {
            let cache = TempCache::new(test);
            let catalog = catalog(Ok(answer));
            for _ in 0..2 {
                let result = cache.look_up(&catalog);
                assert!(result.cache_problem.is_none(), "{:?}", result.cache_problem);
                assert_eq!(result.album.ok().as_deref(), expected);
            }
            assert_eq!(catalog.searches.get(), 1);
        }
    }

    #[test]
    fn failed_searches_are_tried_again() {
        let cache = TempCache::new("cache-failed");
        assert!(cache.look_up(&catalog(Err("offline"))).album.is_err());
        let result = cache.look_up(&catalog(Ok("Album")));
        assert_eq!(result.album.unwrap(), "Album");
    }

    #[test]
    fn albums_that_were_not_found_are_forgotten_after_a_while() {
        let entry = |album: Option<&str>| CachedLookup {
            album: album.map(str::to_owned),
            reason: None,
            looked_up_at: 0,
        };
        let later = FORGET_NOT_FOUND_AFTER_SECONDS;
        assert!(is_valid(&entry(None), later - 1));
        assert!(!is_valid(&entry(None), later));
        assert!(is_valid(&entry(Some("Album")), later));
    }

    #[test]
    fn file_that_is_not_a_cache_is_not_overwritten() {
        let cache = TempCache::new("cache-invalid");
        fs::create_dir_all(&cache.0).unwrap();
        fs::write(cache.file(), "something else").unwrap();
        let result = cache.look_up(&catalog(Ok("Album")));
        assert_eq!(result.album.unwrap(), "Album");
        assert!(result.cache_problem.is_some());
        assert_eq!(fs::read_to_string(cache.file()).unwrap(), "something else");
    }
}
