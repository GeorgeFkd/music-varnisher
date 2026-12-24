//! Measures the volume of one folder at a time. The UI asks for them in the background, so it
//! can show the results as they arrive and stop at any time.

use music_varnisher::backend::loudness::{MeasuredGain, measure_album};
use music_varnisher::message::{Message, raw};
use music_varnisher::msg;
use music_varnisher::paths::{expand_tilde, get_only_audio_files, is_folder_path};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

/// By page, so stopping on one page doesn't stop the other one.
static STOPS: LazyLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = LazyLock::new(Default::default);

/// All songs of the folder together. `None` if it was stopped.
#[tauri::command]
pub async fn measure_volume(
    owner: String,
    parent_folder: String,
    folder: String,
) -> Result<Option<MeasuredGain>, Message> {
    let stop = Arc::new(AtomicBool::new(false));
    STOPS.lock().unwrap().insert(owner, stop.clone());
    tauri::async_runtime::spawn_blocking(move || {
        measure_volume_impl(&parent_folder, &folder, &stop)
    })
    .await
    .map_err(|e| msg!("backend.error.crashed", reason = raw(e)))?
}

/// Stops what `owner` is measuring, after the songs that are being decoded at the moment.
#[tauri::command]
pub fn stop_measuring_volume(owner: String) {
    if let Some(stop) = STOPS.lock().unwrap().get(&owner) {
        stop.store(true, Ordering::Relaxed);
    }
}

fn measure_volume_impl(
    parent_folder: &str,
    folder: &str,
    stop: &AtomicBool,
) -> Result<Option<MeasuredGain>, Message> {
    let dir = expand_tilde(parent_folder).join(folder);
    if !is_folder_path(folder) || !dir.is_dir() {
        return Err(msg!("backend.error.invalidFolder", path = &dir));
    }
    let names: Vec<String> = get_only_audio_files(&dir)
        .iter()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    measure_album(&dir, &names, stop)
}
