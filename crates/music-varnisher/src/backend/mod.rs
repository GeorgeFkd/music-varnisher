pub mod album_cache;
pub mod album_lookup;
pub mod cover;
pub mod cover_lookup;
pub mod ffmpeg_wrapper;
pub mod id3_wrapper;
pub mod scanner;
pub mod musicbrainz;
pub mod video_list;
pub fn format_is_supported(file_extension: &str) -> bool {
    file_extension.eq("mp3")
}
