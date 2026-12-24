use std::{
    ffi::OsStr,
    fs::{self, DirEntry},
    io,
    path::{Path, PathBuf},
};

use crate::{
    is_audio_and_supported,
    message::{Message, raw},
    msg,
};

/// Resolves symlinks and `..` even if the path doesn't exist yet,
/// by canonicalizing the deepest existing ancestor.
pub fn resolve_path(path: &Path) -> io::Result<PathBuf> {
    let mut existing = path.to_path_buf();
    let mut rest = Vec::new();
    while !existing.exists() {
        match existing.file_name() {
            Some(name) => rest.push(name.to_owned()),
            None => break,
        }
        if !existing.pop() {
            break;
        }
    }
    let mut resolved = existing.canonicalize()?;
    for part in rest.iter().rev() {
        resolved.push(part);
    }
    Ok(resolved)
}

/// Keeps a tag value usable as a single path component.
pub fn sanitize_component(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

pub fn get_only_audio_files(dir: &Path) -> Vec<DirEntry> {
    fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| is_audio_and_supported(&e.path()))
        .collect()
}

pub fn expand_tilde(path: &str) -> PathBuf {
    if path == "~" || path.starts_with("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(path[1..].trim_start_matches('/'));
        }
    }
    PathBuf::from(path)
}

pub fn is_plain_name(name: &str) -> bool {
    Path::new(name).file_name() == Some(OsStr::new(name))
}

/// A tag value usable as one path component, never empty, `.` or `..`.
pub fn safe_component(text: &str, fallback: &str) -> String {
    let cleaned = sanitize_component(text);
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        fallback.to_owned()
    } else {
        cleaned
    }
}

/// Err unless the destination is a different folder that is neither inside
/// the library nor contains it.
pub fn check_destination_outside_library(
    library: &Path,
    destination: &Path,
) -> Result<(), Message> {
    let library = resolve_path(library)
        .map_err(|e| msg!("backend.error.cannotRead", path = library, reason = raw(e)))?;
    let destination = resolve_path(destination).map_err(|e| {
        msg!(
            "backend.error.cannotRead",
            path = destination,
            reason = raw(e)
        )
    })?;
    if destination.starts_with(&library) || library.starts_with(&destination) {
        return Err(msg!(
            "backend.error.destinationInLibrary",
            destination = &destination,
            library = &library
        ));
    }
    Ok(())
}

/// Replaces the file in one step, so a crash can't leave a half written one behind.
pub fn write_atomically(path: &Path, content: impl AsRef<[u8]>) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, content)?;
    std::fs::rename(&temp, path)
}
