//! Finds the lyrics of a song online, and keeps them for the next time.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use crate::{
    backend::{
        album_lookup::{ErrorType, LookupError, normalize},
        lyrics::{Lyrics, LyricsRef, LyricsState, describe_lyrics_file},
    },
    ids::fnv1a,
    message::raw,
    msg,
    paths::write_atomically,
};

/// Lyrics that are missing today, or have no times, might be added later.
const ASK_AGAIN_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// With a bigger difference it's another recording, so the times would be wrong.
const MAX_SECONDS_APART: f64 = 2.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SongQuery {
    pub artist: String,
    pub title: String,
    pub album: Option<String>,
    /// `None` if it's unknown, then no timed lyrics are used
    pub seconds: Option<u32>,
}

/// A song as it is in the catalog.
#[derive(Debug, Clone, Default)]
pub struct SongLyrics {
    pub artist: String,
    pub title: String,
    pub seconds: Option<f64>,
    pub is_instrumental: bool,
    pub plain: Option<String>,
    pub timed: Option<String>,
}

/// An online source of lyrics.
pub trait LyricsCatalog {
    /// The song with this length
    fn find_exact(&self, song: &SongQuery) -> Result<Option<SongLyrics>, ErrorType>;
    /// Songs with a similar name and any length
    fn search(&self, song: &SongQuery) -> Result<Vec<SongLyrics>, ErrorType>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LyricsAnswer {
    Found(LyricsRef),
    Instrumental,
    NotFound,
}

/// Catalogs and tags write the other artists of a song in many ways.
fn main_artist(artist: &str) -> String {
    let lower = artist.to_lowercase();
    let separators = ["\0", ";", ", ", " feat", " ft.", " ft ", " (feat", " (ft"];
    let end = separators.iter().filter_map(|s| lower.find(s)).min();
    normalize(&lower[..end.unwrap_or(lower.len())])
}

impl SongQuery {
    fn is(&self, song: &SongLyrics) -> bool {
        let is_artist = normalize(&self.artist) == normalize(&song.artist)
            || main_artist(&self.artist) == main_artist(&song.artist);
        is_artist && normalize(&self.title) == normalize(&song.title)
    }

    fn seconds_apart(&self, song: &SongLyrics) -> f64 {
        match (self.seconds, song.seconds) {
            (Some(wanted), Some(found)) => (f64::from(wanted) - found).abs(),
            _ => f64::INFINITY,
        }
    }
}

/// The times are only used if it's the same recording, the words of any of them are fine.
fn pick_lyrics(query: &SongQuery, mut songs: Vec<SongLyrics>) -> (Option<Lyrics>, bool) {
    songs.retain(|song| query.is(song));
    songs.sort_by(|a, b| query.seconds_apart(a).total_cmp(&query.seconds_apart(b)));
    let parse = |text: &Option<String>| Lyrics::parse(text.as_deref()?);
    let timed = songs
        .iter()
        .filter(|song| query.seconds_apart(song) <= MAX_SECONDS_APART)
        .filter_map(|song| parse(&song.timed))
        .find(|lyrics| lyrics.state() == LyricsState::Timed);
    let plain = || {
        songs
            .iter()
            .filter_map(|song| parse(&song.plain).or_else(|| parse(&song.timed)))
            .find_map(|lyrics| lyrics.without_times())
    };
    let is_instrumental = songs.first().is_some_and(|song| song.is_instrumental);
    if is_instrumental {
        return (None, true);
    }
    (timed.or_else(plain), false)
}

fn find_lyrics(
    catalog: &dyn LyricsCatalog,
    query: &SongQuery,
) -> Result<(Option<Lyrics>, bool), ErrorType> {
    let mut songs = Vec::new();
    if query.seconds.is_some() {
        songs.extend(catalog.find_exact(query)?);
        let (lyrics, is_instrumental) = pick_lyrics(query, songs.clone());
        if is_instrumental || lyrics.is_some_and(|l| l.state() == LyricsState::Timed) {
            return Ok(pick_lyrics(query, songs));
        }
    }
    songs.extend(catalog.search(query)?);
    Ok(pick_lyrics(query, songs))
}

/// Looks into `cache_dir` first. Blocking.
pub fn find_lyrics_cached(
    catalog: &dyn LyricsCatalog,
    cache_dir: &Path,
    query: &SongQuery,
) -> Result<LyricsAnswer, LookupError> {
    find(catalog, cache_dir, query, false)
}

/// Asks again, unless timed lyrics are known already. Blocking.
pub fn find_lyrics_again(
    catalog: &dyn LyricsCatalog,
    cache_dir: &Path,
    query: &SongQuery,
) -> Result<LyricsAnswer, LookupError> {
    find(catalog, cache_dir, query, true)
}

fn find(
    catalog: &dyn LyricsCatalog,
    cache_dir: &Path,
    query: &SongQuery,
    again: bool,
) -> Result<LyricsAnswer, LookupError> {
    if !cache_dir.is_absolute() {
        let message = msg!("backend.reason.needsCompletePath", path = cache_dir);
        return Err(LookupError::Catalog(message));
    }
    // Several artists in one tag are separated by a zero byte
    let artist = query.artist.split('\0').next().unwrap_or_default();
    let query = SongQuery {
        artist: artist.trim().to_owned(),
        ..query.clone()
    };
    let seconds = query.seconds.map_or("?".to_owned(), |s| s.to_string());
    let (artist, title) = (normalize(&query.artist), normalize(&query.title));
    let key = fnv1a(&format!("{artist}\0{title}\0{seconds}"));
    let path_for = |extension: &str| cache_dir.join(format!("{key:016x}.{extension}"));
    let (timed, plain, missing, instrumental) = (
        path_for("lrc"),
        path_for("txt"),
        path_for("none"),
        path_for("instrumental"),
    );
    let is_recent = |path: &PathBuf| {
        !again
            && fs::metadata(path)
                .and_then(|m| m.modified())
                .is_ok_and(|time| time.elapsed().is_ok_and(|age| age < ASK_AGAIN_AFTER))
    };
    let describe = |path: &Path| {
        describe_lyrics_file(path)
            .map(LyricsAnswer::Found)
            .map_err(LookupError::NoMatch)
    };

    if timed.is_file() {
        return describe(&timed);
    }
    if is_recent(&plain) {
        return describe(&plain);
    }
    if is_recent(&instrumental) {
        return Ok(LyricsAnswer::Instrumental);
    }
    if is_recent(&missing) {
        return Ok(LyricsAnswer::NotFound);
    }

    let (lyrics, is_instrumental) = find_lyrics(catalog, &query).map_err(LookupError::catalog)?;
    let save = |path: &Path, text: &str| {
        write_atomically(path, text).map_err(|e| {
            LookupError::Catalog(msg!(
                "backend.reason.cannotSave",
                path = path,
                reason = raw(e)
            ))
        })
    };
    match lyrics {
        Some(lyrics) => {
            let path = match lyrics.state() {
                LyricsState::Timed => timed,
                _ => plain,
            };
            save(&path, &lyrics.text)?;
            describe(&path)
        }
        None if is_instrumental => save(&instrumental, "").map(|()| LyricsAnswer::Instrumental),
        None => save(&missing, "").map(|()| LyricsAnswer::NotFound),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::lyrics::load_lyrics;
    use std::cell::Cell;

    struct Catalog {
        songs: Vec<SongLyrics>,
        is_offline: bool,
        requests: Cell<usize>,
    }

    impl LyricsCatalog for Catalog {
        fn find_exact(&self, query: &SongQuery) -> Result<Option<SongLyrics>, ErrorType> {
            let songs = self.search(query)?;
            let mut exact = songs.into_iter().filter(|s| query.seconds_apart(s) <= 2.0);
            Ok(exact.next())
        }
        fn search(&self, _: &SongQuery) -> Result<Vec<SongLyrics>, ErrorType> {
            self.requests.set(self.requests.get() + 1);
            if self.is_offline {
                return Err("offline".into());
            }
            Ok(self.songs.clone())
        }
    }

    fn song(title: &str, seconds: f64, timed: bool, plain: bool) -> SongLyrics {
        SongLyrics {
            artist: "The Band feat. Someone".to_owned(),
            title: title.to_owned(),
            seconds: Some(seconds),
            is_instrumental: !timed && !plain,
            timed: timed.then(|| format!("[00:01.00] Timed {seconds}")),
            plain: plain.then(|| format!("Plain {seconds}")),
        }
    }

    #[test]
    fn times_are_only_used_for_the_same_recording() {
        let root = std::env::temp_dir().join(format!("varnisher-lyrics-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        // (name, length, songs in the catalog, expected text, requests)
        let cases = [
            (
                "same",
                Some(100),
                vec![song("SONG!", 101.6, true, true)],
                "[00:01.00]Timed 101.6",
                1,
            ),
            (
                "video",
                Some(130),
                vec![song("Song", 100.0, true, true)],
                "Plain 100",
                2,
            ),
            (
                "only-timed",
                Some(130),
                vec![song("Song", 100.0, true, false)],
                "Timed 100",
                2,
            ),
            (
                "unknown",
                None,
                vec![song("Song", 100.0, true, true)],
                "Plain 100",
                1,
            ),
            // Another entry of the same recording has the times
            (
                "better",
                Some(100),
                vec![
                    song("Song", 100.0, false, true),
                    song("Song", 102.0, true, true),
                ],
                "[00:01.00]Timed 102",
                2,
            ),
            (
                "similar",
                Some(100),
                vec![song("Song (Live)", 100.0, true, true)],
                "none",
                2,
            ),
            (
                "instrumental",
                Some(100),
                vec![song("Song", 100.0, false, false)],
                "instrumental",
                1,
            ),
            ("nothing", Some(100), vec![], "none", 2),
        ];
        for (name, seconds, songs, expected, requests) in cases {
            let catalog = Catalog {
                songs,
                is_offline: false,
                requests: Cell::new(0),
            };
            let query = SongQuery {
                artist: "The Band\0Other".to_owned(),
                title: "Song".to_owned(),
                album: None,
                seconds,
            };
            for _ in 0..2 {
                let found = find_lyrics_cached(&catalog, &root.join(name), &query).unwrap();
                let text = match found {
                    LyricsAnswer::Found(found) => load_lyrics(&found).unwrap().text,
                    LyricsAnswer::Instrumental => "instrumental".to_owned(),
                    LyricsAnswer::NotFound => "none".to_owned(),
                };
                assert_eq!(text, expected, "{name}");
            }
            assert_eq!(
                catalog.requests.get(),
                requests,
                "{name} was not remembered"
            );
        }

        let offline = Catalog {
            songs: vec![],
            is_offline: true,
            requests: Cell::new(0),
        };
        let query = SongQuery {
            artist: "The Band".to_owned(),
            title: "Song".to_owned(),
            album: None,
            seconds: Some(100),
        };
        for requests in [1, 2] {
            let result = find_lyrics_cached(&offline, &root.join("offline"), &query);
            assert!(matches!(result, Err(LookupError::Catalog(_))));
            assert_eq!(offline.requests.get(), requests, "a failure was remembered");
        }

        // Added since the last time
        let find_with = |songs, again| {
            let catalog = Catalog {
                songs,
                is_offline: false,
                requests: Cell::new(0),
            };
            match again {
                true => find_lyrics_again(&catalog, &root.join("again"), &query).unwrap(),
                false => find_lyrics_cached(&catalog, &root.join("again"), &query).unwrap(),
            }
        };
        let added = || vec![song("Song", 100.0, true, true)];
        assert_eq!(find_with(vec![], false), LyricsAnswer::NotFound);
        assert_eq!(find_with(added(), false), LyricsAnswer::NotFound);
        assert!(matches!(find_with(added(), true), LyricsAnswer::Found(_)));
        assert!(matches!(find_with(vec![], false), LyricsAnswer::Found(_)));

        // Changed after it was shown
        let catalog = Catalog {
            songs: vec![song("Song", 100.0, true, true)],
            is_offline: false,
            requests: Cell::new(0),
        };
        let found = find_lyrics_cached(&catalog, &root.join("changed"), &query).unwrap();
        let LyricsAnswer::Found(found) = found else {
            panic!("{found:?}")
        };
        fs::write(&found.path, "[00:01.00]Other").unwrap();
        assert!(load_lyrics(&found).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    /// Needs a network connection: cargo test finds_real_lyrics -- --ignored
    #[test]
    #[ignore]
    fn finds_real_lyrics() {
        let root = std::env::temp_dir().join(format!("varnisher-lrclib-{}", std::process::id()));
        let find = |artist: &str, title: &str, seconds| {
            let query = SongQuery {
                artist: artist.to_owned(),
                title: title.to_owned(),
                album: Some("Not its album".to_owned()),
                seconds,
            };
            find_lyrics_cached(&crate::backend::lrclib::Lrclib, &root, &query).unwrap()
        };
        let state = |answer| match answer {
            LyricsAnswer::Found(found) => found.state,
            other => panic!("{other:?}"),
        };
        let band = "System Of A Down";
        assert_eq!(state(find(band, "Aerials", Some(235))), LyricsState::Timed);
        assert_eq!(state(find(band, "Aerials", Some(3000))), LyricsState::Plain);
        assert_eq!(state(find(band, "Aerials", None)), LyricsState::Plain);
        assert_eq!(
            find("Metallica", "Orion", Some(507)),
            LyricsAnswer::Instrumental
        );
        assert_eq!(
            find(band, "Not One Of Their Songs", Some(200)),
            LyricsAnswer::NotFound
        );
        fs::remove_dir_all(&root).unwrap();
    }
}
