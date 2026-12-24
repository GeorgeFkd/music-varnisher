//! Looks up the genres of an album, and keeps what was found for the next time.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};

use crate::{
    backend::album_lookup::{ErrorType, LookupError, normalize},
    ids::fnv1a,
    message::raw,
    msg,
    paths::write_atomically,
};

/// Fixed for now: more genres are mostly noise.
pub const MAX_GENRES: usize = 3;
/// Votes count up and down, so a genre can have 0 votes.
pub const DEFAULT_MIN_VOTES: i32 = 1;
/// Votes and genres change, and a missing album might be added.
const REFRESH_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// A tag or a genre, and how many people voted for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vote {
    pub name: String,
    pub count: i32,
}

/// What the catalog knows about an album.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlbumVotes {
    /// Also tags that are not genres, like "fish on cover"
    pub tags: Vec<Vote>,
    /// For the artist's genres, if the album has none
    pub artist_id: Option<String>,
}

/// An online source of genres.
pub trait GenreCatalog {
    /// The names of all genres that the catalog knows.
    fn all_genres(&self) -> Result<Vec<String>, ErrorType>;
    /// `None` if the album isn't in the catalog.
    fn album_votes(&self, artist: &str, album: &str) -> Result<Option<AlbumVotes>, ErrorType>;
    /// Only genres.
    fn artist_genres(&self, artist_id: &str) -> Result<Vec<Vote>, ErrorType>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundGenres {
    /// The most voted first
    pub genres: Vec<String>,
    /// The album had no genre with enough votes
    pub from_artist: bool,
}

/// The most voted ones with at least `min_votes`, at most `MAX_GENRES`.
pub fn pick_genres(votes: &[Vote], min_votes: i32) -> Vec<String> {
    let mut kept: Vec<&Vote> = votes.iter().filter(|v| v.count >= min_votes).collect();
    // Stable, so equal ones keep the catalog's order
    kept.sort_by_key(|v| -v.count);
    kept.into_iter()
        .take(MAX_GENRES)
        .map(|v| v.name.clone())
        .collect()
}

/// Blocking. The genres of the album, or of its artist if the album has none with enough votes.
pub fn find_genres_cached(
    catalog: &dyn GenreCatalog,
    cache_dir: &Path,
    artist: &str,
    album: &str,
    min_votes: i32,
) -> Result<FoundGenres, LookupError> {
    if !cache_dir.is_absolute() {
        let message = msg!("backend.reason.needsCompletePath", path = cache_dir);
        return Err(LookupError::Catalog(message));
    }
    // Several artists in one tag are separated by a zero byte
    let artist = artist.split('\0').next().unwrap_or_default();
    let key = fnv1a(&format!("{}\0{}", normalize(artist), normalize(album)));
    let album_file = cache_dir.join(format!("album-{key:016x}.json"));
    let marker = cache_dir.join(format!("album-{key:016x}.none"));
    let not_found =
        || LookupError::NoMatch(msg!("backend.reason.albumNotOnMusicBrainz", album = album));

    let votes = match read_cached::<AlbumVotes>(&album_file) {
        Some(votes) => votes,
        None if is_recent(&marker) => return Err(not_found()),
        None => {
            let Some(mut votes) = catalog
                .album_votes(artist, album)
                .map_err(LookupError::catalog)?
            else {
                save(&marker, b"")?;
                return Err(not_found());
            };
            let genres = genre_names(catalog, cache_dir)?;
            votes
                .tags
                .retain(|t| genres.contains(&t.name.to_lowercase()));
            save(&album_file, &to_json(&votes)?)?;
            votes
        }
    };

    let genres = pick_genres(&votes.tags, min_votes);
    if !genres.is_empty() {
        return Ok(FoundGenres {
            genres,
            from_artist: false,
        });
    }
    let no_genres = || LookupError::NoMatch(msg!("backend.reason.noGenres", album = album));
    // Used in a file name
    let Some(id) = votes
        .artist_id
        .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-'))
    else {
        return Err(no_genres());
    };
    let artist_file = cache_dir.join(format!("artist-{id}.json"));
    let artist_votes = match read_cached::<Vec<Vote>>(&artist_file) {
        Some(votes) => votes,
        None => {
            let votes = catalog.artist_genres(&id).map_err(LookupError::catalog)?;
            save(&artist_file, &to_json(&votes)?)?;
            votes
        }
    };
    let genres = pick_genres(&artist_votes, min_votes);
    if genres.is_empty() {
        return Err(no_genres());
    }
    Ok(FoundGenres {
        genres,
        from_artist: true,
    })
}

/// Lowercase, downloaded once in a while.
fn genre_names(
    catalog: &dyn GenreCatalog,
    cache_dir: &Path,
) -> Result<HashSet<String>, LookupError> {
    let file = cache_dir.join("all-genres.txt");
    let text = match fs::read_to_string(&file).ok().filter(|_| is_recent(&file)) {
        Some(text) => text,
        None => {
            let names = catalog.all_genres().map_err(LookupError::catalog)?;
            let text = names.join("\n");
            save(&file, text.as_bytes())?;
            text
        }
    };
    Ok(text
        .lines()
        .map(|l| l.trim().to_lowercase())
        .filter(|l| !l.is_empty())
        .collect())
}

fn is_recent(path: &Path) -> bool {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .is_ok_and(|time| time.elapsed().is_ok_and(|age| age < REFRESH_AFTER))
}

/// `None` if missing, outdated or broken, so it is looked up again.
fn read_cached<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    if !is_recent(path) {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn to_json(value: &impl Serialize) -> Result<Vec<u8>, LookupError> {
    serde_json::to_vec(value).map_err(|e| LookupError::catalog(e.into()))
}

fn save(path: &PathBuf, data: &[u8]) -> Result<(), LookupError> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| {
            LookupError::Catalog(msg!(
                "backend.reason.cannotSave",
                path = dir,
                reason = raw(e)
            ))
        })?;
    }
    write_atomically(path, data).map_err(|e| {
        LookupError::Catalog(msg!(
            "backend.reason.cannotSave",
            path = path,
            reason = raw(e)
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn vote(name: &str, count: i32) -> Vote {
        Vote {
            name: name.to_owned(),
            count,
        }
    }

    #[test]
    fn the_most_voted_three_are_picked() {
        let votes = [
            vote("rock", 1),
            vote("jazz", 29),
            vote("modal jazz", 4),
            vote("cool jazz", 7),
            vote("post-bop", 0),
        ];
        assert_eq!(pick_genres(&votes, 1), ["jazz", "cool jazz", "modal jazz"]);
        assert_eq!(pick_genres(&votes, 5), ["jazz", "cool jazz"]);
        assert!(pick_genres(&votes, 30).is_empty());
        // Equal votes keep their order
        let tied = [vote("b", 1), vote("a", 1), vote("c", 1), vote("d", 1)];
        assert_eq!(pick_genres(&tied, 1), ["b", "a", "c"]);
    }

    struct Catalog {
        album: Option<AlbumVotes>,
        artist: Vec<Vote>,
        requests: Cell<usize>,
    }

    impl GenreCatalog for Catalog {
        fn all_genres(&self) -> Result<Vec<String>, ErrorType> {
            self.requests.set(self.requests.get() + 1);
            Ok(vec![
                "Jazz".to_owned(),
                "cool jazz".to_owned(),
                "rock".to_owned(),
            ])
        }
        fn album_votes(&self, _: &str, _: &str) -> Result<Option<AlbumVotes>, ErrorType> {
            self.requests.set(self.requests.get() + 1);
            Ok(self.album.clone())
        }
        fn artist_genres(&self, id: &str) -> Result<Vec<Vote>, ErrorType> {
            assert_eq!(id, "561d854a-6a28");
            self.requests.set(self.requests.get() + 1);
            Ok(self.artist.clone())
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("varnisher-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn tags_that_are_not_genres_are_left_out_and_kept_for_next_time() {
        let dir = temp_dir("genres-album");
        let catalog = Catalog {
            album: Some(AlbumVotes {
                tags: vec![
                    vote("jazz", 29),
                    vote("trumpet jazz", 9),
                    vote("cool jazz", 7),
                ],
                artist_id: Some("561d854a-6a28".to_owned()),
            }),
            artist: vec![],
            requests: Cell::new(0),
        };
        let found = find_genres_cached(&catalog, &dir, "Miles Davis", "Kind of Blue", 1).unwrap();
        assert_eq!(found.genres, ["jazz", "cool jazz"]);
        assert!(!found.from_artist);
        assert_eq!(catalog.requests.get(), 2);

        // A different threshold doesn't need the catalog
        let found = find_genres_cached(&catalog, &dir, "miles davis", "KIND OF BLUE", 10).unwrap();
        assert_eq!(found.genres, ["jazz"]);
        assert_eq!(catalog.requests.get(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_album_without_enough_votes_gets_the_artists_genres() {
        let dir = temp_dir("genres-artist");
        let catalog = Catalog {
            album: Some(AlbumVotes {
                tags: vec![vote("rock", 0)],
                artist_id: Some("561d854a-6a28".to_owned()),
            }),
            artist: vec![vote("jazz", 28), vote("cool jazz", 10)],
            requests: Cell::new(0),
        };
        let found = find_genres_cached(&catalog, &dir, "A", "B", 1).unwrap();
        assert_eq!(found.genres, ["jazz", "cool jazz"]);
        assert!(found.from_artist);
        find_genres_cached(&catalog, &dir, "A", "B", 1).unwrap();
        assert_eq!(catalog.requests.get(), 3, "the artist is kept as well");

        let none = find_genres_cached(&catalog, &dir, "A", "B", 50);
        assert!(matches!(none, Err(LookupError::NoMatch(_))));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_album_is_not_searched_again_soon() {
        let dir = temp_dir("genres-missing");
        let catalog = Catalog {
            album: None,
            artist: vec![],
            requests: Cell::new(0),
        };
        for _ in 0..2 {
            let missing = find_genres_cached(&catalog, &dir, "A", "B", 1);
            assert!(matches!(missing, Err(LookupError::NoMatch(_))));
        }
        assert_eq!(catalog.requests.get(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }
}
