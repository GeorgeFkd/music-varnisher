//! Repairs a library, either in a copy of it or in place.
//!
//! For a copy the library is only read. In place, every file is replaced in one step and
//! nothing is ever overwritten by a rename, so stopping at any point can't damage a track.

use crate::types::{
    CheckFolderRequest, CheckLibraryRequest, CheckedFolder, ExecuteProgress, InPlaceResult,
    LibraryCheck, RepairRequest, RepairResult,
};
use music_varnisher::actions::library_repair::{Fix, FolderReport, TrackRepair, check_folder};
use music_varnisher::backend::cover::load_cover;
use music_varnisher::backend::id3_wrapper::{TagChanges, write_tag_changes};
use music_varnisher::backend::lyrics::load_lyrics;
use music_varnisher::backend::video_list::{OfficialVideo, update_video_list};
use music_varnisher::message::{Message, raw};
use music_varnisher::paths::{
    check_destination_outside_library, expand_tilde, is_folder_path, is_plain_name, resolve_path,
};
use music_varnisher::{is_audio_and_supported, msg};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::Emitter;

const PROGRESS_EVENT: &str = "repair-progress";

#[tauri::command]
pub async fn check_library(
    app: tauri::AppHandle,
    req: CheckLibraryRequest,
) -> Result<LibraryCheck, Message> {
    tauri::async_runtime::spawn_blocking(move || {
        check_library_impl(req, |progress| {
            let _ = app.emit(PROGRESS_EVENT, progress);
        })
    })
    .await
    .map_err(|e| msg!("backend.error.crashed", reason = raw(e)))?
}

/// Checks one folder again after the user decided something about it.
#[tauri::command]
pub async fn check_library_folder(req: CheckFolderRequest) -> Result<FolderReport, Message> {
    tauri::async_runtime::spawn_blocking(move || {
        if !is_folder_path(&req.folder) {
            return Err(msg!("backend.error.invalidFolder", path = req.folder));
        }
        let dir = expand_tilde(req.library_folder.trim()).join(&req.folder);
        check_folder(&dir, &req.decisions, &req.check_options()?)
            .map(|repair| repair.report)
            .map_err(|e| msg!("backend.error.cannotRead", path = &dir, reason = raw(e)))
    })
    .await
    .map_err(|e| msg!("backend.error.crashed", reason = raw(e)))?
}

#[tauri::command]
pub async fn create_repaired_copy(
    app: tauri::AppHandle,
    req: RepairRequest,
) -> Result<RepairResult, Message> {
    tauri::async_runtime::spawn_blocking(move || {
        create_repaired_copy_impl(req, |progress| {
            let _ = app.emit(PROGRESS_EVENT, progress);
        })
    })
    .await
    .map_err(|e| msg!("backend.error.crashed", reason = raw(e)))?
}

#[tauri::command]
pub async fn repair_in_place(
    app: tauri::AppHandle,
    req: RepairRequest,
) -> Result<InPlaceResult, Message> {
    tauri::async_runtime::spawn_blocking(move || {
        repair_in_place_impl(req, |progress| {
            let _ = app.emit(PROGRESS_EVENT, progress);
        })
    })
    .await
    .map_err(|e| msg!("backend.error.crashed", reason = raw(e)))?
}

struct CopyJob {
    source: PathBuf,
    /// Relative to the library or its copy
    target: PathBuf,
    tags: TagChanges,
}

impl CopyJob {
    /// The new name in the old folder
    fn renamed(&self) -> PathBuf {
        self.source
            .with_file_name(self.target.file_name().unwrap_or_default())
    }
}

/// Everything inside the library, with paths relative to it.
#[derive(Default)]
struct Contents {
    dirs: Vec<PathBuf>,
    files: Vec<PathBuf>,
    /// Symlinks and special files. Copying a link could pull in anything, or break it.
    skipped: Vec<PathBuf>,
    bytes: u64,
}

fn list_contents(root: &Path, relative: &Path, found: &mut Contents) -> Result<(), Message> {
    let dir = root.join(relative);
    let describe =
        |e: std::io::Error| msg!("backend.error.cannotRead", path = &dir, reason = raw(e));
    let mut entries = fs::read_dir(&dir)
        .and_then(|entries| entries.collect::<Result<Vec<_>, _>>())
        .map_err(describe)?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = relative.join(entry.file_name());
        let kind = entry.file_type().map_err(describe)?;
        if kind.is_dir() {
            found.dirs.push(path.clone());
            list_contents(root, &path, found)?;
        } else if kind.is_file() {
            found.bytes += entry.metadata().map_err(describe)?.len();
            found.files.push(path);
        } else {
            found.skipped.push(path);
        }
    }
    Ok(())
}

fn open_library(folder: &str) -> Result<(PathBuf, Contents), Message> {
    let library = expand_tilde(folder.trim());
    if folder.trim().is_empty() || !library.is_dir() {
        return Err(msg!("backend.error.invalidLibrary", path = folder));
    }
    let mut contents = Contents::default();
    list_contents(&library, Path::new(""), &mut contents)?;
    Ok((library, contents))
}

fn copy_name(library: &Path) -> Result<String, Message> {
    let name = library
        .file_name()
        .ok_or_else(|| msg!("backend.error.invalidLibrary", path = library))?;
    Ok(format!("{} (repaired)", name.to_string_lossy()))
}

/// Folders with songs are checked directly in the library and in "Artist/Album".
fn can_be_album(dir: &Path) -> bool {
    (1..=2).contains(&dir.components().count())
}

/// The name in the UI, with "/" on every system.
fn folder_name(dir: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> = dir.iter().map(|part| part.to_str()).collect();
    Some(parts?.join("/"))
}

/// Where the folders of a library go, with all paths relative to it.
struct Moves {
    song_folders: BTreeSet<PathBuf>,
    /// Only the folders that don't stay
    targets: HashMap<PathBuf, PathBuf>,
}

impl Moves {
    fn new(library: &Path, contents: &Contents) -> Self {
        let song_folders = contents
            .files
            .iter()
            .filter(|f| is_audio_and_supported(&library.join(f)))
            .filter_map(|f| f.parent())
            .filter(|d| can_be_album(d))
            .map(Path::to_owned)
            .collect();
        Self {
            song_folders,
            targets: HashMap::new(),
        }
    }

    /// Everything in a folder with songs moves along with it, except for other such folders.
    fn target_of(&self, path: &Path) -> PathBuf {
        let folder = path.ancestors().find(|a| self.song_folders.contains(*a));
        match folder.and_then(|f| Some((f, self.targets.get(f)?))) {
            Some((folder, target)) => match path.strip_prefix(folder) {
                Ok(rest) if !rest.as_os_str().is_empty() => target.join(rest),
                _ => target.clone(),
            },
            None => path.to_owned(),
        }
    }

    /// Two albums in one folder would mix their songs. Some systems ignore the case.
    fn check(&self) -> Result<(), Message> {
        let mut taken: HashMap<String, &Path> = HashMap::new();
        for folder in &self.song_folders {
            let target = self.target_of(folder);
            let key = target.to_string_lossy().to_lowercase();
            if let Some(other) = taken.insert(key, folder)
                && (self.targets.contains_key(folder) || self.targets.contains_key(other))
            {
                return Err(msg!(
                    "backend.error.sameFolder",
                    first = other,
                    second = folder,
                    target = &target
                ));
            }
        }
        Ok(())
    }
}

pub fn check_library_impl(
    req: CheckLibraryRequest,
    mut on_progress: impl FnMut(ExecuteProgress),
) -> Result<LibraryCheck, Message> {
    let (library, contents) = open_library(&req.library_folder)?;

    let names: Vec<String> = contents
        .dirs
        .iter()
        .filter(|d| can_be_album(d))
        .filter_map(|d| folder_name(d))
        .collect();
    let total = names.len();
    let mut folders = Vec::new();
    for (current, name) in names.into_iter().enumerate() {
        on_progress(ExecuteProgress {
            current,
            total,
            message: msg!("backend.progress.checking", name = &name),
        });
        let dir = library.join(&name);
        let decisions = req.decisions.get(&name).cloned().unwrap_or_default();
        let repair = check_folder(&dir, &decisions, &req.check_options()?)
            .map_err(|e| msg!("backend.error.cannotRead", path = &dir, reason = raw(e)))?;
        if repair.report.track_count > 0 {
            folders.push(CheckedFolder {
                name,
                report: repair.report,
            });
        }
    }
    on_progress(ExecuteProgress {
        current: total,
        total,
        message: msg!("backend.progress.checked"),
    });

    Ok(LibraryCheck {
        copy_name: copy_name(&library)?,
        total_bytes: contents.bytes,
        folders,
    })
}

struct RepairPlan {
    /// Every file of the library, including the ones without changes
    jobs: Vec<CopyJob>,
    /// Every folder that there is in the end, the outer ones first
    dirs: BTreeSet<PathBuf>,
    /// Tracks that were official videos, with paths relative to the library or its copy
    videos: Vec<OfficialVideo>,
    repaired_folders: usize,
    unrepaired_folders: Vec<String>,
}

/// Works out and validates what happens to every file. Nothing is written.
fn plan_repair(
    library: &Path,
    contents: &Contents,
    req: &RepairRequest,
) -> Result<RepairPlan, Message> {
    let mut repairs: HashMap<PathBuf, TrackRepair> = HashMap::new();
    let mut moves = Moves::new(library, contents);
    let mut repaired_folders = 0;
    let mut unrepaired_folders = Vec::new();
    for (folder, decisions) in &req.decisions {
        if !is_folder_path(folder) {
            return Err(msg!("backend.error.invalidFolder", path = folder));
        }
        // Not a link, which could lead to files outside of the library
        if !contents.dirs.iter().any(|d| d == Path::new(folder)) {
            return Err(msg!("backend.error.folderGone", folder = folder));
        }
        let repair = check_folder(&library.join(folder), decisions, &req.check_options()?)
            .map_err(|e| msg!("backend.error.cannotRead", path = folder, reason = raw(e)))?;
        let fixes = &repair.report.fixes;
        if fixes.iter().any(|f| f.enabled) {
            repaired_folders += 1;
        }
        let covers = fixes.iter().filter_map(|f| f.cover.as_ref());
        if let Some(problem) = covers.filter_map(|c| c.problem.as_ref()).next() {
            return Err(msg!(
                "backend.error.cover",
                folder = folder,
                reason = problem.clone()
            ));
        }
        let cover = match &repair.cover {
            Some(cover) => Some(Arc::new(
                load_cover(&library.join(folder), cover)
                    .map_err(|e| msg!("backend.error.cover", folder = folder, reason = e))?,
            )),
            None => None,
        };
        // Keeping the covers was a decision and not a problem
        let is_open = |f: &Fix| !f.enabled && !f.cover.as_ref().is_some_and(|c| c.is_kept);
        if fixes.iter().any(is_open) || !repair.report.unreadable.is_empty() {
            unrepaired_folders.push(folder.clone());
        }
        if let Some(target) = repair.target_folder {
            moves
                .targets
                .insert(PathBuf::from(folder), PathBuf::from(target));
        }
        for mut track in repair.tracks {
            if track.gets_cover {
                track.tags.cover = cover.clone();
            }
            if let Some(found) = &track.lyrics {
                let lyrics = load_lyrics(found).map_err(|e| {
                    msg!("backend.error.lyrics", file = &track.file_name, reason = e)
                })?;
                track.tags.lyrics = Some(lyrics);
            }
            if !is_plain_name(&track.target_name) {
                return Err(msg!(
                    "backend.error.invalidFileName",
                    file = track.target_name
                ));
            }
            repairs.insert(Path::new(folder).join(&track.file_name), track);
        }
    }
    unrepaired_folders.sort();
    moves.check()?;

    // Links are not copied, but in place they are in the way
    let mut seen_targets: HashSet<PathBuf> = contents
        .dirs
        .iter()
        .chain(&contents.skipped)
        .cloned()
        .collect();
    let mut jobs = Vec::new();
    let mut videos = Vec::new();
    for file in &contents.files {
        let repair = repairs.remove(file);
        let target = match &repair {
            Some(repair) => file.with_file_name(&repair.target_name),
            None => file.clone(),
        };
        // In place, files are renamed before their folder is moved
        if target != *file && contents.skipped.contains(&target) {
            return Err(msg!("backend.error.sameTarget", path = &target));
        }
        let target = moves.target_of(&target);
        if !seen_targets.insert(target.clone()) {
            return Err(msg!("backend.error.sameTarget", path = &target));
        }
        videos.extend(
            repair
                .as_ref()
                .map(|r| as_video(r, &target))
                .filter(OfficialVideo::lost_its_marker),
        );
        jobs.push(CopyJob {
            source: library.join(file),
            target,
            tags: repair.map(|r| r.tags).unwrap_or_default(),
        });
    }

    // Folders without files are kept as well
    let with_files: HashSet<&Path> = contents.files.iter().flat_map(|f| f.ancestors()).collect();
    let empty = contents
        .dirs
        .iter()
        .filter(|d| !with_files.contains(d.as_path()))
        .map(|d| moves.target_of(d));
    let mut dirs: BTreeSet<PathBuf> = BTreeSet::new();
    for path in jobs
        .iter()
        .map(|j| j.target.clone())
        .chain(empty.map(|d| d.join("_")))
    {
        dirs.extend(path.ancestors().skip(1).map(Path::to_owned));
    }
    dirs.remove(Path::new(""));
    // A link would even lead to somewhere else
    let not_folders: HashSet<String> = (contents.skipped.iter())
        .chain(&contents.files)
        .chain(jobs.iter().map(|j| &j.target))
        .map(|p| p.to_string_lossy().to_lowercase())
        .collect();
    if let Some(dir) = dirs
        .iter()
        .find(|d| not_folders.contains(&d.to_string_lossy().to_lowercase()))
    {
        return Err(msg!("backend.error.notAFolder", path = dir));
    }

    Ok(RepairPlan {
        jobs,
        dirs,
        videos,
        repaired_folders,
        unrepaired_folders,
    })
}

fn as_video(repair: &TrackRepair, target: &Path) -> OfficialVideo {
    let (old, new) = (&repair.old_tags, &repair.tags);
    let without_title = || {
        target
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    OfficialVideo {
        artist: new.artist.clone().or_else(|| old.artist.clone()),
        title: (new.title.clone())
            .or_else(|| old.title.clone())
            .unwrap_or_else(without_title),
        album: new.album.clone().or_else(|| old.album.clone()),
        file: target.to_owned(),
        original_file_name: repair.file_name.clone(),
        original_title: old.title.clone(),
    }
}

pub fn create_repaired_copy_impl(
    req: RepairRequest,
    mut on_progress: impl FnMut(ExecuteProgress),
) -> Result<RepairResult, Message> {
    // Pass 1: work out and validate everything. Nothing is written until all of it passes.
    let (library, contents) = open_library(&req.library_folder)?;
    let parent = expand_tilde(req.destination_folder.trim());
    if req.destination_folder.trim().is_empty() || !parent.is_dir() {
        return Err(msg!(
            "backend.error.invalidCopyFolder",
            path = req.destination_folder
        ));
    }
    let name = copy_name(&library)?;
    let copy = parent.join(&name);
    let partial = parent.join(format!("{name}.partial"));
    check_destination_outside_library(&library, &copy)?;
    for path in [&copy, &partial] {
        if path.symlink_metadata().is_ok() {
            return Err(msg!("backend.error.copyExists", path = path));
        }
    }

    let RepairPlan {
        jobs,
        dirs,
        mut videos,
        repaired_folders,
        unrepaired_folders,
    } = plan_repair(&library, &contents, &req)?;

    // Pass 2: write into a folder with another name, so an incomplete copy can't be
    // mistaken for a complete one. create_dir fails if it exists, so it is always ours.
    let library_root = resolve_path(&library)
        .map_err(|e| msg!("backend.error.cannotRead", path = &library, reason = raw(e)))?;
    let partial_root = resolve_path(&partial)
        .map_err(|e| msg!("backend.error.cannotRead", path = &partial, reason = raw(e)))?;
    assert!(
        !partial_root.starts_with(&library_root),
        "refusing to write inside the library: {partial_root:?}"
    );
    for video in &mut videos {
        video.file = copy.join(&video.file);
    }
    let official_videos = videos.len();
    let list_file = expand_tilde(req.official_videos_file.trim());
    update_video_list(&list_file, videos, &HashMap::new())?;
    fs::create_dir(&partial).map_err(|e| {
        msg!(
            "backend.error.cannotCreate",
            path = &partial,
            reason = raw(e)
        )
    })?;
    let written = write_copy(&partial, &dirs, &jobs, &mut on_progress).and_then(|()| {
        fs::rename(&partial, &copy)
            .map_err(|e| msg!("backend.error.cannotCreate", path = &copy, reason = raw(e)))
    });
    if let Err(error) = written {
        return Err(match fs::remove_dir_all(&partial) {
            Ok(()) => msg!("backend.error.copyRemoved", reason = error),
            Err(e) => msg!(
                "backend.error.copyLeft",
                reason = error,
                path = &partial,
                problem = raw(e)
            ),
        });
    }

    Ok(RepairResult {
        path: copy.to_string_lossy().into_owned(),
        repaired_folders,
        unrepaired_folders,
        copied_files: jobs.len(),
        official_videos,
        skipped_files: contents
            .skipped
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
    })
}

/// An `Err` means that nothing was changed. If it fails later, the result says so.
pub fn repair_in_place_impl(
    req: RepairRequest,
    mut on_progress: impl FnMut(ExecuteProgress),
) -> Result<InPlaceResult, Message> {
    let (library, contents) = open_library(&req.library_folder)?;
    let mut plan = plan_repair(&library, &contents, &req)?;
    for video in &mut plan.videos {
        video.file = library.join(&video.file);
    }
    let official_videos = plan.videos.len();

    let mut by_folder: BTreeMap<PathBuf, Vec<CopyJob>> = BTreeMap::new();
    for mut job in plan.jobs {
        job.target = library.join(&job.target);
        if job.source != job.target || !job.tags.is_empty() {
            let folder = job.source.parent().unwrap_or(&library).to_owned();
            by_folder.entry(folder).or_default().push(job);
        }
    }
    let total = by_folder.values().map(Vec::len).sum();

    // Before anything is renamed, as the names can't tell it afterwards
    let renamed: HashMap<PathBuf, PathBuf> = by_folder
        .values()
        .flatten()
        .filter(|j| j.source != j.target)
        .map(|j| (j.source.clone(), j.target.clone()))
        .collect();
    let list_file = expand_tilde(req.official_videos_file.trim());
    update_video_list(&list_file, plan.videos, &renamed)
        .map_err(|e| msg!("backend.error.nothingChanged", reason = e))?;

    let mut result = InPlaceResult {
        path: library.to_string_lossy().into_owned(),
        repaired_folders: plan.repaired_folders,
        unrepaired_folders: plan.unrepaired_folders,
        changed_files: 0,
        official_videos,
        error: None,
    };
    for (done, (folder, jobs)) in by_folder.iter().enumerate() {
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        on_progress(ExecuteProgress {
            current: result.changed_files,
            total,
            message: msg!("backend.progress.repairing", name = name.as_ref()),
        });
        if let Err(e) = repair_folder_in_place(folder, jobs) {
            result.repaired_folders = done;
            result.error = Some(msg!(
                "backend.error.stoppedAt",
                folder = name.as_ref(),
                reason = e
            ));
            return Ok(result);
        }
        result.changed_files += jobs.len();
    }
    if let Err(e) = move_folders(&library, &contents, &plan.dirs, &by_folder) {
        result.error = Some(msg!("backend.error.movingFailed", reason = e));
        return Ok(result);
    }
    on_progress(ExecuteProgress {
        current: total,
        total,
        message: msg!("backend.progress.repaired"),
    });
    Ok(result)
}

fn repair_folder_in_place(folder: &Path, jobs: &[CopyJob]) -> Result<(), Message> {
    for job in jobs.iter().filter(|j| !j.tags.is_empty()) {
        replace_with_tagged(folder, job).map_err(|e| {
            msg!(
                "backend.reason.cannotTag",
                path = &job.source,
                reason = Message::from_error(e)
            )
        })?;
    }
    let renames = jobs
        .iter()
        .map(|j| (j.source.clone(), j.renamed()))
        .filter(|(from, to)| from != to)
        .collect();
    rename_all(folder, renames)
}

/// Moves files that already have their new names. All folders at once, as one may go where
/// another one was.
fn move_folders(
    library: &Path,
    contents: &Contents,
    new_dirs: &BTreeSet<PathBuf>,
    jobs: &BTreeMap<PathBuf, Vec<CopyJob>>,
) -> Result<(), Message> {
    let moves: Vec<(PathBuf, PathBuf)> = jobs
        .values()
        .flatten()
        .map(|j| (j.renamed(), j.target.clone()))
        .filter(|(from, to)| from != to)
        .collect();
    if moves.is_empty() {
        return Ok(());
    }
    for dir in new_dirs {
        let dir = library.join(dir);
        fs::create_dir_all(&dir)
            .map_err(|e| msg!("backend.error.cannotCreate", path = &dir, reason = raw(e)))?;
    }
    rename_all(library, moves)?;
    // The inner ones first. It fails for folders that still contain something, which stay.
    for dir in contents
        .dirs
        .iter()
        .rev()
        .filter(|d| !new_dirs.contains(*d))
    {
        let _ = fs::remove_dir(library.join(dir));
    }
    Ok(())
}

/// The tags are written to a copy that then replaces the file, so there is a complete file
/// at any time.
fn replace_with_tagged(folder: &Path, job: &CopyJob) -> Result<(), Box<dyn std::error::Error>> {
    // Only ever a copy, so one that was left by a crash can be deleted
    let temp = folder.join(".music-varnisher.tmp");
    if temp.symlink_metadata().is_ok() {
        fs::remove_file(&temp)?;
    }
    let replaced = copy_file(job, &temp).and_then(|()| {
        // On the disk before the original goes away
        fs::File::open(&temp)?.sync_all()?;
        Ok(fs::rename(&temp, &job.source)?)
    });
    if replaced.is_err() {
        let _ = fs::remove_file(&temp);
    }
    replaced
}

/// Renames files in an order where no name is still in use, e.g. if tracks swap numbers.
fn rename_all(folder: &Path, mut pending: Vec<(PathBuf, PathBuf)>) -> Result<(), Message> {
    while !pending.is_empty() {
        let in_use: HashSet<PathBuf> = pending.iter().map(|(from, _)| from.clone()).collect();
        let (blocked, free): (Vec<_>, Vec<_>) =
            pending.into_iter().partition(|(_, to)| in_use.contains(to));
        let is_circle = free.is_empty();
        for (from, to) in free {
            rename_file(&from, &to)?;
        }
        pending = blocked;
        if is_circle {
            // Moving one out of the way. It stays an audio file that the user can find.
            let from = pending[0].0.clone();
            let extension = from.extension().unwrap_or_default().to_string_lossy();
            let parked = (1..)
                .map(|n| folder.join(format!("music-varnisher renaming {n}.{extension}")))
                .find(|p| p.symlink_metadata().is_err())
                .expect("there is always an unused number");
            rename_file(&from, &parked)?;
            pending[0].0 = parked;
        }
    }
    Ok(())
}

/// `fs::rename` would silently replace an existing file.
fn rename_file(from: &Path, to: &Path) -> Result<(), Message> {
    // Where case is ignored, "song.mp3" already exists when renaming it to "Song.mp3"
    let only_case_differs =
        from.to_string_lossy().to_lowercase() == to.to_string_lossy().to_lowercase();
    if to.symlink_metadata().is_ok() && !only_case_differs {
        return Err(msg!(
            "backend.reason.renameTargetExists",
            from = from,
            to = to
        ));
    }
    fs::rename(from, to).map_err(|e| {
        msg!(
            "backend.reason.cannotRename",
            from = from,
            to = to,
            reason = raw(e)
        )
    })
}

fn write_copy(
    root: &Path,
    dirs: &BTreeSet<PathBuf>,
    jobs: &[CopyJob],
    on_progress: &mut impl FnMut(ExecuteProgress),
) -> Result<(), Message> {
    for dir in dirs {
        let dir = root.join(dir);
        // Some may only differ in case, which is the same folder on some systems
        fs::create_dir_all(&dir)
            .map_err(|e| msg!("backend.error.cannotCreate", path = &dir, reason = raw(e)))?;
    }
    let total = jobs.len();
    let mut last_folder = None;
    for (current, job) in jobs.iter().enumerate() {
        let folder = job.target.parent();
        if folder != last_folder {
            last_folder = folder;
            let name = folder.unwrap_or(Path::new("")).to_string_lossy();
            on_progress(ExecuteProgress {
                current,
                total,
                message: msg!("backend.progress.copying", name = name.as_ref()),
            });
        }
        copy_file(job, &root.join(&job.target)).map_err(|e| {
            msg!(
                "backend.error.copyingFailed",
                path = &job.source,
                reason = Message::from_error(e)
            )
        })?;
    }
    on_progress(ExecuteProgress {
        current: total,
        total,
        message: msg!("backend.progress.copyCreated"),
    });
    Ok(())
}

/// Keeps the modification time, as importing sorts by it.
fn copy_file(job: &CopyJob, target: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let metadata = fs::metadata(&job.source)?;
    fs::copy(&job.source, target)?;

    let original_permissions = fs::metadata(target)?.permissions();
    let read_only = original_permissions.readonly();
    if read_only {
        let mut writable = original_permissions.clone();
        #[allow(clippy::permissions_set_readonly_false)]
        writable.set_readonly(false);
        fs::set_permissions(target, writable)?;
    }
    if !job.tags.is_empty() {
        write_tag_changes(target, &job.tags)?;
    }
    OpenOptions::new()
        .write(true)
        .open(target)?
        .set_modified(metadata.modified()?)?;
    if read_only {
        fs::set_permissions(target, original_permissions)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use music_varnisher::actions::cover_art::{CoverChoice, option_from_image};
    use music_varnisher::actions::library_repair::{FixKind, NumberSource, RepairDecisions};
    use music_varnisher::actions::name_shortener::default_noise_words;
    use music_varnisher::backend::cover::{CoverRef, CoverSource, test_image, to_cover};
    use music_varnisher::backend::id3_wrapper::{read_cover_data, read_track_tags};
    use std::time::{Duration, SystemTime};

    struct TempDir(PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn add_track(dir: &Path, file: &str, artist: &str, title: &str, number: u16) {
        fs::create_dir_all(dir).unwrap();
        let path = dir.join(file);
        fs::write(&path, b"").unwrap();
        let tags = TagChanges {
            artist: Some(artist.to_owned()),
            album: Some("Album".to_owned()),
            title: Some(title.to_owned()),
            number: Some(number),
            ..Default::default()
        };
        write_tag_changes(&path, &tags).unwrap();
        let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        let file = OpenOptions::new().write(true).open(&path).unwrap();
        file.set_modified(old).unwrap();
    }

    fn create_library(test: &str) -> TempDir {
        let root = std::env::temp_dir().join(format!("varnisher-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let library = root.join("Library");
        add_track(&library.join("Fine"), "01. One.mp3", "Band", "One", 1);
        fs::write(library.join("Fine/cover.jpg"), b"cover").unwrap();
        let broken = library.join("Broken");
        add_track(&broken, "01. Band - X.mp3", "Band", "Band - X (HD)", 1);
        add_track(&broken, "02. Y.mp3", "Band", "Y", 2);
        add_track(&library.join("Conflict"), "01. P.mp3", "Ana", "P", 1);
        add_track(&library.join("Conflict"), "02. Q.mp3", "Ana", "Q", 2);
        add_track(&library.join("Conflict"), "03. R.mp3", "Bob", "R", 3);
        TempDir(root)
    }

    fn snapshot(root: &Path) -> Vec<(PathBuf, Vec<u8>, SystemTime)> {
        let mut contents = Contents::default();
        list_contents(root, Path::new(""), &mut contents).unwrap();
        contents
            .files
            .into_iter()
            .map(|f| {
                let path = root.join(&f);
                let modified = fs::metadata(&path).unwrap().modified().unwrap();
                (f, fs::read(&path).unwrap(), modified)
            })
            .collect()
    }

    fn check(library: &Path) -> LibraryCheck {
        let req = CheckLibraryRequest {
            library_folder: library.to_string_lossy().into_owned(),
            noise_words: default_noise_words(),
            uniform_names: false,
            artist_album_folders: false,
            track_volume: false,
            tag_rules: Vec::new(),
            decisions: HashMap::new(),
        };
        check_library_impl(req, |_| {}).unwrap()
    }

    fn request(root: &TempDir, folders: &[&str]) -> RepairRequest {
        RepairRequest {
            library_folder: root.0.join("Library").to_string_lossy().into_owned(),
            destination_folder: root.0.to_string_lossy().into_owned(),
            noise_words: default_noise_words(),
            uniform_names: false,
            artist_album_folders: false,
            track_volume: false,
            tag_rules: Vec::new(),
            decisions: folders
                .iter()
                .map(|f| (f.to_string(), RepairDecisions::default()))
                .collect(),
            official_videos_file: root.0.join("videos.json").to_string_lossy().into_owned(),
        }
    }

    #[test]
    fn repaired_copy_is_complete_and_leaves_the_library_alone() {
        let root = create_library("repair-copy");
        let library = root.0.join("Library");
        let before = snapshot(&library);

        let checked = check(&library);
        let problems: Vec<&str> = checked
            .folders
            .iter()
            .filter(|f| !f.report.fixes.is_empty())
            .map(|f| f.name.as_str())
            .collect();
        assert_eq!(problems, ["Broken", "Conflict"]);

        let result = create_repaired_copy_impl(request(&root, &problems), |_| {}).unwrap();
        assert_eq!(result.repaired_folders, 1);
        assert_eq!(result.unrepaired_folders, ["Conflict"]);
        assert_eq!(snapshot(&library), before, "the library was modified");

        let copy = root.0.join("Library (repaired)");
        let after = snapshot(&copy);
        assert_eq!(after.len(), before.len());
        for file in &before {
            if file.0 != Path::new("Broken/01. Band - X.mp3") {
                assert!(after.contains(file), "{:?} is not an exact copy", file.0);
            }
        }
        let repaired = copy.join("Broken/01. X.mp3");
        let tags = read_track_tags(&repaired).unwrap();
        assert_eq!(tags.title.as_deref(), Some("X"));
        assert_eq!(tags.artist.as_deref(), Some("Band"));
        assert_eq!(
            fs::metadata(&repaired).unwrap().modified().unwrap(),
            before[0].2
        );

        let again = check(&copy);
        let broken = again.folders.iter().find(|f| f.name == "Broken").unwrap();
        assert!(broken.report.fixes.is_empty());

        // A second run must not touch the first copy
        assert!(create_repaired_copy_impl(request(&root, &problems), |_| {}).is_err());
        assert_eq!(snapshot(&copy), after);
    }

    #[test]
    fn uniform_names_reach_the_copy_and_keep_earlier_decisions() {
        let root = create_library("repair-uniform-copy");
        let conflict = RepairDecisions {
            artist: Some("Ana".to_owned()),
            ..Default::default()
        };
        let mut req = request(&root, &["Fine", "Broken"]);
        req.uniform_names = true;
        req.decisions.insert("Conflict".to_owned(), conflict);

        let checked = check_library_impl(
            CheckLibraryRequest {
                library_folder: req.library_folder.clone(),
                noise_words: req.noise_words.clone(),
                uniform_names: true,
                artist_album_folders: false,
                track_volume: false,
                tag_rules: Vec::new(),
                decisions: req.decisions.clone(),
            },
            |_| {},
        )
        .unwrap();
        for folder in &checked.folders {
            assert!(!folder.report.fixes.is_empty(), "{}", folder.name);
            assert!(folder.report.fixes.iter().all(|f| f.enabled));
        }

        create_repaired_copy_impl(req, |_| {}).unwrap();
        let files: Vec<PathBuf> = snapshot(&root.0.join("Library (repaired)"))
            .into_iter()
            .map(|(file, _, _)| file)
            .collect();
        let expected = [
            "Broken/T001-X.mp3",
            "Broken/T002-Y.mp3",
            "Conflict/T001-P.mp3",
            "Conflict/T002-Q.mp3",
            "Conflict/T003-R.mp3",
            "Fine/T001-One.mp3",
            "Fine/cover.jpg",
        ];
        assert_eq!(files, expected.map(PathBuf::from));
    }

    #[test]
    fn measured_volume_reaches_the_copy_and_the_library() {
        use music_varnisher::backend::loudness::{MeasuredFile, MeasuredGain, ReplayGain};
        let root = create_library("repair-volume");
        let library = root.0.join("Library");
        let folder = library.join("Broken");
        let files = ["01. Band - X.mp3", "02. Y.mp3"];
        let measure = || MeasuredGain {
            gain: ReplayGain {
                gain_hundredths: -652,
                peak_millionths: 988_312,
            },
            files: files
                .map(|f| MeasuredFile::read(&folder, f).unwrap())
                .into(),
            tracks: vec![],
        };
        let mut req = request(&root, &["Broken"]);
        req.decisions.get_mut("Broken").unwrap().measured_gain = Some(measure());
        let gains = |folder: &Path| -> Vec<Option<i32>> {
            let mut names: Vec<_> = fs::read_dir(folder)
                .unwrap()
                .map(|e| e.unwrap().path())
                .collect();
            names.sort();
            names
                .iter()
                .map(|f| read_track_tags(f).unwrap().album_gain)
                .collect()
        };
        let before = snapshot(&library);

        create_repaired_copy_impl(req.clone(), |_| {}).unwrap();
        assert_eq!(snapshot(&library), before, "the library was modified");
        assert_eq!(
            gains(&root.0.join("Library (repaired)/Broken")),
            [Some(-652); 2]
        );

        let result = repair_in_place_impl(req.clone(), |_| {}).unwrap();
        assert_eq!((result.error, result.changed_files), (None, 2));
        assert_eq!(gains(&folder), [Some(-652); 2]);
        // The files have changed, but they don't need a measurement any more
        let again = check_folder(&folder, &req.decisions["Broken"], &Default::default()).unwrap();
        assert!(!again.report.needs_volume && again.report.volume_problem.is_none());
        assert!(again.report.fixes.iter().all(|f| f.kind != FixKind::Volume));
    }

    #[test]
    fn found_lyrics_reach_the_copy_and_the_library() {
        use music_varnisher::backend::lyrics::{LyricsState, describe_lyrics_file};
        let root = create_library("repair-lyrics");
        let library = root.0.join("Library");
        let file = "01. One.mp3";
        let cached = root.0.join("found.lrc");
        fs::write(&cached, "[00:02.00]Words").unwrap();
        let mut req = request(&root, &["Fine"]);
        let decisions = req.decisions.get_mut("Fine").unwrap();
        let found = describe_lyrics_file(&cached).unwrap();
        decisions.online_lyrics.insert(file.to_owned(), found);
        let state = |library: &Path| {
            let tags = read_track_tags(&library.join("Fine").join(file)).unwrap();
            (tags.title.unwrap(), tags.lyrics)
        };
        let before = snapshot(&library);

        fs::write(&cached, "[00:02.00]Changed").unwrap();
        assert!(create_repaired_copy_impl(req.clone(), |_| {}).is_err());
        assert!(repair_in_place_impl(req.clone(), |_| {}).is_err());
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 2, "no copy");

        fs::write(&cached, "[00:02.00]Words").unwrap();
        create_repaired_copy_impl(req.clone(), |_| {}).unwrap();
        assert_eq!(snapshot(&library), before, "the library was modified");
        let expected = ("One".to_owned(), LyricsState::Timed);
        assert_eq!(state(&root.0.join("Library (repaired)")), expected);

        let result = repair_in_place_impl(req.clone(), |_| {}).unwrap();
        assert_eq!((result.error, result.changed_files), (None, 1));
        assert_eq!(state(&library), expected);
        let again = check_folder(
            &library.join("Fine"),
            &req.decisions["Fine"],
            &Default::default(),
        );
        let report = again.unwrap().report;
        assert!(report.fixes.is_empty() && report.lyrics_queries.is_empty());
    }

    #[test]
    fn failed_copy_leaves_nothing_behind() {
        let root = create_library("repair-failure");
        let library = root.0.join("Library");
        // Removing a file once copying started makes it fail in the middle
        let result = create_repaired_copy_impl(request(&root, &["Broken"]), |progress| {
            if progress.current > 0 {
                let _ = fs::remove_file(library.join("Fine/cover.jpg"));
            }
        });
        assert!(result.is_err());
        let left: Vec<_> = fs::read_dir(&root.0)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, ["Library"]);
    }

    #[test]
    fn copy_inside_the_library_is_refused() {
        let root = create_library("repair-inside");
        let mut req = request(&root, &[]);
        req.destination_folder = req.library_folder.clone();
        assert!(create_repaired_copy_impl(req, |_| {}).is_err());
        assert!(!root.0.join("Library/Library (repaired).partial").exists());
    }

    fn files_in(dir: &Path) -> Vec<String> {
        snapshot(dir)
            .into_iter()
            .map(|(file, _, _)| file.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn in_place_only_touches_files_that_change() {
        let root = create_library("in-place");
        let library = root.0.join("Library");
        let before = snapshot(&library);
        let req = request(&root, &["Broken", "Conflict"]);
        let result = repair_in_place_impl(req, |_| {}).unwrap();
        assert_eq!(result.error, None);
        assert_eq!(result.changed_files, 1);
        assert_eq!(result.repaired_folders, 1);
        assert_eq!(result.unrepaired_folders, ["Conflict"]);

        let after = snapshot(&library);
        assert_eq!(after.len(), before.len(), "no file was added or lost");
        for file in &before {
            if file.0 != Path::new("Broken/01. Band - X.mp3") {
                assert!(after.contains(file), "{:?} was changed", file.0);
            }
        }
        let repaired = library.join("Broken/01. X.mp3");
        let tags = read_track_tags(&repaired).unwrap();
        assert_eq!(tags.title.as_deref(), Some("X"));
        assert_eq!(tags.artist.as_deref(), Some("Band"));
        let modified = fs::metadata(&repaired).unwrap().modified().unwrap();
        assert_eq!(modified, before[0].2);
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1, "no copy");
    }

    #[test]
    fn tracks_can_swap_names_in_place() {
        let root = TempDir(
            std::env::temp_dir().join(format!("varnisher-in-place-swap-{}", std::process::id())),
        );
        let _ = fs::remove_dir_all(&root.0);
        let dir = root.0.join("Library/Swap");
        // The numbers in the tags are right: 1 → 2 → 3 → 1
        for (file, number) in [(1, 2), (2, 3), (3, 1)] {
            let name = format!("T00{file}-Song.mp3");
            add_track(&dir, &name, "Band", &format!("Was {file}"), number);
        }
        let mut req = request(&root, &["Swap"]);
        req.decisions.get_mut("Swap").unwrap().numbering = Some(NumberSource::Tags);
        let result = repair_in_place_impl(req, |_| {}).unwrap();
        assert_eq!(result.error, None);
        assert_eq!(
            files_in(&dir),
            ["T001-Song.mp3", "T002-Song.mp3", "T003-Song.mp3"]
        );
        for (file, title) in [(1, "Was 3"), (2, "Was 1"), (3, "Was 2")] {
            let tags = read_track_tags(&dir.join(format!("T00{file}-Song.mp3"))).unwrap();
            assert_eq!(tags.title.as_deref(), Some(title));
            assert_eq!(tags.number, Some(file));
        }
    }

    #[test]
    fn in_place_never_overwrites_and_reports_where_it_stopped() {
        let root = create_library("in-place-stop");
        let library = root.0.join("Library");
        let mut req = request(&root, &["Broken", "Fine"]);
        req.uniform_names = true;
        // Appears after everything was validated
        let in_the_way = library.join("Fine/T001-One.mp3");
        let result = repair_in_place_impl(req, |progress| {
            if progress.message.to_string().contains("Fine") {
                fs::write(&in_the_way, b"other").unwrap();
            }
        })
        .unwrap();
        assert!(result.error.is_some());
        assert_eq!((result.repaired_folders, result.changed_files), (1, 2));
        assert_eq!(fs::read(&in_the_way).unwrap(), b"other");
        assert!(library.join("Fine/01. One.mp3").exists());
        assert!(library.join("Broken/T001-X.mp3").exists());
    }

    #[cfg(unix)]
    #[test]
    fn links_are_neither_followed_nor_replaced_in_place() {
        let root = create_library("in-place-links");
        let library = root.0.join("Library");
        let outside = root.0.join("Outside");
        add_track(&outside, "01. Band - Z.mp3", "Band", "Band - Z", 1);
        std::os::unix::fs::symlink(&outside, library.join("Link")).unwrap();
        let target = library.join("Broken/01. X.mp3");
        std::os::unix::fs::symlink(outside.join("01. Band - Z.mp3"), &target).unwrap();
        let before = snapshot(&root.0);
        for folder in ["Link", "Broken"] {
            assert!(repair_in_place_impl(request(&root, &[folder]), |_| {}).is_err());
        }
        assert_eq!(snapshot(&root.0), before);
    }

    #[test]
    fn official_videos_are_listed_with_their_current_path() {
        let root = create_library("repair-videos");
        let library = root.0.join("Library");
        let videos = library.join("Videos");
        add_track(&videos, "01. A (Official Video).mp3", "Band", "A", 1);
        add_track(&videos, "02. B.mp3", "Band", "B [Official Music Video]", 2);
        add_track(&videos, "03. C (Official Audio).mp3", "Band", "C", 3);
        let listed = || -> Vec<(String, String)> {
            let text = fs::read_to_string(root.0.join("videos.json")).unwrap();
            let list: serde_json::Value = serde_json::from_str(&text).unwrap();
            let text = |v: &serde_json::Value| v.as_str().unwrap().to_owned();
            let tracks = list["tracks"].as_array().unwrap();
            tracks
                .iter()
                .map(|t| (text(&t["title"]), text(&t["file"])))
                .collect()
        };
        let expected = |folder: &Path, names: [&str; 2]| -> Vec<(String, String)> {
            let path = |name| folder.join(name).to_string_lossy().into_owned();
            vec![
                ("A".to_owned(), path(names[0])),
                ("B".to_owned(), path(names[1])),
            ]
        };

        let copied = create_repaired_copy_impl(request(&root, &["Videos"]), |_| {}).unwrap();
        assert_eq!(copied.official_videos, 2);
        let in_copy = root.0.join("Library (repaired)/Videos");
        assert_eq!(listed(), expected(&in_copy, ["01. A.mp3", "02. B.mp3"]));

        // If the list can't be saved, the names have to stay
        let before = snapshot(&library);
        let mut req = request(&root, &["Videos"]);
        req.official_videos_file = library.to_string_lossy().into_owned();
        assert!(repair_in_place_impl(req, |_| {}).is_err());
        assert_eq!(snapshot(&library), before);

        fs::remove_file(root.0.join("videos.json")).unwrap();
        let changed = repair_in_place_impl(request(&root, &["Videos"]), |_| {}).unwrap();
        assert_eq!((changed.official_videos, changed.error), (2, None));
        assert_eq!(listed(), expected(&videos, ["01. A.mp3", "02. B.mp3"]));

        // Only renamed, so nothing is added but the paths are updated
        let mut req = request(&root, &["Videos"]);
        req.uniform_names = true;
        assert_eq!(
            repair_in_place_impl(req, |_| {}).unwrap().official_videos,
            0
        );
        assert_eq!(listed(), expected(&videos, ["T001-A.mp3", "T002-B.mp3"]));
    }

    fn set_cover(file: &Path, variant: u8) {
        let changes = TagChanges {
            cover: Some(Arc::new(to_cover(test_image(variant)).unwrap())),
            ..Default::default()
        };
        write_tag_changes(file, &changes).unwrap();
    }

    #[test]
    fn own_image_is_written_to_all_tracks_of_a_playlist() {
        let root = create_library("repair-cover");
        let library = root.0.join("Library");
        let list = library.join("Playlist");
        for (n, artist) in [(1, "Ana"), (2, "Bob"), (3, "Cem")] {
            let name = format!("0{n}. Song.mp3");
            add_track(&list, &name, artist, "Song", n);
            set_cover(&list.join(&name), n as u8);
        }
        let covers = |dir: &Path| -> Vec<Vec<u8>> {
            (1..=3)
                .map(|n| read_cover_data(&dir.join(format!("0{n}. Song.mp3"))))
                .map(|cover| cover.unwrap().unwrap())
                .collect()
        };
        let before = snapshot(&library);

        // Nothing is chosen yet
        let copied = create_repaired_copy_impl(request(&root, &["Playlist"]), |_| {}).unwrap();
        assert_eq!(copied.unrepaired_folders, ["Playlist"]);
        assert_eq!(snapshot(&root.0.join("Library (repaired)")), before);
        fs::remove_dir_all(root.0.join("Library (repaired)")).unwrap();

        let image = root.0.join("mine.png");
        fs::write(&image, test_image(9)).unwrap();
        let chosen = CoverChoice::Use(CoverRef {
            id: option_from_image(&image).unwrap().id,
            source: CoverSource::Image {
                path: image.clone(),
            },
        });
        let mut req = request(&root, &["Playlist"]);
        req.decisions.get_mut("Playlist").unwrap().cover = Some(chosen);
        let again = |req: &RepairRequest| RepairRequest {
            library_folder: req.library_folder.clone(),
            destination_folder: req.destination_folder.clone(),
            noise_words: req.noise_words.clone(),
            uniform_names: req.uniform_names,
            artist_album_folders: req.artist_album_folders,
            track_volume: req.track_volume,
            tag_rules: req.tag_rules.clone(),
            decisions: req.decisions.clone(),
            official_videos_file: req.official_videos_file.clone(),
        };

        create_repaired_copy_impl(again(&req), |_| {}).unwrap();
        assert_eq!(snapshot(&library), before, "the library was modified");
        let in_copy = root.0.join("Library (repaired)/Playlist");
        assert_eq!(covers(&in_copy), vec![test_image(9); 3]);

        // The image is gone, so nothing may be written
        fs::rename(&image, root.0.join("moved.png")).unwrap();
        assert!(repair_in_place_impl(again(&req), |_| {}).is_err());
        assert_eq!(snapshot(&library), before);

        fs::rename(root.0.join("moved.png"), &image).unwrap();
        let result = repair_in_place_impl(req, |_| {}).unwrap();
        assert_eq!((result.changed_files, result.error), (3, None));
        assert_eq!(covers(&list), vec![test_image(9); 3]);
        let checked = check(&library);
        let list = checked.folders.iter().find(|f| f.name == "Playlist");
        assert!(list.unwrap().report.fixes.is_empty());
    }

    fn paths(root: &Path) -> Vec<String> {
        let files = snapshot(root).into_iter();
        files.map(|(f, _, _)| folder_name(&f).unwrap()).collect()
    }

    fn sorted_request(root: &TempDir, folders: &[&str]) -> RepairRequest {
        RepairRequest {
            artist_album_folders: true,
            ..request(root, folders)
        }
    }

    /// Folders that trade places, loose songs next to an album, and a folder of images.
    fn create_mixed_library(test: &str) -> TempDir {
        let root = create_library(test);
        let library = root.0.join("Library");
        fs::remove_dir_all(library.join("Broken")).unwrap();
        fs::create_dir_all(library.join("Fine/Scans/Empty")).unwrap();
        fs::write(library.join("Fine/Scans/1.jpg"), b"scan").unwrap();
        // This one is in the place of "Fine", and belongs to where nothing is yet
        add_track(&library.join("Band/Album"), "01. One.mp3", "Cem", "One", 1);
        add_track(&library.join("Band"), "01. Loose.mp3", "Dee", "Loose", 1);
        root
    }

    const SORTED: [&str; 7] = [
        "Band/Album/01. One.mp3",
        "Band/Album/Scans/1.jpg",
        "Band/Album/cover.jpg",
        "Cem/Album/01. One.mp3",
        "Conflict/01. P.mp3",
        "Conflict/02. Q.mp3",
        "Conflict/03. R.mp3",
    ];

    #[test]
    fn albums_are_sorted_into_artist_folders() {
        let root = create_mixed_library("sort-folders");
        let library = root.0.join("Library");
        let folders = ["Fine", "Band/Album", "Band", "Conflict"];
        let mut expected = SORTED.map(str::to_owned).to_vec();
        expected.push("Dee/Album/01. Loose.mp3".to_owned());

        let before = snapshot(&library);
        create_repaired_copy_impl(sorted_request(&root, &folders), |_| {}).unwrap();
        assert_eq!(snapshot(&library), before, "the library was modified");
        let copy = root.0.join("Library (repaired)");
        assert_eq!(paths(&copy), expected);
        assert!(!copy.join("Fine").exists());
        assert!(copy.join("Band/Album/Scans/Empty").is_dir());

        let result = repair_in_place_impl(sorted_request(&root, &folders), |_| {}).unwrap();
        assert_eq!(result.error, None);
        assert_eq!(snapshot(&library), snapshot(&copy));
        assert!(!library.join("Fine").exists());
        assert!(library.join("Band/Album/Scans/Empty").is_dir());
        let artist = |file: &str| read_track_tags(&library.join(file)).unwrap().artist;
        assert_eq!(artist("Band/Album/01. One.mp3").as_deref(), Some("Band"));
        assert_eq!(artist("Cem/Album/01. One.mp3").as_deref(), Some("Cem"));

        // The sorted library can be checked again, and is fine except for the open choice
        let req = CheckLibraryRequest {
            library_folder: library.to_string_lossy().into_owned(),
            noise_words: default_noise_words(),
            uniform_names: false,
            artist_album_folders: true,
            track_volume: false,
            tag_rules: Vec::new(),
            decisions: HashMap::new(),
        };
        let checked = check_library_impl(req, |_| {}).unwrap();
        let state = |f: &CheckedFolder| (f.name.clone(), f.report.fixes.is_empty());
        let state: Vec<_> = checked.folders.iter().map(state).collect();
        let expected = [
            ("Band/Album", true),
            ("Cem/Album", true),
            ("Conflict", false),
            ("Dee/Album", true),
        ];
        assert_eq!(state, expected.map(|(name, fine)| (name.to_owned(), fine)));
    }

    #[test]
    fn folders_that_are_left_out_stay_where_they_are() {
        let root = create_mixed_library("sort-some");
        let library = root.0.join("Library");
        let mut req = sorted_request(&root, &["Band", "Fine"]);
        let fine = req.decisions.get_mut("Fine").unwrap();
        fine.skipped.push(FixKind::Folder);
        assert_eq!(repair_in_place_impl(req, |_| {}).unwrap().error, None);
        let files = paths(&library);
        for file in [
            "Band/Album/01. One.mp3",
            "Dee/Album/01. Loose.mp3",
            "Fine/01. One.mp3",
        ] {
            assert!(files.contains(&file.to_owned()), "{file} in {files:?}");
        }
    }

    #[test]
    fn two_albums_never_end_up_in_one_folder() {
        let root = create_mixed_library("sort-same");
        let before = snapshot(&root.0);
        // "Band/Album" is not moved away, so "Fine" can't take its place
        for in_place in [true, false] {
            let req = sorted_request(&root, &["Fine"]);
            let error = match in_place {
                true => repair_in_place_impl(req, |_| {}).unwrap_err(),
                false => create_repaired_copy_impl(req, |_| {}).unwrap_err(),
            };
            assert!(error.to_string().contains("sameFolder"), "{error}");
        }
        assert_eq!(snapshot(&root.0), before);
    }

    #[cfg(unix)]
    #[test]
    fn folders_are_not_moved_through_links_or_files() {
        let root = create_library("sort-links");
        let library = root.0.join("Library");
        let outside = root.0.join("Outside");
        fs::create_dir(&outside).unwrap();
        let in_the_way = library.join("Band");
        std::os::unix::fs::symlink(&outside, &in_the_way).unwrap();
        for step in ["link", "file"] {
            let error = repair_in_place_impl(sorted_request(&root, &["Fine"]), |_| {}).unwrap_err();
            assert!(error.to_string().contains("notAFolder"), "{step}: {error}");
            assert!(library.join("Fine/01. One.mp3").exists());
            fs::remove_file(&in_the_way).unwrap();
            fs::write(&in_the_way, b"file").unwrap();
        }
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    }
}
