use reqwest::Client;
use serde::Deserialize;
use std::{sync::Mutex, thread, time::Duration};
type ErrorType = Box<dyn std::error::Error>;

const ENDPOINT: &str = "https://musicbrainz.org/ws/2/recording/";
// The service requires an identifying User-Agent, will put one when the software will be ready.
const USER_AGENT: &str = concat!("temp-agent", "/", "0.001", " ( your-email@example.com )");
const DELAY_AFTER_REQUEST: Duration = Duration::from_secs(1);

/// Held during a request and the wait after it, so requests stay at least
/// one second apart even if called from several threads.
static REQUEST_LOCK: Mutex<()> = Mutex::new(());

#[derive(Deserialize)]
struct SearchResponse {
    recordings: Vec<Recording>,
}

#[derive(Deserialize)]
struct Recording {
    #[serde(default)]
    releases: Vec<Release>,
}

#[derive(Deserialize)]
struct Release {
    title: String,
    #[serde(rename = "release-group")]
    release_group: Option<ReleaseGroup>,
}

#[derive(Deserialize)]
struct ReleaseGroup {
    #[serde(rename = "primary-type")]
    primary_type: Option<String>,
    #[serde(rename = "secondary-types", default)]
    secondary_types: Vec<String>,
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Looks up the album a track appears on. Blocking, so don't call it on the UI thread.
pub fn find_album_for_track(artist: Option<&str>, title: &str) -> Result<String, ErrorType> {
    let query = match artist {
        Some(artist) => format!(
            r#"recording:"{}" AND artist:"{}""#,
            escape(title),
            escape(artist)
        ),
        None => format!(r#"recording:"{}""#, escape(title)),
    };

    let response: SearchResponse = {
        let _guard = REQUEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let result: Result<SearchResponse, reqwest::Error> = reqwest::blocking::Client::builder()
            .user_agent(USER_AGENT)
            .build()?
            .get(ENDPOINT)
            .query(&[("query", query.as_str()), ("fmt", "json"), ("limit", "5")])
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.json());
        thread::sleep(DELAY_AFTER_REQUEST);
        result?
    };

    let releases: Vec<Release> = response
        .recordings
        .into_iter()
        .flat_map(|r| r.releases)
        .collect();

    let is_plain_album = |r: &Release| {
        r.release_group.as_ref().is_some_and(|g| {
            g.primary_type.as_deref() == Some("Album") && g.secondary_types.is_empty()
        })
    };

    let chosen = releases
        .iter()
        .find(|r| is_plain_album(r))
        .or_else(|| releases.first())
        .ok_or("no album found for this track")?;

    Ok(chosen.title.clone())
}
