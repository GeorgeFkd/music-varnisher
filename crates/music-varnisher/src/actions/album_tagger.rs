use std::{collections::BTreeMap, fs::DirEntry, path::Path};

use crate::{
    actions::{DirAction, ResultType, RunContext, get_only_audio_files},
    backend::{
        id3_wrapper::{
            ErrorType, get_artist_from, get_id3_album_name_from, get_title_from,
            set_artist_to, set_id3_album_name_to,
        },
        track_lookup::find_album_for_track,
    },
};

pub struct AlbumTagger;
pub struct ArtistTagger;

/// Ok(Some(value)) if exactly one distinct value of the tag exists among the files,
/// Ok(None) if no file has one, Err(message) if the files disagree.
fn find_common_tag(
    files: &[DirEntry],
    get: impl Fn(&Path) -> Result<String, ErrorType>,
    label: &str,
) -> Result<Option<String>, String> {
    let mut values: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entry in files {
        if let Ok(value) = get(&entry.path()) {
            let name = entry.file_name().to_string_lossy().into_owned();
            values.entry(value).or_default().push(name);
        }
    }

    match values.len() {
        0 => Ok(None),
        1 => Ok(values.into_keys().next()),
        _ => {
            let mut msg = format!("Conflicting {label} tags, nothing changed:\n");
            for (value, files) in &values {
                msg.push_str(&format!("  {value:?}: {}\n", files.join(", ")));
            }
            Err(msg)
        }
    }
}

fn find_common_album(files: &[DirEntry]) -> Result<Option<String>, String> {
    find_common_tag(files, get_id3_album_name_from, "album")
}

fn find_common_artist(files: &[DirEntry]) -> Result<Option<String>, String> {
    find_common_tag(files, get_artist_from, "artist")
}

/// Writes the same value into every file, stopping at the first failure.
fn write_tag_to_all(
    entries: &[DirEntry],
    value: &str,
    set: impl Fn(&Path, &str) -> Result<String, ErrorType>,
) -> Result<(), ErrorType> {
    for entry in entries {
        set(&entry.path(), value)?;
    }
    Ok(())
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

fn resolve_artist(files: &[DirEntry]) -> Result<String, String> {
    find_common_artist(files)?
        .ok_or_else(|| "No artist tag found in any file, nothing changed.".to_owned())
}

fn tag_album_in(
    dir: &Path,
    lookup: impl Fn(Option<&str>, &str) -> Result<String, ErrorType>,
) -> ResultType {
    assert!(dir.is_dir());
    let entries = get_only_audio_files(dir);
    let album = resolve_album(&entries, lookup)?;
    write_tag_to_all(&entries, &album, set_id3_album_name_to)?;
    Ok(format!(
        "Tagged {} files with album {album:?}",
        entries.len()
    ))
}

fn tag_artist_in(dir: &Path) -> ResultType {
    assert!(dir.is_dir());
    let entries = get_only_audio_files(dir);
    let artist = resolve_artist(&entries)?;
    write_tag_to_all(&entries, &artist, set_artist_to)?;
    Ok(format!(
        "Tagged {} files with artist {artist:?}",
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

impl DirAction for ArtistTagger {
    fn run(_ctx: &RunContext, dir: &Path) -> ResultType {
        tag_artist_in(dir)
    }

    fn dry_run(_ctx: &RunContext, dir: &Path) -> ResultType {
        assert!(dir.is_dir());
        let entries = get_only_audio_files(dir);
        match resolve_artist(&entries) {
            Ok(artist) => {
                for entry in &entries {
                    println!("{:?} -> artist {artist:?}", entry.file_name());
                }
            }
            Err(msg) => println!("{msg}"),
        }
        Ok("Dry run done, nothing was changed.".to_owned())
    }
}

pub struct AlbumPlanResult {
    pub album: Option<String>,
    pub warning: Option<String>,
}

pub struct ArtistPlanResult {
    pub artist: Option<String>,
    pub warning: Option<String>,
}

impl AlbumTagger {
    /// Resolves album metadata for planning without mutating files on disk.
    pub fn plan_for_entries(
        entries: &[DirEntry],
        lookup: impl Fn(Option<&str>, &str) -> Result<String, ErrorType>,
    ) -> AlbumPlanResult {
        match resolve_album(entries, lookup) {
            Ok(album) => AlbumPlanResult {
                album: Some(album),
                warning: None,
            },
            Err(warning) => AlbumPlanResult {
                album: None,
                warning: Some(warning),
            },
        }
    }

    pub fn plan(dir: &Path) -> AlbumPlanResult {
        Self::plan_for_entries(&get_only_audio_files(dir), find_album_for_track)
    }
}

impl ArtistTagger {
    /// Resolves artist metadata for planning without mutating files on disk.
    pub fn plan_for_entries(entries: &[DirEntry]) -> ArtistPlanResult {
        match resolve_artist(entries) {
            Ok(artist) => ArtistPlanResult {
                artist: Some(artist),
                warning: None,
            },
            Err(warning) => ArtistPlanResult {
                artist: None,
                warning: Some(warning),
            },
        }
    }

    pub fn plan(dir: &Path) -> ArtistPlanResult {
        Self::plan_for_entries(&get_only_audio_files(dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{
        id3_wrapper::{remove_artist_from, remove_id3_album_name_from},
        track_lookup::find_album_for_track,
    };
    use std::{assert_eq, fs, path::PathBuf};

    type SetTag = fn(&Path, &str) -> Result<String, ErrorType>;
    type RemoveTag = fn(&Path) -> Result<String, ErrorType>;
    type GetTag = fn(&Path) -> Result<String, ErrorType>;

    /// Copies the real mp3s into target/<dir_name>. The i-th file gets values[i],
    /// files beyond the list (or with None) get the tag removed.
    fn copy_test_files_with_tags(
        dir_name: &str,
        values: &[Option<&str>],
        set: SetTag,
        remove: RemoveTag,
    ) -> PathBuf {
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

            match values.get(i).copied().flatten() {
                Some(value) => set(&dest, value).unwrap(),
                None => remove(&dest).unwrap(),
            };
        }
        tmp
    }

    fn copy_test_files_with_albums(dir_name: &str, albums: &[Option<&str>]) -> PathBuf {
        copy_test_files_with_tags(
            dir_name,
            albums,
            set_id3_album_name_to,
            remove_id3_album_name_from,
        )
    }

    fn copy_test_files_with_artists(dir_name: &str, artists: &[Option<&str>]) -> PathBuf {
        copy_test_files_with_tags(dir_name, artists, set_artist_to, remove_artist_from)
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

    fn run_artist_tagger_in(dir: &Path) -> ResultType {
        let ctx = RunContext {
            root_dir: dir.to_string_lossy().into_owned(),
        };
        ArtistTagger::run(&ctx, dir)
    }

    fn assert_all_files_have_tag(dir: &Path, expected: &str, get: GetTag) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let actual = get(&path).unwrap();
            assert_eq!(actual, expected, "wrong tag in {path:?}");
        }
    }

    fn assert_all_files_have_album(dir: &Path, album: &str) {
        assert_all_files_have_tag(dir, album, get_id3_album_name_from);
    }

    fn assert_all_files_have_artist(dir: &Path, artist: &str) {
        assert_all_files_have_tag(dir, artist, get_artist_from);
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
    fn one_track_with_artist_tags_everything() {
        let tmp =
            copy_test_files_with_artists("artist_tagger_one_test", &[None, Some("Test Artist")]);
        run_artist_tagger_in(&tmp).unwrap();
        assert_all_files_have_artist(&tmp, "Test Artist");
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn no_artist_anywhere_is_an_error() {
        let tmp = copy_test_files_with_artists("artist_tagger_none_test", &[]);
        assert!(run_artist_tagger_in(&tmp).is_err());
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn conflicting_artists_are_an_error() {
        let tmp = copy_test_files_with_artists(
            "artist_tagger_conflict_test",
            &[Some("Artist A"), Some("Artist B")],
        );
        assert!(run_artist_tagger_in(&tmp).is_err());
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
