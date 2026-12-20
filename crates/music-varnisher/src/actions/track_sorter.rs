use std::{
    format,
    fs::{self, DirEntry},
    path::Path,
};

use std::path::PathBuf;

use crate::{
    actions::{DirAction, ResultType, RunContext},
    backend::id3_wrapper::{TrackNumber, get_track_number, set_track_number_to},
    paths::get_only_audio_files,
};
use std::time::SystemTime;

pub struct TrackSorter;

pub type Renames = Vec<(String, String)>;

pub fn numbered_name(track_number: usize, old_name: &str) -> String {
    format!("T{:03}-{old_name}", track_number)
}

pub fn rename_files_by_mtimes_asc(files: &mut [DirEntry]) -> Renames {
    files.sort_by_cached_key(|e| {
        e.metadata()
            .and_then(|m| m.modified())
            .expect("something did not have an mtime")
    });

    let mut renames_to_apply: Vec<(String, String)> = Vec::new();
    for (i, entry) in files.iter().enumerate() {
        let path = entry.path();
        let old_name = path.file_name().unwrap().to_str().unwrap();
        let new_name = numbered_name(i + 1, old_name);
        renames_to_apply.push((old_name.to_owned(), new_name));
    }
    renames_to_apply
}

fn apply_renames_to_files(dir: &Path, renames: &Renames) -> ResultType {
    for (old, new) in renames {
        fs::rename(dir.join(old), dir.join(new))?;
    }
    Ok("Done!".to_owned())
}

fn apply_track_numbers_to_files(files: &[DirEntry]) -> ResultType {
    for (i, entry) in files.iter().enumerate() {
        set_track_number_to(&entry.path(), TrackNumber::try_from(i + 1)?)?;
    }
    Ok("Done!".to_owned())
}

impl DirAction for TrackSorter {
    fn run(_ctx: &RunContext, dir: &Path) -> ResultType {
        assert!(dir.is_dir());
        //In the beginning it will be implemented with file mtimes(for my workflow that works), later we might use an open
        //service that lists the tracks in order.
        let mut entries = get_only_audio_files(dir);
        let renames_to_apply = rename_files_by_mtimes_asc(&mut entries);
        println!("Renames to apply are: {:?}", renames_to_apply);
        apply_track_numbers_to_files(&entries)?;
        apply_renames_to_files(dir, &renames_to_apply)?;
        Ok("Done!".to_owned())
    }

    fn dry_run(_ctx: &RunContext, dir: &Path) -> ResultType {
        assert!(dir.is_dir());
        let mut entries = get_only_audio_files(dir);
        let renames_to_apply = rename_files_by_mtimes_asc(&mut entries);
        for (i, ((old, new), entry)) in renames_to_apply.iter().zip(&entries).enumerate() {
            let current_track = get_track_number(&entry.path()).ok();
            println!(
                "{old} -> {new} , track tag: {} -> {}",
                current_track.map_or("none".to_owned(), |t| t.to_string()),
                i + 1
            );
        }
        Ok("Dry run done, nothing was changed.".to_owned())
    }
}

pub struct TrackSortPlanItem {
    pub entry: PathBuf,
    pub track_number: u32,
    pub planned_file_name: String,
}

impl TrackSorter {
    fn sort_by_mtime_indexes(entries: &[DirEntry]) -> Vec<usize> {
        let mut order: Vec<usize> = (0..entries.len()).collect();
        order.sort_by_cached_key(|&idx| {
            entries[idx]
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH)
        });
        order
    }

    //It intentionally ignores entries of the form: 10. Track, 1. Track,
    //We want to see if they are sorted alphabetically so that non
    //mp3-id3 aware apps can still show them in order.
    fn sort_by_name_indexes(entries: &[DirEntry]) -> Vec<usize> {
        let mut order: Vec<usize> = (0..entries.len()).collect();
        order.sort_by_cached_key(|&idx| entries[idx].file_name());
        order
    }

    /// The numbers in the tags, with the index of their track. `None` if one is missing or if
    /// some are the same, e.g. with two CDs in a folder, as they don't give an order then.
    fn sort_by_tags(entries: &[DirEntry]) -> Option<Vec<(TrackNumber, usize)>> {
        let mut numbers = Vec::new();
        for (idx, entry) in entries.iter().enumerate() {
            let number = get_track_number(&entry.path()).ok().filter(|n| *n > 0)?;
            numbers.push((number, idx));
        }
        numbers.sort();
        let are_unique = numbers.windows(2).all(|pair| pair[0].0 != pair[1].0);
        are_unique.then_some(numbers)
    }

    /// Computes track numbers and `T{:03}-<name>` filenames without renaming or modifying ID3
    /// tags on disk. Without usable numbers in the tags, the tracks are numbered by mtime.
    pub fn plan(entries: &[DirEntry]) -> Vec<TrackSortPlanItem> {
        let order: Vec<(u32, usize)> = match Self::sort_by_tags(entries) {
            Some(numbers) => numbers
                .into_iter()
                .map(|(n, idx)| (n.into(), idx))
                .collect(),
            None => (1..).zip(Self::sort_by_mtime_indexes(entries)).collect(),
        };

        order
            .into_iter()
            .map(|(track_number, idx)| {
                let entry = &entries[idx];
                let source_name = entry.file_name().to_string_lossy().into_owned();
                let planned_name = numbered_name(track_number as usize, &source_name);
                TrackSortPlanItem {
                    entry: entry.path(),
                    track_number,
                    planned_file_name: planned_name,
                }
            })
            .collect()
    }

    pub fn check(entries: &[DirEntry]) -> Result<String, String> {
        let mtime_order = Self::sort_by_mtime_indexes(entries);
        let name_order = Self::sort_by_name_indexes(entries);
        match mtime_order == name_order {
            false => Err("Not already sorted.".to_owned()),
            true => Ok("Sorted already.".to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        assert_eq,
        fs::File,
        path::PathBuf,
        thread,
        time::{Duration, SystemTime},
    };

    fn track_number_from_test_data(name: &str) -> TrackNumber {
        name.split('.').next().unwrap().parse().unwrap()
    }

    fn list_file_names_sorted(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// Copies the real mp3s into a temp dir and shifts every track number by one
    /// (1->2, ..., last->1), so tag order differs from filename and mtime order.
    /// Returns the temp dir and the jumbled track number for each name.
    fn copy_test_files_with_jumbled_id3_tracks(names: &[String]) -> (PathBuf, Vec<TrackNumber>) {
        let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("test_data/Polygondwanaland-MP3");
        let tmp = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/track_sorter_id3_test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let total = names.len() as TrackNumber;
        let mut jumbled_tracks = Vec::new();
        for name in names {
            let dest = tmp.join(name);
            fs::copy(src.join(name), &dest).unwrap();

            let original = get_track_number(&dest).expect("test file has no track tag");
            let jumbled = original % total + 1;
            set_track_number_to(&dest, jumbled).unwrap();
            jumbled_tracks.push(jumbled);
        }
        (tmp, jumbled_tracks)
    }

    fn sorted_test_track_names() -> Vec<String> {
        let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("test_data/Polygondwanaland-MP3");
        // Original names, sorted by the number before the first dot
        let mut names: Vec<String> = fs::read_dir(&src)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort_by_key(|n| track_number_from_test_data(n));
        names
    }

    fn create_empty_temp_files_with_ascending_mtimes(names: &[String], step: Duration) -> PathBuf {
        let tmp = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/track_sorter_test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        // Create the files in track order, letting the filesystem assign mtimes
        for name in names {
            File::create(tmp.join(name)).unwrap();
            thread::sleep(step);
        }
        tmp
    }

    fn cleanup_dir(dir: &PathBuf) {
        fs::remove_dir_all(dir).unwrap();
    }

    fn assert_mtimes_differ_in_fs(dir: &Path, names: &[String]) {
        // Fail early if the filesystem timestamps can't distinguish the files
        let mtimes: Vec<SystemTime> = names
            .iter()
            .map(|n| fs::metadata(dir.join(n)).unwrap().modified().unwrap())
            .collect();
        for (i, pair) in mtimes.windows(2).enumerate() {
            assert!(
                pair[0] < pair[1],
                "mtime tie or regression between {:?} and {:?}: timestamps too coarse on this filesystem",
                names[i],
                names[i + 1]
            );
        }
    }

    fn run_track_sorter_in(dir: &Path) {
        let ctx = RunContext {
            root_dir: dir.to_string_lossy().into_owned(),
        };
        TrackSorter::run(&ctx, dir).unwrap();
    }

    fn assert_prefix_matches_id3_track_tag_in_file(dir: &Path, name: &str) {
        let (prefix, _) = name.split_once('-').expect("no T prefix in name");
        let number: TrackNumber = prefix.strip_prefix('T').unwrap().parse().unwrap();
        let tag_track = get_track_number(&dir.join(name)).unwrap();
        assert_eq!(
            number, tag_track,
            "T-number differs from ID3 track in {name:?}"
        );
    }

    #[test]
    fn existing_numbers_are_used_if_they_are_complete() {
        // (numbers in the tags of a, b and c, expected plan). They were saved in the order c, a, b.
        let by_mtime = [("c", 1), ("a", 2), ("b", 3)];
        for (tags, expected) in [
            (
                [Some(2), Some(10), Some(1)],
                [("c", 1), ("a", 2), ("b", 10)],
            ),
            ([Some(2), None, Some(1)], by_mtime),
            ([Some(1), Some(2), Some(1)], by_mtime),
            ([Some(0), Some(2), Some(1)], by_mtime),
        ] {
            let name = format!("varnisher-sort-by-tags-{}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            for (idx, (name, seconds)) in [("a", 20), ("b", 30), ("c", 10)].iter().enumerate() {
                let path = dir.join(format!("{name}.mp3"));
                fs::write(&path, b"").unwrap();
                if let Some(number) = tags[idx] {
                    set_track_number_to(&path, number).unwrap();
                }
                let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
                let saved = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(*seconds);
                file.set_modified(saved).unwrap();
            }
            let plan: Vec<(String, u32)> = TrackSorter::plan(&get_only_audio_files(&dir))
                .into_iter()
                .map(|t| (t.planned_file_name, t.track_number))
                .collect();
            let expected = expected.map(|(name, n)| (format!("T{n:03}-{name}.mp3"), n));
            assert_eq!(plan, expected, "{tags:?}");
            fs::remove_dir_all(&dir).unwrap();
        }
    }

    #[test]
    fn renames_follow_mtime_order() {
        let sorted_tracks = sorted_test_track_names();
        //Linux is ok with 1ms
        const MTIME_STEP: Duration = Duration::from_millis(1);
        let tmp = create_empty_temp_files_with_ascending_mtimes(&sorted_tracks, MTIME_STEP);

        assert_mtimes_differ_in_fs(&tmp, &sorted_tracks);

        run_track_sorter_in(&tmp);

        let actual = list_file_names_sorted(&tmp);

        let mut expected: Vec<String> = sorted_tracks
            .iter()
            .map(|n| numbered_name(track_number_from_test_data(n) as usize, n))
            .collect();
        expected.sort();

        assert_eq!(actual, expected);
        cleanup_dir(&tmp);
    }

    #[test]
    fn renames_follow_id3_track_num_tag_order() {
        let sorted_tracks = sorted_test_track_names();
        let (tmp, _) = copy_test_files_with_jumbled_id3_tracks(&sorted_tracks);

        run_track_sorter_in(&tmp);

        for name in list_file_names_sorted(&tmp) {
            assert_prefix_matches_id3_track_tag_in_file(&tmp, &name);
        }

        cleanup_dir(&tmp);
    }
}
