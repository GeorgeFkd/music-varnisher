use reqwest::StatusCode;
use serde::{Deserialize, de::DeserializeOwned};
use std::{io::Read, time::Duration};

use crate::backend::{
    album_lookup::{AlbumAppearance, ErrorType, MusicCatalog, TrackQuery, normalize},
    cover::MAX_COVER_BYTES,
    cover_lookup::CoverCatalog,
    genre_lookup::{AlbumVotes, GenreCatalog, Vote},
    http::{Service, client},
};
use crate::{message::Message, msg};

const RECORDINGS: &str = "https://musicbrainz.org/ws/2/recording/";
const RELEASE_GROUPS: &str = "https://musicbrainz.org/ws/2/release-group/";
const ARTISTS: &str = "https://musicbrainz.org/ws/2/artist/";
/// One name per line
const ALL_GENRES: &str = "https://musicbrainz.org/ws/2/genre/all";
/// Uses the IDs of MusicBrainz, but has no rate limit
const COVERS: &str = "https://coverartarchive.org/release-group";
/// Editions and singles with the same name. Not all of them have a cover.
const MAX_ALBUMS_WITHOUT_COVER: usize = 3;
/// The maximum the service allows. Popular songs have a lot of live recordings.
const RESULTS_PER_SEARCH: &str = "100";
static SERVICE: Service = Service::new(Duration::from_millis(1100));

pub struct MusicBrainz;

#[derive(Deserialize)]
struct SearchResponse {
    recordings: Vec<Recording>,
}

#[derive(Deserialize)]
struct Recording {
    title: String,
    #[serde(default)]
    releases: Vec<Release>,
}

#[derive(Deserialize)]
struct Release {
    id: String,
    title: String,
    status: Option<String>,
    #[serde(rename = "track-count")]
    track_count: Option<usize>,
    #[serde(rename = "release-group")]
    release_group: Option<ReleaseGroup>,
}

/// All editions of the same album.
#[derive(Deserialize)]
struct ReleaseGroup {
    id: String,
    title: Option<String>,
    #[serde(rename = "primary-type")]
    primary_type: Option<String>,
    #[serde(rename = "secondary-types", default)]
    secondary_types: Vec<String>,
}

impl MusicCatalog for MusicBrainz {
    fn find_appearances(&self, track: &TrackQuery) -> Result<Vec<AlbumAppearance>, ErrorType> {
        let response = search::<SearchResponse>(RECORDINGS, &build_query(track)).map_err(|e| {
            msg!(
                "backend.reason.searchFailed",
                service = "MusicBrainz",
                name = &track.title,
                reason = Message::from_error(e)
            )
        })?;

        Ok(response
            .recordings
            .into_iter()
            .flat_map(|recording| {
                let track_title = recording.title;
                recording
                    .releases
                    .into_iter()
                    .filter(|r| r.status.as_deref() != Some("Bootleg"))
                    .map(move |release| to_appearance(&track_title, release))
            })
            .collect())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct AlbumSearchResponse {
    release_groups: Vec<FoundAlbum>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct FoundAlbum {
    id: String,
    title: String,
    primary_type: Option<String>,
    #[serde(default)]
    secondary_types: Vec<String>,
    #[serde(default)]
    artist_credit: Vec<ArtistCredit>,
    /// With votes. Genres are tags as well.
    #[serde(default)]
    tags: Vec<Vote>,
}

#[derive(Deserialize)]
struct ArtistCredit {
    name: String,
    #[serde(default)]
    joinphrase: String,
    artist: Option<CreditedArtist>,
}

#[derive(Deserialize)]
struct CreditedArtist {
    id: String,
}

#[derive(Deserialize)]
struct ArtistGenres {
    #[serde(default)]
    genres: Vec<Vote>,
}

impl FoundAlbum {
    /// The search also returns similar names.
    fn is(&self, artist: &str, album: &str) -> bool {
        let all_artists: String = self
            .artist_credit
            .iter()
            .flat_map(|c| [c.name.as_str(), c.joinphrase.as_str()])
            .collect();
        let artist = normalize(artist);
        let is_artist = normalize(&all_artists) == artist
            || self
                .artist_credit
                .iter()
                .any(|c| normalize(&c.name) == artist);
        is_artist && normalize(&self.title) == normalize(album)
    }

    fn is_studio_album(&self) -> bool {
        self.primary_type.as_deref() == Some("Album") && self.secondary_types.is_empty()
    }
}

/// The albums with exactly these names, studio albums first.
fn find_albums(artist: &str, album: &str) -> Result<Vec<FoundAlbum>, ErrorType> {
    let query = format!(
        r#"releasegroup:"{}" AND artist:"{}""#,
        escape(album),
        escape(artist)
    );
    let mut found = search::<AlbumSearchResponse>(RELEASE_GROUPS, &query)
        .map_err(|e| {
            msg!(
                "backend.reason.searchFailed",
                service = "MusicBrainz",
                name = album,
                reason = Message::from_error(e)
            )
        })?
        .release_groups;
    found.retain(|a| a.is(artist, album));
    found.sort_by_key(|a| !a.is_studio_album());
    Ok(found)
}

impl GenreCatalog for MusicBrainz {
    fn all_genres(&self) -> Result<Vec<String>, ErrorType> {
        let response = SERVICE.get(ALL_GENRES, &[("fmt", "txt")]).map_err(|e| {
            msg!(
                "backend.reason.genreListFailed",
                reason = Message::from_error(e)
            )
        })?;
        let text = response.error_for_status()?.text()?;
        Ok(text.lines().map(str::to_owned).collect())
    }

    fn album_votes(&self, artist: &str, album: &str) -> Result<Option<AlbumVotes>, ErrorType> {
        // Editions of one album are a single group, so the first is the album
        Ok(find_albums(artist, album)?
            .into_iter()
            .next()
            .map(|found| AlbumVotes {
                tags: found.tags,
                artist_id: found
                    .artist_credit
                    .into_iter()
                    .find_map(|c| c.artist)
                    .map(|a| a.id),
            }))
    }

    fn artist_genres(&self, artist_id: &str) -> Result<Vec<Vote>, ErrorType> {
        let response = SERVICE
            .get(
                &format!("{ARTISTS}{artist_id}"),
                &[("inc", "genres"), ("fmt", "json")],
            )
            .map_err(|e| {
                msg!(
                    "backend.reason.artistFailed",
                    reason = Message::from_error(e)
                )
            })?;
        Ok(response.error_for_status()?.json::<ArtistGenres>()?.genres)
    }
}

impl CoverCatalog for MusicBrainz {
    fn find_cover(&self, artist: &str, album: &str) -> Result<Option<Vec<u8>>, ErrorType> {
        let found = find_albums(artist, album)?;
        for album in found.iter().take(MAX_ALBUMS_WITHOUT_COVER) {
            let cover = download_cover(&album.id).map_err(|e| {
                msg!(
                    "backend.reason.coverDownloadFailed",
                    album = &album.title,
                    reason = Message::from_error(e)
                )
            })?;
            if cover.is_some() {
                return Ok(cover);
            }
        }
        Ok(None)
    }
}

fn download_cover(album_id: &str) -> Result<Option<Vec<u8>>, ErrorType> {
    let response = client()?
        .get(format!("{COVERS}/{album_id}/front-500"))
        .send()?;
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let mut data = Vec::new();
    response
        .error_for_status()?
        .take(MAX_COVER_BYTES + 1)
        .read_to_end(&mut data)?;
    Ok(Some(data))
}

fn to_appearance(track_title: &str, release: Release) -> AlbumAppearance {
    let track_title = track_title.to_owned();
    let track_count = release.track_count;
    match release.release_group {
        Some(group) => AlbumAppearance {
            is_studio_album: group.primary_type.as_deref() == Some("Album")
                && group.secondary_types.is_empty(),
            album_id: group.id,
            album_title: group.title.unwrap_or(release.title),
            track_title,
            track_count,
        },
        None => AlbumAppearance {
            is_studio_album: false,
            album_id: release.id,
            album_title: release.title,
            track_title,
            track_count,
        },
    }
}

fn build_query(track: &TrackQuery) -> String {
    // Leaving bootlegs out keeps them from using up the limited number of results
    let mut query = format!(
        r#"recording:"{}" AND status:official"#,
        escape(&track.title)
    );
    if let Some(artist) = &track.artist {
        query.push_str(&format!(r#" AND artist:"{}""#, escape(artist)));
    }
    query
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn search<T: DeserializeOwned>(endpoint: &str, query: &str) -> Result<T, ErrorType> {
    let query = [
        ("query", query),
        ("fmt", "json"),
        ("limit", RESULTS_PER_SEARCH),
    ];
    let response = SERVICE.get(endpoint, &query)?;
    Ok(response.error_for_status()?.json()?)
}
