use std::path::{Path, PathBuf};

use crate::backend::format_is_supported;

pub mod actions;
pub mod backend;
pub mod ids;
pub mod paths;

use crate::backend::id3_wrapper::{
    ErrorType, TrackNumber, set_artist_to, set_id3_album_name_to, set_title_to, set_track_number_to,
};

pub struct TrackTags {
    pub album: Option<String>,
    pub artist: Option<String>,
    pub track_number: TrackNumber,
    pub title: String,
}

pub fn is_audio_and_supported(file: &Path) -> bool {
    file.is_file()
        && file
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(format_is_supported)
}

pub fn tag_copy(target: &Path, tags: &TrackTags) -> Result<(), ErrorType> {
    if let Some(album) = &tags.album {
        set_id3_album_name_to(target, album)?;
    }
    if let Some(artist) = &tags.artist {
        set_artist_to(target, artist)?;
    }
    set_track_number_to(target, tags.track_number)?;
    set_title_to(target, &tags.title)?;
    Ok(())
}
