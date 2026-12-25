pub mod album_cache;
pub mod album_lookup;
pub mod cover;
pub mod cover_lookup;
pub mod duration;
pub mod ffmpeg_wrapper;
pub mod genre_lookup;
mod http;
pub mod id3_wrapper;
pub mod loudness;
pub mod lrclib;
pub mod lyrics;
pub mod lyrics_lookup;
pub mod missing_list;
pub mod tag_rules;
pub mod musicbrainz;
pub mod video_list;
pub fn format_is_supported(file_extension: &str) -> bool {
    file_extension.eq("mp3")
}
