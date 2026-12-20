//! Looks up one album or cover online. The UI asks for them one by one in the background,
//! so it can show the results as they arrive and stop at any time.

use crate::types::{AlbumLookup, AlbumLookupRequest, CoverLookup, CoverLookupRequest};
use music_varnisher::actions::album_tagger::get_track_queries;
use music_varnisher::actions::cover_art::option_from_image;
use music_varnisher::backend::album_cache::find_album_cached;
use music_varnisher::backend::album_lookup::{LookupError, MusicCatalog};
use music_varnisher::backend::cover::CoverSource;
use music_varnisher::backend::cover_lookup::find_cover_cached;
use music_varnisher::backend::musicbrainz::MusicBrainz;
use music_varnisher::paths::{expand_tilde, get_only_audio_files, is_plain_name};

#[tauri::command]
pub async fn look_up_album(req: AlbumLookupRequest) -> Result<AlbumLookup, String> {
    tauri::async_runtime::spawn_blocking(move || look_up_album_impl(req, &MusicBrainz))
        .await
        .map_err(|e| format!("Album lookup failed: {e}"))?
}

fn look_up_album_impl(
    req: AlbumLookupRequest,
    catalog: &dyn MusicCatalog,
) -> Result<AlbumLookup, String> {
    let dir = expand_tilde(&req.parent_folder).join(&req.folder);
    if !is_plain_name(&req.folder) || !dir.is_dir() {
        return Err(format!("Invalid folder: {dir:?}"));
    }
    let files = get_only_audio_files(&dir);
    let result = find_album_cached(
        catalog,
        &expand_tilde(&req.cache_file),
        &get_track_queries(&files),
        files.len(),
    );
    let service_failed = matches!(result.album, Err(LookupError::Catalog(_)));
    let (album, message) = match result.album {
        Ok(album) => (Some(album), None),
        Err(e) => (None, Some(e.to_string())),
    };
    Ok(AlbumLookup {
        album,
        message,
        service_failed,
        cache_problem: result.cache_problem,
    })
}

#[tauri::command]
pub async fn look_up_cover(req: CoverLookupRequest) -> Result<CoverLookup, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cache_dir = expand_tilde(&req.cache_file).with_file_name("covers");
        let found = find_cover_cached(&MusicBrainz, &cache_dir, &req.artist, &req.album);
        let service_failed = matches!(found, Err(LookupError::Catalog(_)));
        let cover = found.map_err(|e| e.to_string()).and_then(|path| {
            let mut cover = option_from_image(&path)?;
            cover.source = CoverSource::Download { path };
            Ok(cover)
        });
        let (cover, message) = match cover {
            Ok(cover) => (Some(cover), None),
            Err(e) => (None, Some(e)),
        };
        CoverLookup {
            cover,
            message,
            service_failed,
        }
    })
    .await
    .map_err(|e| format!("Cover lookup failed: {e}"))
}
