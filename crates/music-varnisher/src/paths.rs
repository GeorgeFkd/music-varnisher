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

/// A folder of a library, either directly in it or inside one of those, as in "Artist/Album".
pub fn is_folder_path(path: &str) -> bool {
    path.split('/').count() <= 2 && path.split('/').all(is_plain_name)
}

/// The folder of an album, as in "Artist/Album". `None` if one of the names is missing.
pub fn artist_album_folder(artist: &str, album: &str) -> Option<String> {
    Some(format!(
        "{}/{}",
        folder_component(artist)?,
        folder_component(album)?
    ))
}

/// A tag value usable as the name of a folder on every system.
fn folder_component(text: &str) -> Option<String> {
    const MAX_BYTES: usize = 200;
    // Names of devices on Windows
    const RESERVED: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
    // Dots at the start hide a folder, and Windows drops them at the end
    let is_edge = |c: char| c == '.' || c.is_whitespace();
    let visible: String = text.chars().filter(|c| !c.is_control()).collect();
    let mut name = sanitize_component(&visible)
        .trim_matches(is_edge)
        .to_owned();
    while name.len() > MAX_BYTES {
        name.pop();
    }
    name.truncate(name.trim_end_matches(is_edge).len());
    if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(&name)) {
        name.push('_');
    }
    (!name.is_empty()).then_some(name)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_folders_are_usable_everywhere() {
        let folder = |artist, album| artist_album_folder(artist, album);
        assert_eq!(folder("AC/DC", "Live: 1").as_deref(), Some("AC_DC/Live_ 1"));
        assert_eq!(
            folder(" R.E.M. ", "...And Justice").as_deref(),
            Some("R.E.M/And Justice")
        );
        assert_eq!(folder("Con", "A\nB").as_deref(), Some("Con_/AB"));
        for (artist, album) in [("", "Album"), ("Band", " "), ("..", "Album"), ("Band", ".")] {
            assert_eq!(folder(artist, album), None);
        }
        let long = folder("Band", &"ω".repeat(300)).unwrap();
        assert_eq!(long, format!("Band/{}", "ω".repeat(100)));
    }

    #[test]
    fn folder_paths_stay_inside_the_library() {
        for path in ["Album", "Band/Album"] {
            assert!(is_folder_path(path), "{path}");
        }
        for path in [
            "", "/", "/etc", "..", "Band/..", "../Album", "a/b/c", "a//b", "a/",
        ] {
            assert!(!is_folder_path(path), "{path}");
        }
    }
}
