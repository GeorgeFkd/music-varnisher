//! Finds the album a folder of tracks belongs to, using any online music catalog.
//!
//! A single song title is not enough to identify an album: the same song is usually also on
//! live albums, compilations and singles, and other songs share its name. So several tracks
//! are searched, and the album that contains most of them wins.

use std::collections::{BTreeMap, BTreeSet};

pub type ErrorType = Box<dyn std::error::Error>;

/// Every searched track is one or more requests to a rate limited service.
const MAX_TRACKS_TO_SEARCH: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackQuery {
    pub title: String,
    pub artist: Option<String>,
}

/// One appearance of a recording on an album, as reported by a catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumAppearance {
    /// Identifies the album within the catalog. Editions of the same album should share it.
    pub album_id: String,
    pub album_title: String,
    /// The title of the recording that was found, which might differ from the searched one.
    pub track_title: String,
    /// False for singles, EPs, live albums, compilations etc.
    pub is_studio_album: bool,
    /// Number of tracks on this edition of the album.
    pub track_count: Option<usize>,
}

/// An online music database (MusicBrainz, Spotify, ...).
pub trait MusicCatalog {
    /// Returns the albums the track might appear on. Loose matches are fine, they get
    /// filtered afterwards. No results is an empty list, not an error.
    fn find_appearances(&self, track: &TrackQuery) -> Result<Vec<AlbumAppearance>, ErrorType>;
}

struct Candidate {
    title: String,
    is_studio_album: bool,
    matched_tracks: BTreeSet<usize>,
    /// How far the closest edition is from the number of tracks we have.
    track_count_distance: usize,
}

impl Candidate {
    /// Bigger is better: contains most of our tracks, then studio albums, then similar size.
    fn rank(&self) -> (usize, bool, std::cmp::Reverse<usize>) {
        (
            self.matched_tracks.len(),
            self.is_studio_album,
            std::cmp::Reverse(self.track_count_distance),
        )
    }
}

/// Finds the album that the tracks have in common. `tracks_in_folder` may be larger than
/// `tracks.len()`, since files without a title can't be searched.
/// Blocking, so don't call it on the UI thread.
pub fn find_album(
    catalog: &dyn MusicCatalog,
    tracks: &[TrackQuery],
    tracks_in_folder: usize,
) -> Result<String, ErrorType> {
    let searched = pick_tracks_to_search(tracks);
    if searched.is_empty() {
        return Err("there are no track titles to search with".into());
    }

    let mut candidates: BTreeMap<String, Candidate> = BTreeMap::new();
    for (index, track) in searched.iter().enumerate() {
        let wanted_title = normalize(&track.title);
        for found in catalog.find_appearances(track)? {
            if normalize(&found.track_title) != wanted_title {
                continue;
            }
            let distance = found
                .track_count
                .map_or(usize::MAX, |count| count.abs_diff(tracks_in_folder));
            let candidate = candidates
                .entry(found.album_id)
                .or_insert_with(|| Candidate {
                    title: found.album_title,
                    is_studio_album: found.is_studio_album,
                    matched_tracks: BTreeSet::new(),
                    track_count_distance: usize::MAX,
                });
            candidate.matched_tracks.insert(index);
            candidate.track_count_distance = candidate.track_count_distance.min(distance);
        }
    }

    pick_album(candidates.into_values().collect(), searched.len())
}

fn pick_album(candidates: Vec<Candidate>, searched: usize) -> Result<String, ErrorType> {
    let best_rank = candidates
        .iter()
        .map(Candidate::rank)
        .max()
        .ok_or("none of the tracks were found")?;

    let matched = best_rank.0;
    if matched * 2 <= searched {
        return Err(format!(
            "the tracks don't seem to be from the same album, \
             the best match has only {matched} of the {searched} searched tracks"
        )
        .into());
    }

    // Distinct albums with the same title are fine, the title is all we need.
    let best_titles: BTreeSet<&str> = candidates
        .iter()
        .filter(|c| c.rank() == best_rank)
        .map(|c| c.title.as_str())
        .collect();
    if best_titles.len() > 1 {
        return Err(format!("several albums match equally well: {best_titles:?}").into());
    }
    Ok(best_titles
        .into_iter()
        .next()
        .unwrap_or_default()
        .to_owned())
}

/// Up to MAX_TRACKS_TO_SEARCH tracks with distinct titles, spread evenly over the folder.
fn pick_tracks_to_search(tracks: &[TrackQuery]) -> Vec<TrackQuery> {
    let mut seen = BTreeSet::new();
    let distinct: Vec<TrackQuery> = tracks
        .iter()
        .map(|t| TrackQuery {
            title: without_featuring(&t.title).to_owned(),
            artist: t
                .artist
                .as_deref()
                .map(|a| without_featuring(main_artist(a)).to_owned())
                .filter(|a| !a.is_empty()),
        })
        .filter(|t| !t.title.is_empty() && seen.insert(normalize(&t.title)))
        .collect();

    let count = distinct.len().min(MAX_TRACKS_TO_SEARCH);
    (0..count)
        .map(|i| distinct[i * distinct.len() / count].clone())
        .collect()
}

/// ID3v2.4 separates multiple artists with a null character.
fn main_artist(artist: &str) -> &str {
    artist.split('\0').next().unwrap_or_default()
}

/// "Song (feat. Someone)" -> "Song". Catalogs keep guests out of the title.
fn without_featuring(text: &str) -> &str {
    // ASCII lowercasing keeps the byte positions the same as in the original
    let lower = text.to_ascii_lowercase();
    let end = [
        " feat. ",
        " ft. ",
        " featuring ",
        "(feat.",
        "[feat.",
        "(featuring ",
        "(ft.",
        "[ft.",
    ]
    .iter()
    .filter_map(|marker| lower.find(marker))
    .min()
    .unwrap_or(text.len());
    text[..end].trim()
}

/// Ignores case, whitespace and punctuation, as catalogs write e.g. ’ instead of '.
fn normalize(title: &str) -> String {
    let lower = title.to_lowercase();
    let letters: String = lower.chars().filter(|c| c.is_alphanumeric()).collect();
    if letters.is_empty() {
        lower.trim().to_owned()
    } else {
        letters
    }
}
