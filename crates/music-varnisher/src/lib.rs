use std::path::Path;

use crate::backend::format_is_supported;

pub mod actions;
pub mod backend;
pub mod ids;
pub mod message;
pub mod paths;

pub fn is_audio_and_supported(file: &Path) -> bool {
    file.is_file()
        && file
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(format_is_supported)
}
