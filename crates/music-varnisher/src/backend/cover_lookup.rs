//! Downloads the cover of an album, and keeps it for the next time.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use crate::{
    backend::{
        album_lookup::{ErrorType, LookupError, normalize},
        cover::to_cover,
    },
    ids::fnv1a,
    message::raw,
    msg,
    paths::write_atomically,
};

/// A cover that is missing today might be added later.
const FORGET_NOT_FOUND_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// An online source of album covers.
pub trait CoverCatalog {
    /// The image as it was downloaded, or `None` if there is none for this album.
    fn find_cover(&self, artist: &str, album: &str) -> Result<Option<Vec<u8>>, ErrorType>;
}

/// The path of the downloaded image inside `cache_dir`. Blocking. With `retry`, an album that
/// had no cover a short while ago is searched again.
pub fn find_cover_cached(
    catalog: &dyn CoverCatalog,
    cache_dir: &Path,
    artist: &str,
    album: &str,
    retry: bool,
) -> Result<PathBuf, LookupError> {
    if !cache_dir.is_absolute() {
        let message = msg!("backend.reason.needsCompletePath", path = cache_dir);
        return Err(LookupError::Catalog(message));
    }
    // Several artists in one tag are separated by a zero byte
    let artist = artist.split('\0').next().unwrap_or_default();
    let key = fnv1a(&format!("{}\0{}", normalize(artist), normalize(album)));
    let path_for = |extension: &str| cache_dir.join(format!("{key:016x}.{extension}"));
    let not_found = || LookupError::NoMatch(msg!("backend.reason.noCover", album = album));

    let cached = ["jpg", "png"].map(path_for);
    if let Some(path) = cached.into_iter().find(|p| p.is_file()) {
        return Ok(path);
    }
    let marker = path_for("none");
    let is_recent = fs::metadata(&marker)
        .and_then(|m| m.modified())
        .is_ok_and(|time| time.elapsed().is_ok_and(|age| age < FORGET_NOT_FOUND_AFTER));
    if is_recent && !retry {
        return Err(not_found());
    }

    let save = |path: &Path, data: &[u8]| {
        write_atomically(path, data).map_err(|e| {
            LookupError::Catalog(msg!(
                "backend.reason.cannotSave",
                path = path,
                reason = raw(e)
            ))
        })
    };
    let found = catalog
        .find_cover(artist, album)
        .map_err(LookupError::catalog)?;
    let Some(data) = found else {
        save(&marker, b"")?;
        return Err(not_found());
    };
    let cover = to_cover(data).map_err(LookupError::NoMatch)?;
    let is_png = cover.mime_type == "image/png";
    let path = path_for(if is_png { "png" } else { "jpg" });
    save(&path, &cover.data)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::cover::test_image;
    use std::cell::Cell;

    struct Catalog {
        answer: Result<Option<Vec<u8>>, &'static str>,
        searches: Cell<usize>,
    }

    impl CoverCatalog for Catalog {
        fn find_cover(&self, _: &str, _: &str) -> Result<Option<Vec<u8>>, ErrorType> {
            self.searches.set(self.searches.get() + 1);
            Ok(self.answer.clone()?)
        }
    }

    #[test]
    fn only_failed_downloads_are_tried_again() {
        let root = std::env::temp_dir().join(format!("varnisher-covers-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (name, answer, searches) in [
            ("found", Ok(Some(test_image(1))), 1),
            ("missing", Ok(None), 1),
            ("offline", Err("offline"), 2),
            ("broken", Ok(Some(b"<html>".to_vec())), 2),
        ] {
            let catalog = Catalog {
                answer,
                searches: Cell::new(0),
            };
            for album in ["Album", "ALBUM!"] {
                let found =
                    find_cover_cached(&catalog, &root.join(name), "Band\0Other", album, false);
                assert_eq!(found.is_ok(), name == "found");
                if let Ok(path) = found {
                    assert_eq!(fs::read(path).unwrap(), test_image(1));
                }
            }
            assert_eq!(catalog.searches.get(), searches, "{name}");
            // Asked for by the user
            if name == "missing" {
                let found = find_cover_cached(&catalog, &root.join(name), "Band", "Album", true);
                assert!(found.is_err());
                assert_eq!(catalog.searches.get(), 2);
            }
        }
        fs::remove_dir_all(&root).unwrap();
    }

    /// Needs a network connection: cargo test downloads_a_real_cover -- --ignored
    #[test]
    #[ignore]
    fn downloads_a_real_cover() {
        let catalog = crate::backend::musicbrainz::MusicBrainz;
        let artist = "King Gizzard & The Lizard Wizard";
        let cover = catalog.find_cover(artist, "Polygondwanaland").unwrap();
        assert!(to_cover(cover.expect("no cover was found")).is_ok());
        let none = catalog
            .find_cover(artist, "Not One Of Their Albums")
            .unwrap();
        assert!(none.is_none());
    }
}
