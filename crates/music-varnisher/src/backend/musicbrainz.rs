use reqwest::{StatusCode, blocking::Client, header::RETRY_AFTER};
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    io::Read,
    sync::{LazyLock, Mutex},
    thread,
    time::{Duration, Instant},
};

use crate::backend::{
    album_lookup::{AlbumAppearance, ErrorType, MusicCatalog, TrackQuery, normalize},
    cover::MAX_COVER_BYTES,
    cover_lookup::CoverCatalog,
};

const RECORDINGS: &str = "https://musicbrainz.org/ws/2/recording/";
const RELEASE_GROUPS: &str = "https://musicbrainz.org/ws/2/release-group/";
/// Uses the IDs of MusicBrainz, but has no rate limit
const COVERS: &str = "https://coverartarchive.org/release-group";
/// Editions and singles with the same name. Not all of them have a cover.
const MAX_ALBUMS_WITHOUT_COVER: usize = 3;
/// The service requires an identifying User-Agent with a way to contact the developer.
const USER_AGENT: &str = concat!(
    "music-varnisher/",
    env!("CARGO_PKG_VERSION"),
    " ( https://github.com/georgefkd/music-varnisher )"
);
/// The maximum the service allows. Popular songs have a lot of live recordings.
const RESULTS_PER_SEARCH: &str = "100";
const TIMEOUT: Duration = Duration::from_secs(30);
const MIN_TIME_BETWEEN_REQUESTS: Duration = Duration::from_millis(1100);
/// The service often answers that it is busy, even when requests are properly spaced.
const MAX_ATTEMPTS: u32 = 6;
const MAX_RETRY_DELAY: Duration = Duration::from_secs(10);

/// When the last request finished. Held during a request, so requests stay
/// spaced apart even if made from several threads.
static LAST_REQUEST: Mutex<Option<Instant>> = Mutex::new(None);

/// Shared, so the connection stays open between the searches.
static CLIENT: LazyLock<Result<Client, String>> = LazyLock::new(|| {
    Client::builder()
        .user_agent(USER_AGENT)
        .timeout(TIMEOUT)
        .build()
        .map_err(|e| e.to_string())
});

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
        let response = search::<SearchResponse>(RECORDINGS, &build_query(track))
            .map_err(|e| format!("searching MusicBrainz for {:?} failed: {e}", track.title))?;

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
}

#[derive(Deserialize)]
struct ArtistCredit {
    name: String,
    #[serde(default)]
    joinphrase: String,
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

impl CoverCatalog for MusicBrainz {
    fn find_cover(&self, artist: &str, album: &str) -> Result<Option<Vec<u8>>, ErrorType> {
        let query = format!(
            r#"releasegroup:"{}" AND artist:"{}""#,
            escape(album),
            escape(artist)
        );
        let mut found = search::<AlbumSearchResponse>(RELEASE_GROUPS, &query)
            .map_err(|e| format!("searching MusicBrainz for {album:?} failed: {e}"))?
            .release_groups;
        found.retain(|a| a.is(artist, album));
        found.sort_by_key(|a| !a.is_studio_album());
        for album in found.iter().take(MAX_ALBUMS_WITHOUT_COVER) {
            let cover = download_cover(&album.id)
                .map_err(|e| format!("downloading the cover of {:?} failed: {e}", album.title))?;
            if cover.is_some() {
                return Ok(cover);
            }
        }
        Ok(None)
    }
}

fn download_cover(album_id: &str) -> Result<Option<Vec<u8>>, ErrorType> {
    let client = CLIENT.as_ref().map_err(|e| e.clone())?;
    let response = client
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
    let client = CLIENT.as_ref().map_err(|e| e.clone())?;
    let mut last_request = LAST_REQUEST.lock().unwrap_or_else(|e| e.into_inner());

    let mut attempt = 1;
    loop {
        if let Some(last) = *last_request {
            thread::sleep(MIN_TIME_BETWEEN_REQUESTS.saturating_sub(last.elapsed()));
        }
        let result = client
            .get(endpoint)
            .query(&[
                ("query", query),
                ("fmt", "json"),
                ("limit", RESULTS_PER_SEARCH),
            ])
            .send();
        *last_request = Some(Instant::now());

        let response = result?;
        let is_busy = matches!(
            response.status(),
            StatusCode::SERVICE_UNAVAILABLE | StatusCode::TOO_MANY_REQUESTS
        );
        if !is_busy || attempt == MAX_ATTEMPTS {
            return Ok(response.error_for_status()?.json()?);
        }

        let requested_delay = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok()?.parse().ok())
            .map(Duration::from_secs);
        let delay = requested_delay.unwrap_or(Duration::from_secs(1 << (attempt - 1)));
        thread::sleep(delay.min(MAX_RETRY_DELAY));
        attempt += 1;
    }
}
