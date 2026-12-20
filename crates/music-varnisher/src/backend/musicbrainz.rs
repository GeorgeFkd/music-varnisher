use reqwest::{StatusCode, blocking::Client, header::RETRY_AFTER};
use serde::Deserialize;
use std::{
    sync::{LazyLock, Mutex},
    thread,
    time::{Duration, Instant},
};

use crate::backend::album_lookup::{AlbumAppearance, ErrorType, MusicCatalog, TrackQuery};

const ENDPOINT: &str = "https://musicbrainz.org/ws/2/recording/";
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
        let response = search(&build_query(track))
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

fn search(query: &str) -> Result<SearchResponse, ErrorType> {
    let client = CLIENT.as_ref().map_err(|e| e.clone())?;
    let mut last_request = LAST_REQUEST.lock().unwrap_or_else(|e| e.into_inner());

    let mut attempt = 1;
    loop {
        if let Some(last) = *last_request {
            thread::sleep(MIN_TIME_BETWEEN_REQUESTS.saturating_sub(last.elapsed()));
        }
        let result = client
            .get(ENDPOINT)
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
