use std::{collections::BTreeMap, fs::DirEntry, path::Path};

use crate::{
    actions::{DirAction, ResultType, RunContext, get_only_audio_files},
    backend::{
        id3_wrapper::{
            ErrorType, get_artist_from, get_id3_album_name_from, get_title_from,
            set_id3_album_name_to,
        },
        track_lookup::find_album_for_track,
    },
};

pub struct AlbumTagger;

/// Ok(Some(album)) if exactly one distinct album tag exists among the files,
/// Ok(None) if no file has one, Err(message) if the files disagree.
fn find_common_album(files: &[DirEntry]) -> Result<Option<String>, String> {
    let mut albums: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entry in files {
        if let Ok(album) = get_id3_album_name_from(&entry.path()) {
            let name = entry.file_name().to_string_lossy().into_owned();
            albums.entry(album).or_default().push(name);
        }
    }

    match albums.len() {
        0 => Ok(None),
        1 => Ok(albums.into_keys().next()),
        _ => {
            let mut msg = String::from("Conflicting album tags, nothing changed:\n");
            for (album, files) in &albums {
                msg.push_str(&format!("  {album:?}: {}\n", files.join(", ")));
            }
            Err(msg)
        }
    }
}

fn lookup_album_from_tracks(
    files: &[DirEntry],
    lookup: impl Fn(Option<&str>, &str) -> Result<String, ErrorType>,
) -> Result<String, String> {
    let (path, title) = files
        .iter()
        .find_map(|e| {
            let path = e.path();
            get_title_from(&path).ok().map(|title| (path, title))
        })
        .ok_or("No album tag in any file and no file has a title tag to search with")?;

    let artist = get_artist_from(&path).ok();
    lookup(artist.as_deref(), &title)
        .map_err(|e| format!("No album tag in any file and lookup failed: {e}"))
}

fn resolve_album(
    files: &[DirEntry],
    lookup: impl Fn(Option<&str>, &str) -> Result<String, ErrorType>,
) -> Result<String, String> {
    match find_common_album(files)? {
        Some(album) => Ok(album),
        None => lookup_album_from_tracks(files, lookup),
    }
}

fn tag_album_in(
    dir: &Path,
    lookup: impl Fn(Option<&str>, &str) -> Result<String, ErrorType>,
) -> ResultType {
    assert!(dir.is_dir());
    let entries = get_only_audio_files(dir);
    let album = resolve_album(&entries, lookup)?;
    for entry in &entries {
        set_id3_album_name_to(&entry.path(), &album)?;
    }
    Ok(format!(
        "Tagged {} files with album {album:?}",
        entries.len()
    ))
}

impl DirAction for AlbumTagger {
    fn run(_ctx: &RunContext, dir: &Path) -> ResultType {
        tag_album_in(dir, find_album_for_track)
    }

    fn dry_run(_ctx: &RunContext, dir: &Path) -> ResultType {
        assert!(dir.is_dir());
        let entries = get_only_audio_files(dir);
        match resolve_album(&entries, find_album_for_track) {
            Ok(album) => {
                for entry in &entries {
                    println!("{:?} -> album {album:?}", entry.file_name());
                }
            }
            Err(msg) => println!("{msg}"),
        }
        Ok("Dry run done, nothing was changed.".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{
        id3_wrapper::remove_id3_album_name_from, track_lookup::find_album_for_track,
    };
    use std::{assert_eq, fs, path::PathBuf};

    /// Copies the real mp3s into target/<dir_name>. The i-th file gets albums[i],
    /// files beyond the list (or with None) get their album tag removed.
    fn copy_test_files_with_albums(dir_name: &str, albums: &[Option<&str>]) -> PathBuf {
        let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("test_data/Polygondwanaland-MP3");
        let tmp = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(dir_name);
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        for (i, entry) in fs::read_dir(&src).unwrap().enumerate() {
            let name = entry.unwrap().file_name();
            let dest = tmp.join(&name);
            fs::copy(src.join(&name), &dest).unwrap();

            match albums.get(i).copied().flatten() {
                Some(album) => set_id3_album_name_to(&dest, album).unwrap(),
                None => remove_id3_album_name_from(&dest).unwrap(),
            };
        }
        tmp
    }

    fn no_lookup(_: Option<&str>, _: &str) -> Result<String, ErrorType> {
        Err("lookup disabled in tests".into())
    }

    fn run_album_tagger_in(
        dir: &Path,
        lookup: impl Fn(Option<&str>, &str) -> Result<String, ErrorType>,
    ) -> ResultType {
        tag_album_in(dir, lookup)
    }

    fn assert_all_files_have_album(dir: &Path, album: &str) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let actual = get_id3_album_name_from(&path).unwrap();
            assert_eq!(actual, album, "wrong album in {path:?}");
        }
    }

    #[test]
    fn one_track_with_album_tags_everything() {
        let tmp = copy_test_files_with_albums("album_tagger_one_test", &[None, Some("Test Album")]);
        run_album_tagger_in(&tmp, no_lookup).unwrap();
        assert_all_files_have_album(&tmp, "Test Album");
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn no_album_anywhere_is_an_error() {
        let tmp = copy_test_files_with_albums("album_tagger_none_test", &[]);
        assert!(run_album_tagger_in(&tmp, no_lookup).is_err());
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn conflicting_albums_are_an_error() {
        let tmp = copy_test_files_with_albums(
            "album_tagger_conflict_test",
            &[Some("Album A"), Some("Album B")],
        );
        assert!(run_album_tagger_in(&tmp, no_lookup).is_err());
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn no_album_anywhere_uses_lookup_result() {
        let tmp = copy_test_files_with_albums("album_tagger_lookup_test", &[]);
        run_album_tagger_in(&tmp, |_, _| Ok("Looked Up Album".to_owned())).unwrap();
        assert_all_files_have_album(&tmp, "Looked Up Album");
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    #[ignore = "needs network"]
    fn removed_album_is_recovered_by_online_lookup() {
        // The album tag in the original test data is known to be correct
        let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("test_data/Polygondwanaland-MP3");
        let first_file = fs::read_dir(&src).unwrap().next().unwrap().unwrap().path();
        let expected = get_id3_album_name_from(&first_file).expect("test data has no album tag");

        // Copy the files with every album tag removed
        let tmp = copy_test_files_with_albums("album_tagger_online_lookup_test", &[]);
        for entry in fs::read_dir(&tmp).unwrap() {
            assert!(get_id3_album_name_from(&entry.unwrap().path()).is_err());
        }

        // Recover it with the real lookup
        run_album_tagger_in(&tmp, find_album_for_track).unwrap();

        assert_all_files_have_album(&tmp, &expected);
        fs::remove_dir_all(&tmp).unwrap();
    }
}
