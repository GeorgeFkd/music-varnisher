//! Cover images for the UI.

use crate::types::LoadCoverRequest;
use music_varnisher::actions::cover_art::{CoverOption, option_from_image};
use music_varnisher::backend::cover::load_cover as load;
use music_varnisher::paths::{expand_tilde, is_plain_name};
use std::path::PathBuf;

/// The bytes of one image, for a preview.
#[tauri::command]
pub async fn load_cover(req: LoadCoverRequest) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if !is_plain_name(&req.folder) {
            return Err(format!("Invalid folder name: {:?}", req.folder));
        }
        let dir = expand_tilde(&req.parent_folder).join(&req.folder);
        load(&dir, &req.cover).map(|cover| tauri::ipc::Response::new(cover.data))
    })
    .await
    .map_err(|e| format!("Loading the cover failed: {e}"))?
}

/// Checks an image that the user picked.
#[tauri::command]
pub async fn inspect_image(path: PathBuf) -> Result<CoverOption, String> {
    tauri::async_runtime::spawn_blocking(move || option_from_image(&path))
        .await
        .map_err(|e| format!("Reading the image failed: {e}"))?
}
