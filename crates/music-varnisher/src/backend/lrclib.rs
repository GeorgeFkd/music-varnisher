use std::time::Duration;

use reqwest::StatusCode;
use serde::Deserialize;

use crate::{
    backend::{
        album_lookup::ErrorType,
        http::Service,
        lyrics_lookup::{LyricsCatalog, SongLyrics, SongQuery},
    },
    message::Message,
    msg,
};

const GET: &str = "https://lrclib.net/api/get";
const SEARCH: &str = "https://lrclib.net/api/search";
/// The service asks for 200 to 500 ms when going through a whole library.
static SERVICE: Service = Service::new(Duration::from_millis(300));
/// Others are refused.
const ALLOWED_SECONDS: std::ops::RangeInclusive<u32> = 1..=3600;

pub struct Lrclib;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    track_name: Option<String>,
    artist_name: Option<String>,
    duration: Option<f64>,
    #[serde(default)]
    instrumental: bool,
    plain_lyrics: Option<String>,
    synced_lyrics: Option<String>,
}

impl From<Record> for SongLyrics {
    fn from(record: Record) -> Self {
        Self {
            artist: record.artist_name.unwrap_or_default(),
            title: record.track_name.unwrap_or_default(),
            seconds: record.duration,
            is_instrumental: record.instrumental,
            plain: record.plain_lyrics,
            timed: record.synced_lyrics,
        }
    }
}

fn describe(song: &SongQuery, error: impl Into<ErrorType>) -> ErrorType {
    let reason = Message::from_error(error.into());
    msg!("backend.reason.searchFailed", service = "LRCLIB", name = &song.title, reason = reason).into()
}

impl LyricsCatalog for Lrclib {
    fn find_exact(&self, song: &SongQuery) -> Result<Option<SongLyrics>, ErrorType> {
        let Some(seconds) = song.seconds.filter(|s| ALLOWED_SECONDS.contains(s)) else {
            return Ok(None);
        };
        let seconds = seconds.to_string();
        let mut query = vec![
            ("artist_name", song.artist.as_str()),
            ("track_name", song.title.as_str()),
            ("duration", seconds.as_str()),
        ];
        query.extend(song.album.as_deref().map(|album| ("album_name", album)));
        let response = SERVICE.get(GET, &query).map_err(|e| describe(song, e))?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let record: Record = response
            .error_for_status()
            .and_then(|r| r.json())
            .map_err(|e| describe(song, e))?;
        Ok(Some(record.into()))
    }

    fn search(&self, song: &SongQuery) -> Result<Vec<SongLyrics>, ErrorType> {
        let query = [
            ("artist_name", song.artist.as_str()),
            ("track_name", song.title.as_str()),
        ];
        let records: Vec<Record> = SERVICE
            .get(SEARCH, &query)
            .map_err(|e| describe(song, e))?
            .error_for_status()
            .and_then(|r| r.json())
            .map_err(|e| describe(song, e))?;
        Ok(records.into_iter().map(SongLyrics::from).collect())
    }
}
