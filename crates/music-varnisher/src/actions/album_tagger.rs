use std::{collections::BTreeSet, fs::DirEntry, path::Path};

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
    message::Message,
    msg,
    paths::get_only_audio_files,
};

/// The tags that all songs of an album share. Each has its own messages, as other languages
/// can't just put the name of the tag into a sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameTag {
    Album,
    Artist,
}

/// Why no single value could be chosen for a tag.
#[derive(Debug)]
pub(crate) struct Unresolved {
    message: Message,
    /// The values to choose from, empty unless the files disagree.
    pub(crate) conflicting_names: Vec<String>,
}

impl std::error::Error for Unresolved {}

impl std::fmt::Display for Unresolved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.message.fmt(f)
    }
}

impl From<Message> for Unresolved {
    fn from(message: Message) -> Self {
        Unresolved {
            message,
            conflicting_names: Vec::new(),
        }
    }
}

pub struct AlbumTagger;
pub struct ArtistTagger;

/// Ok(Some(value)) if exactly one distinct value of the tag exists among the files,
/// Ok(None) if no file has one (blank counts as missing), an error if the files disagree.
fn find_common_tag(
    files: &[DirEntry],
    get: impl Fn(&Path) -> Result<String, ErrorType>,
    tag: NameTag,
) -> Result<Option<String>, Unresolved> {
    common_value(
        files.iter().filter_map(|entry| get(&entry.path()).ok()),
        tag,
    )
}

/// The same as `find_common_tag`, for values that were already read.
pub(crate) fn common_value(
    values: impl Iterator<Item = String>,
    tag: NameTag,
) -> Result<Option<String>, Unresolved> {
    let values: BTreeSet<String> = values.filter(|value| !value.trim().is_empty()).collect();

    if values.len() > 1 {
        // A tag with multiple values has them separated with a null character
        let names: Vec<String> = values.iter().map(|v| v.replace('\0', " / ")).collect();
        return Err(Unresolved {
            message: match tag {
                NameTag::Album => msg!("backend.warning.albumConflict", names = names.join(", ")),
                NameTag::Artist => msg!("backend.warning.artistConflict", names = names.join(", ")),
            },
            conflicting_names: names,
        });
    }
    Ok(values.into_iter().next())
}

fn find_common_album_locally(files: &[DirEntry]) -> Result<Option<String>, Unresolved> {
    find_common_tag(files, get_id3_album_name_from, NameTag::Album)
}

fn find_common_artist(files: &[DirEntry]) -> Result<Option<String>, Unresolved> {
    find_common_tag(files, get_artist_from, NameTag::Artist)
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
pub fn get_track_queries(files: &[DirEntry]) -> Vec<TrackQuery> {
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
) -> Result<String, Message> {
    let tracks = get_track_queries(files);
    find_album(catalog, &tracks, files.len()).map_err(|e| {
        msg!(
            "backend.warning.albumLookupFailed",
            reason = e.into_message()
        )
    })
}

/// Without a catalog only the tags of the files are used.
fn resolve_album(
    files: &[DirEntry],
    catalog: Option<&dyn MusicCatalog>,
) -> Result<String, Unresolved> {
    match (find_common_album_locally(files)?, catalog) {
        (Some(album), _) => Ok(album),
        (None, Some(catalog)) => Ok(lookup_album_from_tracks(files, catalog)?),
        (None, None) => Err(msg!("backend.warning.noAlbumTag").into()),
    }
}

fn resolve_artist(files: &[DirEntry]) -> Result<String, Unresolved> {
    find_common_artist(files)?.ok_or_else(|| msg!("backend.warning.noArtistTag").into())
}

fn tag_album_in(dir: &Path, catalog: &dyn MusicCatalog) -> ResultType {
    assert!(dir.is_dir());
    let entries = get_only_audio_files(dir);
    let album = resolve_album(&entries, Some(catalog))?;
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
        match resolve_album(&entries, Some(&MusicBrainz)) {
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
    pub warning: Option<Message>,
    /// The different names found in the tags, if that is why none was chosen.
    pub conflicting_names: Vec<String>,
}

pub struct ArtistPlanResult {
    pub artist: Option<String>,
    pub warning: Option<Message>,
    /// The different names found in the tags, if that is why none was chosen.
    pub conflicting_names: Vec<String>,
}

impl AlbumTagger {
    /// Resolves album metadata for planning without mutating files on disk.
    /// Files without an album tag are only looked up online if a catalog is given.
    pub fn plan(entries: &[DirEntry], catalog: Option<&dyn MusicCatalog>) -> AlbumPlanResult {
        match resolve_album(entries, catalog) {
            Ok(album) => AlbumPlanResult {
                album: Some(album),
                warning: None,
                conflicting_names: Vec::new(),
            },
            Err(problem) => AlbumPlanResult {
                album: None,
                warning: Some(problem.message),
                conflicting_names: problem.conflicting_names,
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
                conflicting_names: Vec::new(),
            },
            Err(problem) => ArtistPlanResult {
                artist: None,
                warning: Some(problem.message),
                conflicting_names: problem.conflicting_names,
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
    fn plan_only_looks_up_the_album_when_given_a_catalog() {
        let tmp = copy_test_files_with_albums("album_tagger_plan_test", &[]);
        let entries = get_only_audio_files(&tmp);

        let offline = AlbumTagger::plan(&entries, None);
        assert_eq!(offline.album, None);
        assert!(offline.warning.is_some());

        let catalog = FakeCatalog(vec![polygondwanaland()]);
        let online = AlbumTagger::plan(&entries, Some(&catalog));
        assert_eq!(online.album.as_deref(), Some("Polygondwanaland"));
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn conflict_warning_lists_only_the_names() {
        let tmp = copy_test_files_with_artists(
            "artist_tagger_conflict_message_test",
            &[
                Some("Artist B"),
                Some("Artist A"),
                Some("Artist B"),
                Some(" "),
            ],
        );
        let plan = ArtistTagger::plan(&get_only_audio_files(&tmp));
        assert_eq!(
            plan.warning,
            Some(msg!(
                "backend.warning.artistConflict",
                names = "Artist A, Artist B"
            ))
        );
        assert_eq!(plan.conflicting_names, ["Artist A", "Artist B"]);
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
