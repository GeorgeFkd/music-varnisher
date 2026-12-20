use std::{collections::BTreeMap, fs::DirEntry, path::Path};

use crate::{
    actions::{DirAction, ResultType, RunContext},
    backend::{
        album_lookup::{MusicCatalog, TrackQuery, find_album},
        id3_wrapper::{
            ErrorType, get_artist_from, get_id3_album_name_from, get_title_from, get_track_number,
            set_artist_to, set_id3_album_name_to,
        },
        musicbrainz::MusicBrainz,
    },
    paths::get_only_audio_files,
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

fn find_common_album_locally(files: &[DirEntry]) -> Result<Option<String>, String> {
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

/// The tracks that have a title, in album order so the same folder is always searched the same way.
fn get_track_queries(files: &[DirEntry]) -> Vec<TrackQuery> {
    let mut paths: Vec<_> = files.iter().map(DirEntry::path).collect();
    paths.sort_by_cached_key(|path| {
        let number = get_track_number(path).unwrap_or(u16::MAX);
        (number, path.clone())
    });
    paths
        .iter()
        .filter_map(|path| {
            Some(TrackQuery {
                title: get_title_from(path).ok()?,
                artist: get_artist_from(path).ok(),
            })
        })
        .collect()
}

fn lookup_album_from_tracks(
    files: &[DirEntry],
    catalog: &dyn MusicCatalog,
) -> Result<String, String> {
    let tracks = get_track_queries(files);
    find_album(catalog, &tracks, files.len())
        .map_err(|e| format!("No album tag in any file and lookup failed: {e}"))
}

fn resolve_album(files: &[DirEntry], catalog: &dyn MusicCatalog) -> Result<String, String> {
    match find_common_album_locally(files)? {
        Some(album) => Ok(album),
        None => lookup_album_from_tracks(files, catalog),
    }
}

fn resolve_artist(files: &[DirEntry]) -> Result<String, String> {
    find_common_artist(files)?
        .ok_or_else(|| "No artist tag found in any file, nothing changed.".to_owned())
}

fn tag_album_in(dir: &Path, catalog: &dyn MusicCatalog) -> ResultType {
    assert!(dir.is_dir());
    let entries = get_only_audio_files(dir);
    let album = resolve_album(&entries, catalog)?;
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
        tag_album_in(dir, &MusicBrainz)
    }

    fn dry_run(_ctx: &RunContext, dir: &Path) -> ResultType {
        assert!(dir.is_dir());
        let entries = get_only_audio_files(dir);
        match resolve_album(&entries, &MusicBrainz) {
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
    pub fn plan(entries: &[DirEntry]) -> AlbumPlanResult {
        match resolve_album(entries, &MusicBrainz) {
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
}

impl ArtistTagger {
    /// Resolves artist metadata for planning without mutating files on disk.
    pub fn plan(entries: &[DirEntry]) -> ArtistPlanResult {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{
        album_lookup::AlbumAppearance,
        id3_wrapper::{remove_artist_from, remove_id3_album_name_from},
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

    struct FakeAlbum {
        title: &'static str,
        is_studio_album: bool,
        track_count: usize,
        tracks: &'static [&'static str],
    }

    /// Finds every track whose title contains the searched one, like a real fuzzy search would.
    struct FakeCatalog(Vec<FakeAlbum>);

    impl MusicCatalog for FakeCatalog {
        fn find_appearances(&self, query: &TrackQuery) -> Result<Vec<AlbumAppearance>, ErrorType> {
            let mut found = Vec::new();
            for album in &self.0 {
                for track in album.tracks {
                    if track.to_lowercase().contains(&query.title.to_lowercase()) {
                        found.push(AlbumAppearance {
                            album_id: album.title.to_owned(),
                            album_title: album.title.to_owned(),
                            track_title: (*track).to_owned(),
                            is_studio_album: album.is_studio_album,
                            track_count: Some(album.track_count),
                        });
                    }
                }
            }
            Ok(found)
        }
    }

    struct OfflineCatalog;

    impl MusicCatalog for OfflineCatalog {
        fn find_appearances(&self, _: &TrackQuery) -> Result<Vec<AlbumAppearance>, ErrorType> {
            Err("lookup disabled in tests".into())
        }
    }

    const POLYGONDWANALAND_TRACKS: &[&str] = &[
        "Crumbling Castle",
        "Polygondwanaland",
        "The Castle in the Air",
        "Deserted Dunes Welcome Weary Feet",
        "Inner Cell",
        "Loyalty",
        "Horology",
        "Tetrachromacy",
        "Searching…",
        "The Fourth Colour",
    ];

    fn polygondwanaland() -> FakeAlbum {
        FakeAlbum {
            title: "Polygondwanaland",
            is_studio_album: true,
            track_count: 10,
            tracks: POLYGONDWANALAND_TRACKS,
        }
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
        tag_album_in(&tmp, &OfflineCatalog).unwrap();
        assert_all_files_have_album(&tmp, "Test Album");
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn no_album_anywhere_is_an_error() {
        let tmp = copy_test_files_with_albums("album_tagger_none_test", &[]);
        assert!(tag_album_in(&tmp, &OfflineCatalog).is_err());
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn conflicting_albums_are_an_error() {
        let tmp = copy_test_files_with_albums(
            "album_tagger_conflict_test",
            &[Some("Album A"), Some("Album B")],
        );
        assert!(tag_album_in(&tmp, &OfflineCatalog).is_err());
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn missing_album_is_found_by_cross_referencing_tracks() {
        let tmp = copy_test_files_with_albums("album_tagger_cross_reference_test", &[]);
        // Each wrong album is a valid answer for some of the tracks on their own
        let catalog = FakeCatalog(vec![
            FakeAlbum {
                title: "Someone Else's Album",
                is_studio_album: true,
                track_count: 10,
                tracks: &["Crumbling Castle", "Loyalty"],
            },
            FakeAlbum {
                title: "K.K. Gondwanaland",
                is_studio_album: true,
                track_count: 10,
                tracks: &["K.K. Crumbling Castle", "K.K. Loyalty", "K.K. Horology"],
            },
            FakeAlbum {
                title: "Whole Album Played Live",
                is_studio_album: false,
                track_count: 10,
                tracks: POLYGONDWANALAND_TRACKS,
            },
            polygondwanaland(),
        ]);
        tag_album_in(&tmp, &catalog).unwrap();
        assert_all_files_have_album(&tmp, "Polygondwanaland");
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn album_with_only_a_few_of_the_tracks_is_not_used() {
        let tmp = copy_test_files_with_albums("album_tagger_few_matches_test", &[]);
        let catalog = FakeCatalog(vec![FakeAlbum {
            title: "Someone Else's Album",
            is_studio_album: true,
            track_count: 10,
            tracks: &["Crumbling Castle"],
        }]);
        assert!(tag_album_in(&tmp, &catalog).is_err());
        for entry in fs::read_dir(&tmp).unwrap() {
            assert!(get_id3_album_name_from(&entry.unwrap().path()).is_err());
        }
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn equally_good_albums_are_an_error() {
        let tmp = copy_test_files_with_albums("album_tagger_ambiguous_test", &[]);
        let same_tracks = FakeAlbum {
            title: "Another Album",
            ..polygondwanaland()
        };
        let catalog = FakeCatalog(vec![polygondwanaland(), same_tracks]);
        assert!(tag_album_in(&tmp, &catalog).is_err());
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
        tag_album_in(&tmp, &MusicBrainz).unwrap();

        assert_all_files_have_album(&tmp, &expected);
        fs::remove_dir_all(&tmp).unwrap();
    }
}
