//! Checks the folders of a library, and writes the result: either copies of the folders to a
//! destination, or changes in the library itself.
//!
//! For copies the library is only read. In place, every file is replaced in one step. Nothing is
//! ever overwritten by a rename, so stopping at any point can't damage a track.

use crate::missing::{missing_list_path, record_search};
use crate::types::{
    CheckFolderRequest, CheckLibraryRequest, CheckedFolder, ExecuteProgress, LibraryCheck,
    RepairRequest, RepairResult,
};
use music_varnisher::actions::library_repair::{Fix, FolderReport, TrackRepair, check_folder};
use music_varnisher::backend::cover::load_cover;
use music_varnisher::backend::genre_lookup::MAX_GENRES;
use music_varnisher::backend::id3_wrapper::{TagChanges, write_tag_changes};
use music_varnisher::backend::lyrics::load_lyrics;
use music_varnisher::backend::missing_list::{MissingList, update_missing_list};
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
use std::sync::Mutex;
use tauri::Emitter;

/// Held while songs are written, as files have other names in between.
pub static WRITING: Mutex<()> = Mutex::new(());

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
        let dir = req.settings.library().join(&req.folder);
        check_folder(&dir, &req.decisions, &req.settings.check_options()?)
            .map(|repair| repair.report)
            .map_err(|e| msg!("backend.error.cannotRead", path = &dir, reason = raw(e)))
    })
    .await
    .map_err(|e| msg!("backend.error.crashed", reason = raw(e)))?
}

#[tauri::command]
pub async fn copy_to_destination(
    app: tauri::AppHandle,
    mut req: RepairRequest,
) -> Result<RepairResult, Message> {
    req.missing_file = missing_list_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        copy_to_destination_impl(req, |progress| {
            let _ = app.emit(PROGRESS_EVENT, progress);
        })
    })
    .await
    .map_err(|e| msg!("backend.error.crashed", reason = raw(e)))?
}

#[tauri::command]
pub async fn repair_in_place(
    app: tauri::AppHandle,
    mut req: RepairRequest,
) -> Result<RepairResult, Message> {
    req.missing_file = missing_list_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        repair_in_place_impl(req, |progress| {
            let _ = app.emit(PROGRESS_EVENT, progress);
        })
    })
    .await
    .map_err(|e| msg!("backend.error.crashed", reason = raw(e)))?
}

struct CopyJob {
    source: PathBuf,
    target: PathBuf,
    /// The checked folder that it belongs to, relative to the library
    folder: Option<PathBuf>,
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

/// Folders with songs are checked directly in the library and in "Artist/Album".
fn can_be_album(dir: &Path) -> bool {
    (1..=2).contains(&dir.components().count())
}

/// The name in the UI, with "/" on every system.
fn folder_name(dir: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> = dir.iter().map(|part| part.to_str()).collect();
    Some(parts?.join("/"))
}

/// Where the folders of a library go.
struct Moves {
    /// All folders with songs, also the ones that are not touched
    song_folders: BTreeSet<PathBuf>,
    /// Relative to the root of each folder. Only the folders that don't keep their place.
    targets: HashMap<PathBuf, PathBuf>,
    /// The library if it is changed in place, otherwise a destination
    root: PathBuf,
    /// Folders with a destination of their own
    roots: HashMap<PathBuf, PathBuf>,
}

impl Moves {
    fn new(library: &Path, contents: &Contents, root: PathBuf) -> Self {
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
            root,
            roots: HashMap::new(),
        }
    }

    /// The innermost folder with songs that contains the path, or is the path.
    fn folder_of<'a>(&self, path: &'a Path) -> Option<&'a Path> {
        path.ancestors().find(|a| self.song_folders.contains(*a))
    }

    fn root_of(&self, folder: &Path) -> &Path {
        self.roots.get(folder).unwrap_or(&self.root)
    }

    /// Everything in a folder with songs moves along with it, except for other such folders.
    fn target_of(&self, path: &Path) -> PathBuf {
        let Some(folder) = self.folder_of(path) else {
            return self.root.join(path);
        };
        let target = self.targets.get(folder).map_or(folder, PathBuf::as_path);
        let moved = self.root_of(folder).join(target);
        match path.strip_prefix(folder) {
            Ok(rest) if !rest.as_os_str().is_empty() => moved.join(rest),
            _ => moved,
        }
    }

    /// Two albums in one folder would mix their songs. Some systems ignore the case.
    fn check<'a>(&self, folders: impl Iterator<Item = &'a PathBuf>) -> Result<(), Message> {
        let mut taken: HashMap<String, &Path> = HashMap::new();
        let is_moved = |f: &Path| self.targets.contains_key(f) || self.roots.contains_key(f);
        for folder in folders {
            let target = self.target_of(folder);
            let key = target.to_string_lossy().to_lowercase();
            if let Some(other) = taken.insert(key, folder)
                && (is_moved(folder) || is_moved(other))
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
    let (library, contents) = open_library(&req.settings.library_folder)?;
    let options = req.settings.check_options()?;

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
        let repair = check_folder(&dir, &decisions, &options)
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

    Ok(LibraryCheck { folders })
}

struct RepairPlan {
    /// In place every file of the library, including the ones without changes. Otherwise the
    /// ones to copy.
    jobs: Vec<CopyJob>,
    /// Every folder that is needed for them, the outer ones first
    dirs: BTreeSet<PathBuf>,
    /// Tracks that were official videos
    videos: Vec<OfficialVideo>,
    repaired_folders: usize,
    unrepaired_folders: Vec<String>,
}

/// The genres come from the UI, so they are checked before they are written.
fn check_genres(genres: &[String]) -> Result<(), Message> {
    let is_bad = |g: &String| g.trim().is_empty() || g.len() > 100 || g.contains('\0');
    if genres.len() > MAX_GENRES || genres.iter().any(is_bad) {
        return Err(msg!(
            "backend.error.invalidGenres",
            genres = genres.join(", ")
        ));
    }
    Ok(())
}

/// Works out and validates what happens to every file. Nothing is written.
fn plan_repair(
    library: &Path,
    contents: &Contents,
    req: &RepairRequest,
) -> Result<RepairPlan, Message> {
    let in_place = req.settings.in_place;
    let options = req.settings.check_options()?;
    let root = match in_place {
        true => library.to_owned(),
        false => expand_tilde(req.destination_folder.trim()),
    };
    let mut repairs: HashMap<PathBuf, TrackRepair> = HashMap::new();
    let mut moves = Moves::new(library, contents, root);
    let mut left_out: HashSet<PathBuf> = HashSet::new();
    let mut repaired_folders = 0;
    let mut unrepaired_folders = Vec::new();
    for (folder, decisions) in &req.decisions {
        if !is_folder_path(folder) {
            return Err(msg!("backend.error.invalidFolder", path = folder));
        }
        check_genres(decisions.online_genres.as_deref().unwrap_or_default())?;
        // Not a link, which could lead to files outside of the library
        if !contents.dirs.iter().any(|d| d == Path::new(folder)) {
            return Err(msg!("backend.error.folderGone", folder = folder));
        }
        let repair = check_folder(&library.join(folder), decisions, &options)
            .map_err(|e| msg!("backend.error.cannotRead", path = folder, reason = raw(e)))?;
        if repair.report.volume_problem.is_some() {
            return Err(msg!("backend.error.songsChanged", folder = folder));
        }
        let fixes = &repair.report.fixes;
        let mut edits = decisions.tracks.values().filter(|t| !t.left_out);
        let is_edited = edits.any(|t| t.title.is_some() || t.number.is_some());
        if is_edited || fixes.iter().any(|f| f.enabled) {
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
        if !in_place {
            let own = decisions.destination.as_deref().map(str::trim);
            let own = own.filter(|d| !d.is_empty()).map(expand_tilde);
            if own.is_none() && req.destination_folder.trim().is_empty() {
                return Err(msg!("backend.error.noDestination", folder = folder));
            }
            moves
                .roots
                .extend(own.map(|own| (PathBuf::from(folder), own)));
            let files = repair.left_out.iter();
            left_out.extend(files.map(|f| Path::new(folder).join(f)));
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
    let is_chosen = |folder: &Path| {
        let name = folder_name(folder);
        name.is_some_and(|name| req.decisions.contains_key(&name))
    };
    let chosen: Vec<&PathBuf> = moves
        .song_folders
        .iter()
        .filter(|f| in_place || is_chosen(f))
        .collect();
    moves.check(chosen.iter().copied())?;
    if !in_place {
        for folder in &chosen {
            check_destination_outside_library(library, moves.root_of(folder))?;
        }
    }
    let is_included = |path: &Path| {
        in_place || (moves.folder_of(path).is_some_and(is_chosen) && !left_out.contains(path))
    };

    // Links are not copied, but in place they are in the way
    let mut seen_targets: HashSet<PathBuf> = match in_place {
        true => contents
            .dirs
            .iter()
            .chain(&contents.skipped)
            .map(|p| library.join(p))
            .collect(),
        false => HashSet::new(),
    };
    let mut jobs = Vec::new();
    let mut videos = Vec::new();
    for file in contents.files.iter().filter(|f| is_included(f)) {
        let repair = repairs.remove(file);
        let renamed = match &repair {
            Some(repair) => file.with_file_name(&repair.target_name),
            None => file.clone(),
        };
        // In place, files are renamed before their folder is moved
        if in_place && renamed != *file && contents.skipped.contains(&renamed) {
            return Err(msg!("backend.error.sameTarget", path = &renamed));
        }
        let target = moves.target_of(&renamed);
        if !in_place && target.symlink_metadata().is_ok() {
            return Err(msg!("backend.error.targetExists", path = &target));
        }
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
            folder: moves.folder_of(file).map(Path::to_owned),
            tags: repair.map(|r| r.tags).unwrap_or_default(),
        });
    }

    // Folders without files are kept as well
    let with_files: HashSet<&Path> = contents.files.iter().flat_map(|f| f.ancestors()).collect();
    let empty = contents
        .dirs
        .iter()
        .filter(|d| !with_files.contains(d.as_path()) && is_included(d))
        .map(|d| moves.target_of(d));
    let mut dirs: BTreeSet<PathBuf> = empty.collect();
    dirs.extend(
        jobs.iter()
            .filter_map(|j| j.target.parent().map(Path::to_owned)),
    );
    let outer: Vec<PathBuf> = dirs
        .iter()
        .flat_map(|d| d.ancestors().skip(1))
        .filter(|d| !in_place || (d.starts_with(library) && *d != library))
        .map(Path::to_owned)
        .collect();
    dirs.extend(outer);
    dirs.remove(library);
    check_dirs(&dirs, &jobs, library, contents, in_place)?;

    Ok(RepairPlan {
        jobs,
        dirs,
        videos,
        repaired_folders,
        unrepaired_folders,
    })
}

/// A file or a link in the place of a folder. A link would even lead to somewhere else.
fn check_dirs(
    dirs: &BTreeSet<PathBuf>,
    jobs: &[CopyJob],
    library: &Path,
    contents: &Contents,
    in_place: bool,
) -> Result<(), Message> {
    let mut not_folders: HashSet<String> = jobs
        .iter()
        .map(|j| j.target.to_string_lossy().to_lowercase())
        .collect();
    if in_place {
        let existing = contents.skipped.iter().chain(&contents.files);
        not_folders.extend(existing.map(|p| library.join(p).to_string_lossy().to_lowercase()));
    }
    let library_root = resolve_path(library)
        .map_err(|e| msg!("backend.error.cannotRead", path = library, reason = raw(e)))?;
    for dir in dirs {
        if not_folders.contains(&dir.to_string_lossy().to_lowercase())
            || (dir.symlink_metadata().is_ok() && !dir.is_dir())
        {
            return Err(msg!("backend.error.notAFolder", path = dir));
        }
        // The destination may contain links, but not to the library
        let resolved = resolve_path(dir)
            .map_err(|e| msg!("backend.error.cannotRead", path = dir, reason = raw(e)))?;
        if !in_place && resolved.starts_with(&library_root) {
            return Err(msg!(
                "backend.error.destinationInLibrary",
                destination = dir,
                library = library
            ));
        }
    }
    Ok(())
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

/// An `Err` means that nothing was copied. If it fails later, the result says so.
pub fn copy_to_destination_impl(
    mut req: RepairRequest,
    mut on_progress: impl FnMut(ExecuteProgress),
) -> Result<RepairResult, Message> {
    req.settings.in_place = false;
    let (library, contents) = open_library(&req.settings.library_folder)?;
    let plan = plan_repair(&library, &contents, &req)?;
    if plan.jobs.is_empty() {
        return Err(msg!("backend.error.nothingToCopy"));
    }
    let skipped = contents.skipped.iter().filter(|link| {
        let parent = link.parent().and_then(folder_name);
        parent.is_some_and(|p| req.decisions.contains_key(&p))
    });
    let mut result = RepairResult {
        path: req.destination_folder.trim().to_owned(),
        folders: 0,
        files: 0,
        unrepaired_folders: plan.unrepaired_folders,
        official_videos: plan.videos.len(),
        skipped_files: skipped.map(|p| p.to_string_lossy().into_owned()).collect(),
        error: None,
        list_problem: None,
    };
    let list_file = expand_tilde(req.official_videos_file.trim());
    update_video_list(&list_file, plan.videos, &HashMap::new())?;

    let total = plan.jobs.len();
    let mut last_folder = None;
    let stopped = |folder: &Path, reason: Message| {
        msg!("backend.error.stoppedAt", folder = folder, reason = reason)
    };
    for dir in &plan.dirs {
        if let Err(e) = fs::create_dir_all(dir) {
            let reason = msg!("backend.error.cannotCreate", path = dir, reason = raw(e));
            result.error = Some(stopped(dir, reason));
            return Ok(result);
        }
    }
    for job in &plan.jobs {
        let folder = job.folder.as_deref().unwrap_or(Path::new(""));
        if last_folder != Some(folder) {
            last_folder = Some(folder);
            on_progress(ExecuteProgress {
                current: result.files,
                total,
                message: msg!("backend.progress.copying", name = folder),
            });
        }
        if let Err(e) = copy_to_new_file(job) {
            result.error = Some(stopped(folder, e));
            break;
        }
        result.files += 1;
    }
    let copied = &plan.jobs[..result.files];
    result.list_problem = update_missing(&req, |list| record_copies(list, &req, &library, copied));
    if result.error.is_some() {
        return Ok(result);
    }
    result.folders = plan
        .jobs
        .iter()
        .filter_map(|j| j.folder.as_deref())
        .collect::<HashSet<_>>()
        .len();
    on_progress(ExecuteProgress {
        current: total,
        total,
        message: msg!("backend.progress.copied"),
    });
    Ok(result)
}

/// Under another name until it is complete, so that a song is either there or not.
fn copy_to_new_file(job: &CopyJob) -> Result<(), Message> {
    let temp = job.target.with_file_name(TEMP_NAME);
    let describe = |e| {
        msg!(
            "backend.error.copyingFailed",
            path = &job.source,
            reason = Message::from_error(e)
        )
    };
    let copied = remove_left_temp(&temp)
        .and_then(|()| copy_file(job, &temp))
        .map_err(describe)
        .and_then(|()| rename_file(&temp, &job.target));
    if copied.is_err() {
        let _ = fs::remove_file(&temp);
    }
    copied
}

/// An `Err` means that nothing was changed. If it fails later, the result says so.
pub fn repair_in_place_impl(
    mut req: RepairRequest,
    mut on_progress: impl FnMut(ExecuteProgress),
) -> Result<RepairResult, Message> {
    req.settings.in_place = true;
    let (library, contents) = open_library(&req.settings.library_folder)?;
    let plan = plan_repair(&library, &contents, &req)?;
    let official_videos = plan.videos.len();

    let mut by_folder: BTreeMap<PathBuf, Vec<CopyJob>> = BTreeMap::new();
    for job in plan.jobs {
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

    let mut result = RepairResult {
        path: library.to_string_lossy().into_owned(),
        folders: plan.repaired_folders,
        files: 0,
        unrepaired_folders: plan.unrepaired_folders,
        official_videos,
        skipped_files: Vec::new(),
        error: None,
        list_problem: None,
    };
    for (done, (folder, jobs)) in by_folder.iter().enumerate() {
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        on_progress(ExecuteProgress {
            current: result.files,
            total,
            message: msg!("backend.progress.repairing", name = name.as_ref()),
        });
        if let Err(e) = repair_folder_in_place(folder, jobs) {
            result.folders = done;
            result.error = Some(msg!(
                "backend.error.stoppedAt",
                folder = name.as_ref(),
                reason = e
            ));
            break;
        }
        result.files += jobs.len();
    }
    if result.error.is_none()
        && let Err(e) = move_folders(&library, &contents, &plan.dirs, &by_folder)
    {
        result.error = Some(msg!("backend.error.movingFailed", reason = e));
    }
    let is_done = result.error.is_none();
    result.list_problem = update_missing(&req, |list| {
        record_repaired(list, &req, &library, &by_folder, is_done)
    });
    if !is_done {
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
        fs::create_dir_all(dir)
            .map_err(|e| msg!("backend.error.cannotCreate", path = dir, reason = raw(e)))?;
    }
    rename_all(library, moves)?;
    // The inner ones first. It fails for folders that still contain something, which stay.
    let old_dirs = contents.dirs.iter().rev().map(|d| library.join(d));
    for dir in old_dirs.filter(|d| !new_dirs.contains(d)) {
        let _ = fs::remove_dir(dir);
    }
    Ok(())
}

pub const TEMP_NAME: &str = ".music-varnisher.tmp";

/// Only ever a copy, so one that was left by a crash can be deleted.
pub fn remove_left_temp(temp: &Path) -> Result<(), Box<dyn std::error::Error>> {
    if temp.symlink_metadata().is_ok() {
        fs::remove_file(temp)?;
    }
    Ok(())
}

/// The tags are written to a copy that then replaces the file, so there is a complete file
/// at any time.
fn replace_with_tagged(folder: &Path, job: &CopyJob) -> Result<(), Box<dyn std::error::Error>> {
    let temp = folder.join(TEMP_NAME);
    remove_left_temp(&temp)?;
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

/// Tags of a single file. As always, its modification time stays.
pub fn write_tags_in_place(file: &Path, tags: TagChanges) -> Result<(), Message> {
    let job = CopyJob {
        source: file.to_owned(),
        target: file.to_owned(),
        folder: None,
        tags,
    };
    replace_with_tagged(file.parent().unwrap_or(Path::new("")), &job).map_err(|e| {
        msg!(
            "backend.reason.cannotTag",
            path = file,
            reason = Message::from_error(e)
        )
    })
}

/// The songs are fine without the list, so a problem with it is only reported.
fn update_missing(req: &RepairRequest, update: impl FnOnce(&mut MissingList)) -> Option<Message> {
    if req.missing_file.as_os_str().is_empty() {
        return None;
    }
    update_missing_list(&req.missing_file, update).err()
}

/// Only what was copied, at its new place.
fn record_copies(list: &mut MissingList, req: &RepairRequest, library: &Path, copied: &[CopyJob]) {
    let targets: HashMap<&Path, &Path> = copied
        .iter()
        .map(|j| (j.source.as_path(), j.target.as_path()))
        .collect();
    let folders: HashSet<&Path> = copied.iter().filter_map(|j| j.target.parent()).collect();
    for path in targets.values().chain(&folders) {
        list.forget_saved(path);
    }
    for (name, search) in &req.searches {
        let source = library.join(name);
        let first = copied
            .iter()
            .find(|j| j.source.parent() == Some(&source) && is_audio_and_supported(&j.source));
        if let Some(folder) = first.and_then(|j| j.target.parent()) {
            record_search(list, search, folder, |file| {
                targets
                    .get(source.join(file).as_path())
                    .map(|t| t.to_path_buf())
            });
        }
    }
}

/// Follows the songs to where they are now, also if it stopped halfway.
fn record_repaired(
    list: &mut MissingList,
    req: &RepairRequest,
    library: &Path,
    jobs: &BTreeMap<PathBuf, Vec<CopyJob>>,
    is_done: bool,
) {
    let place_of = |job: &CopyJob| -> PathBuf {
        if is_done {
            return job.target.clone();
        }
        // Names can be swapped, then a file is there but it may be another one
        let candidates = [job.target.clone(), job.renamed(), job.source.clone()];
        let is_unchanged = job.source.exists();
        let found = candidates.into_iter().find(|p| p.exists());
        found
            .filter(|_| !is_unchanged)
            .unwrap_or_else(|| job.source.clone())
    };
    let mut renamed: HashMap<PathBuf, PathBuf> = HashMap::new();
    for job in jobs.values().flatten() {
        let place = place_of(job);
        if place == job.source {
            continue;
        }
        if let (Some(old), Some(new)) = (job.source.parent(), place.parent())
            && old != new
            && is_audio_and_supported(&place)
        {
            renamed.insert(old.to_owned(), new.to_owned());
        }
        renamed.insert(job.source.clone(), place);
    }
    list.follow(&renamed);
    let now = |path: PathBuf| renamed.get(&path).cloned().unwrap_or(path);
    for (name, search) in &req.searches {
        let source = library.join(name);
        record_search(list, search, &now(source.clone()), |file| {
            Some(now(source.join(file))).filter(|p| p.exists())
        });
    }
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
    use crate::types::{CheckSettings, FolderSearch, SearchedSong, SongOutcome};
    use music_varnisher::actions::cover_art::{CoverChoice, option_from_image};
    use music_varnisher::actions::library_repair::{
        FixKind, NumberSource, RepairDecisions, TrackEdit,
    };
    use music_varnisher::actions::name_shortener::default_noise_words;
    use music_varnisher::backend::cover::{CoverRef, CoverSource, test_image, to_cover};
    use music_varnisher::backend::id3_wrapper::{read_cover_data, read_track_tags};
    use music_varnisher::backend::missing_list::{MissingState, read_missing_list};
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

    /// Everything except for new names of files and folders
    const ACTIONS: [&str; 6] = [
        "album_tagging",
        "cover_art",
        "name_shortening",
        "lyrics_lookup",
        "genre_lookup",
        "volume_normalisation",
    ];

    fn settings(library: &Path) -> CheckSettings {
        CheckSettings {
            library_folder: library.to_string_lossy().into_owned(),
            in_place: true,
            actions: ACTIONS.map(str::to_owned).to_vec(),
            noise_words: default_noise_words(),
            tag_rules: Vec::new(),
        }
    }

    fn check_with(req: &RepairRequest) -> LibraryCheck {
        let req = CheckLibraryRequest {
            settings: req.settings.clone(),
            decisions: req.decisions.clone(),
        };
        check_library_impl(req, |_| {}).unwrap()
    }

    fn check(library: &Path) -> LibraryCheck {
        let req = CheckLibraryRequest {
            settings: settings(library),
            decisions: HashMap::new(),
        };
        check_library_impl(req, |_| {}).unwrap()
    }

    fn request(root: &TempDir, folders: &[&str]) -> RepairRequest {
        RepairRequest {
            settings: settings(&root.0.join("Library")),
            destination_folder: root.0.join("Copy").to_string_lossy().into_owned(),
            decisions: folders
                .iter()
                .map(|f| (f.to_string(), RepairDecisions::default()))
                .collect(),
            official_videos_file: root.0.join("videos.json").to_string_lossy().into_owned(),
            searches: HashMap::new(),
            missing_file: root.0.join("missing.json"),
        }
    }

    fn with_action(mut req: RepairRequest, action: &str) -> RepairRequest {
        req.settings.actions.push(action.to_owned());
        req
    }

    /// Must not fail, neither before nor while writing
    fn copy(req: RepairRequest) -> RepairResult {
        let result = copy_to_destination_impl(req, |_| {}).unwrap();
        assert_eq!(result.error, None);
        result
    }

    #[test]
    fn copies_are_complete_and_leave_the_library_alone() {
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

        let result = copy(request(&root, &["Broken", "Conflict", "Fine"]));
        assert_eq!((result.folders, result.files), (3, before.len()));
        assert_eq!(result.unrepaired_folders, ["Conflict"]);
        assert_eq!(snapshot(&library), before, "the library was modified");

        let copied = root.0.join("Copy");
        let after = snapshot(&copied);
        assert_eq!(after.len(), before.len());
        for file in &before {
            if file.0 != Path::new("Broken/01. Band - X.mp3") {
                assert!(after.contains(file), "{:?} is not an exact copy", file.0);
            }
        }
        let repaired = copied.join("Broken/01. X.mp3");
        let tags = read_track_tags(&repaired).unwrap();
        assert_eq!(tags.title.as_deref(), Some("X"));
        assert_eq!(tags.artist.as_deref(), Some("Band"));
        assert_eq!(
            fs::metadata(&repaired).unwrap().modified().unwrap(),
            before[0].2
        );

        let again = check(&copied);
        let broken = again.folders.iter().find(|f| f.name == "Broken").unwrap();
        assert!(broken.report.fixes.is_empty());

        // A second run must not touch the first copies, but other folders can be added
        for folders in [&["Broken"][..], &["Fine", "Conflict"]] {
            assert!(copy_to_destination_impl(request(&root, folders), |_| {}).is_err());
        }
        assert_eq!(snapshot(&copied), after);
        add_track(&library.join("New"), "01. N.mp3", "New", "N", 1);
        assert_eq!(copy(request(&root, &["New"])).folders, 1);
        assert_eq!(snapshot(&copied).len(), after.len() + 1);
    }

    #[test]
    fn only_the_chosen_folders_and_songs_are_copied() {
        let root = create_library("copy-some");
        let library = root.0.join("Library");
        fs::write(library.join("notes.txt"), b"loose").unwrap();
        fs::create_dir(library.join("Papers")).unwrap();
        fs::write(library.join("Papers/a.txt"), b"no songs").unwrap();
        add_track(&library.join("Conflict/Extra"), "01. E.mp3", "Eve", "E", 1);
        let own = root.0.join("Own");
        let mut req = request(&root, &["Fine", "Conflict"]);
        req.decisions.get_mut("Fine").unwrap().destination =
            Some(format!(" {} ", own.to_string_lossy()));
        let out = TrackEdit {
            left_out: true,
            ..Default::default()
        };
        let conflict = req.decisions.get_mut("Conflict").unwrap();
        conflict.tracks.insert("03. R.mp3".to_owned(), out);
        copy(req.clone());
        let copied = files_in(&root.0.join("Copy"));
        // Without Bob's song there is no conflict, and "Conflict/Extra" was not chosen
        assert_eq!(copied, ["Conflict/01. P.mp3", "Conflict/02. Q.mp3"]);
        assert_eq!(files_in(&own), ["Fine/01. One.mp3", "Fine/cover.jpg"]);

        // In place it is not changed either
        let mut req = with_action(req, "track_sorting");
        req.settings.actions.retain(|a| a != "cover_art");
        let result = repair_in_place_impl(req, |_| {}).unwrap();
        assert_eq!(result.error, None);
        let files = files_in(&library.join("Conflict"));
        assert_eq!(
            files,
            ["03. R.mp3", "Extra/01. E.mp3", "T001-P.mp3", "T002-Q.mp3"]
        );
    }

    /// Genres and the lyrics of the songs weren't found
    fn searched(mut req: RepairRequest, folder: &str, files: &[&str]) -> RepairRequest {
        let song = |file: &&str| SearchedSong {
            file: file.to_string(),
            artist: "Band".to_owned(),
            title: "Song".to_owned(),
            album: None,
            outcome: SongOutcome::Missing,
        };
        let search = FolderSearch {
            genres_missing: Some(true),
            songs: files.iter().map(song).collect(),
            ..Default::default()
        };
        req.searches.insert(folder.to_owned(), search);
        req
    }

    /// Relative to the root of the test
    fn missing_paths(root: &TempDir) -> Vec<String> {
        let list = read_missing_list(&root.0.join("missing.json")).unwrap();
        let relative = |p: &Path| p.strip_prefix(&root.0).unwrap().to_owned();
        let mut paths: Vec<String> = list
            .entries
            .iter()
            .map(|e| relative(&e.path).to_string_lossy().into_owned())
            .collect();
        paths.sort();
        paths
    }

    #[test]
    fn what_was_not_found_is_remembered_for_the_copies() {
        let root = create_library("missing-copy");
        let library = root.0.join("Library");
        let req = with_action(request(&root, &["Broken", "Fine"]), "track_sorting");
        let req = searched(req, "Broken", &["01. Band - X.mp3", "02. Y.mp3"]);
        let mut req = searched(req, "Fine", &["01. One.mp3"]);
        // Not copied, so not listed
        let left_out = TrackEdit {
            left_out: true,
            ..Default::default()
        };
        let broken = req.decisions.get_mut("Broken").unwrap();
        broken.tracks.insert("02. Y.mp3".to_owned(), left_out);
        let copied = ["Copy/Broken", "Copy/Broken/T001-X.mp3"];

        // "Fine" fails
        let result = copy_to_destination_impl(req.clone(), |progress| {
            if progress.message.to_string().contains("Fine") {
                let _ = fs::remove_file(library.join("Fine/01. One.mp3"));
            }
        })
        .unwrap();
        assert!(result.error.is_some() && result.list_problem.is_none());
        assert_eq!(missing_paths(&root), copied);

        // What was filled in belongs to files that are gone
        let list = root.0.join("missing.json");
        update_missing_list(&list, |l| l.entries[0].state = MissingState::Saved).unwrap();
        fs::remove_dir_all(root.0.join("Copy")).unwrap();
        req.decisions.remove("Fine");
        copy(req);
        assert_eq!(missing_paths(&root), copied);
        let entries = read_missing_list(&list).unwrap().entries;
        assert!(entries.iter().all(|e| e.state == MissingState::Open));
    }

    #[test]
    fn what_was_not_found_follows_songs_and_folders_in_place() {
        let root = create_library("missing-in-place");
        let files = ["01. Band - X.mp3", "02. Y.mp3"];
        let req = with_action(request(&root, &["Broken"]), "artist_album_folders");
        let req = with_action(searched(req, "Broken", &files), "track_sorting");
        let result = repair_in_place_impl(req, |_| {}).unwrap();
        assert_eq!((result.error, result.list_problem), (None, None));
        let expected = [
            "Library/Band/Album",
            "Library/Band/Album/T001-X.mp3",
            "Library/Band/Album/T002-Y.mp3",
        ];
        assert_eq!(missing_paths(&root), expected);

        // Already listed, and moved again without another search
        let mut req = request(&root, &["Band/Album"]);
        req.settings.actions.push("artist_album_folders".to_owned());
        let decisions = req.decisions.get_mut("Band/Album").unwrap();
        decisions.album = Some("Other".to_owned());
        repair_in_place_impl(req, |_| {}).unwrap();
        let expected = expected.map(|p| p.replace("Album", "Other"));
        assert_eq!(missing_paths(&root), expected);

        // A broken list is no reason to stop
        fs::write(root.0.join("missing.json"), "broken").unwrap();
        let req = searched(request(&root, &["Fine"]), "Fine", &["01. One.mp3"]);
        let result = copy(req);
        assert!(result.list_problem.is_some());
        assert_eq!(result.folders, 1);
    }

    #[test]
    fn typed_numbers_are_written_without_a_known_order() {
        let root = create_library("typed-number");
        let dir = root.0.join("Library/Loose");
        add_track(&dir, "A.mp3", "Band", "A", 0);
        add_track(&dir, "B.mp3", "Band", "B", 0);
        let mut req = with_action(request(&root, &["Loose"]), "track_sorting");
        let edit = TrackEdit {
            number: Some(5),
            ..Default::default()
        };
        let decisions = req.decisions.get_mut("Loose").unwrap();
        decisions.tracks.insert("B.mp3".to_owned(), edit);
        let result = repair_in_place_impl(req, |_| {}).unwrap();
        assert_eq!((result.folders, result.files), (1, 1));
        let number = |file: &str| read_track_tags(&dir.join(file)).unwrap().number;
        assert_eq!((number("A.mp3"), number("B.mp3")), (Some(0), Some(5)));
    }

    #[test]
    fn uniform_names_reach_the_copies_and_keep_earlier_decisions() {
        let root = create_library("repair-uniform-copy");
        let conflict = RepairDecisions {
            artist: Some("Ana".to_owned()),
            ..Default::default()
        };
        let mut req = with_action(request(&root, &["Fine", "Broken"]), "track_sorting");
        req.decisions.insert("Conflict".to_owned(), conflict);
        for folder in &check_with(&req).folders {
            assert!(!folder.report.fixes.is_empty(), "{}", folder.name);
            assert!(folder.report.fixes.iter().all(|f| f.enabled));
        }
        copy(req);
        let expected = [
            "Broken/T001-X.mp3",
            "Broken/T002-Y.mp3",
            "Conflict/T001-P.mp3",
            "Conflict/T002-Q.mp3",
            "Conflict/T003-R.mp3",
            "Fine/T001-One.mp3",
            "Fine/cover.jpg",
        ];
        assert_eq!(files_in(&root.0.join("Copy")), expected);
    }

    #[test]
    fn downloads_are_copied_in_the_order_they_were_saved() {
        let root = create_library("copy-downloads");
        let library = root.0.join("Library");
        let dir = library.join("Downloads");
        for (seconds, title) in [(3, "A"), (1, "B"), (2, "C")] {
            let name = format!("Band - {title} (Official Video).mp3");
            add_track(&dir, &name, "Band", &format!("Band - {title}"), 0);
            let file = OpenOptions::new().write(true).open(dir.join(&name));
            let time = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
            file.unwrap().set_modified(time).unwrap();
        }
        let req = with_action(request(&root, &["Downloads"]), "track_sorting");
        let result = copy(req.clone());
        assert_eq!(result.official_videos, 3);
        assert!(result.unrepaired_folders.is_empty());
        let copied = root.0.join("Copy/Downloads");
        assert_eq!(
            files_in(&copied),
            ["T001-B.mp3", "T002-C.mp3", "T003-A.mp3"]
        );
        let tags = read_track_tags(&copied.join("T001-B.mp3")).unwrap();
        assert_eq!((tags.title.as_deref(), tags.number), (Some("B"), Some(1)));

        // In place the times say nothing, so there are no numbers
        repair_in_place_impl(req, |_| {}).unwrap();
        assert_eq!(files_in(&dir), ["A.mp3", "B.mp3", "C.mp3"]);
    }

    #[test]
    fn unwanted_tags_go_and_genres_are_written() {
        use id3::{TagLike, Version, frame::Comment};
        use music_varnisher::backend::tag_rules::TagRule;
        let root = create_library("copy-unwanted");
        let source = root.0.join("Library/Fine/01. One.mp3");
        // An ID3v1 tag at the end, as downloaders leave it
        let mut bytes = b"audio".to_vec();
        bytes.extend(b"TAG");
        bytes.resize(bytes.len() + 125, 0);
        fs::write(&source, &bytes).unwrap();
        let mut tag = id3::Tag::new();
        tag.set_artist("Band");
        tag.set_album("Album");
        tag.set_track(1);
        tag.add_frame(Comment {
            lang: "eng".to_owned(),
            description: String::new(),
            text: "https://www.youtube.com/watch?v=1".to_owned(),
        });
        tag.write_to_path(&source, Version::Id3v24).unwrap();
        let before = fs::read(&source).unwrap();

        let rule = |frame: &str, pattern: &str| TagRule {
            frame: frame.to_owned(),
            pattern: pattern.to_owned(),
        };
        let mut req = request(&root, &["Fine"]);
        req.settings.tag_rules = vec![rule("COMM", "youtube"), rule("ID3v1", "")];
        let genres = vec!["jazz".to_owned(), "cool jazz".to_owned()];
        req.decisions.get_mut("Fine").unwrap().online_genres = Some(genres.clone());
        copy(req.clone());
        let copied = root.0.join("Copy/Fine/01. One.mp3");
        let tags = read_track_tags(&copied).unwrap();
        let labels: Vec<String> = tags.frames.iter().map(|(k, _)| k.label()).collect();
        assert!(!labels.iter().any(|l| l == "COMM" || l == "ID3v1"));
        assert_eq!(tags.artist.as_deref(), Some("Band"));
        assert_eq!(tags.genres, genres);
        assert!(fs::read(&copied).unwrap().ends_with(b"audio"));
        assert_eq!(fs::read(&source).unwrap(), before, "the source is changed");

        let mut bad = req.clone();
        bad.decisions.get_mut("Fine").unwrap().online_genres = Some(vec![" ".to_owned()]);
        let error = copy_to_destination_impl(bad, |_| {}).unwrap_err();
        assert_eq!(error.id, "backend.error.invalidGenres");

        req.settings.tag_rules = vec![rule("APIC", "")];
        let error = copy_to_destination_impl(req, |_| {}).unwrap_err();
        assert!(error.to_string().contains("APIC"));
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

        copy(req.clone());
        assert_eq!(snapshot(&library), before, "the library was modified");
        assert_eq!(gains(&root.0.join("Copy/Broken")), [Some(-652); 2]);

        let result = repair_in_place_impl(req.clone(), |_| {}).unwrap();
        assert_eq!((result.error, result.files), (None, 2));
        assert_eq!(gains(&folder), [Some(-652); 2]);
        // The files have changed, but they don't need a measurement any more
        let again = check_folder(&folder, &req.decisions["Broken"], &Default::default()).unwrap();
        assert!(!again.report.needs_volume && again.report.volume_problem.is_none());
        assert!(again.report.fixes.iter().all(|f| f.kind != FixKind::Volume));

        // Another change means that the measurement is outdated
        add_track(&folder, "02. Y.mp3", "Band", "Other", 2);
        let error = repair_in_place_impl(req, |_| {}).unwrap_err();
        assert_eq!(error.id, "backend.error.songsChanged");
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
        assert!(copy_to_destination_impl(req.clone(), |_| {}).is_err());
        assert!(repair_in_place_impl(req.clone(), |_| {}).is_err());
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 2, "no copy");

        fs::write(&cached, "[00:02.00]Words").unwrap();
        copy(req.clone());
        assert_eq!(snapshot(&library), before, "the library was modified");
        let expected = ("One".to_owned(), LyricsState::Timed);
        assert_eq!(state(&root.0.join("Copy")), expected);

        let result = repair_in_place_impl(req.clone(), |_| {}).unwrap();
        assert_eq!((result.error, result.files), (None, 1));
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
    fn failed_copy_leaves_only_complete_files() {
        let root = create_library("repair-failure");
        let library = root.0.join("Library");
        // Removing a file once copying started makes it fail in the middle
        let req = request(&root, &["Broken", "Fine"]);
        let result = copy_to_destination_impl(req, |progress| {
            if progress.message.to_string().contains("Fine") {
                let _ = fs::remove_file(library.join("Fine/cover.jpg"));
            }
        })
        .unwrap();
        assert!(result.error.is_some());
        assert_eq!(result.files, 3);
        let expected = ["Broken/01. X.mp3", "Broken/02. Y.mp3", "Fine/01. One.mp3"];
        assert_eq!(files_in(&root.0.join("Copy")), expected);
    }

    #[test]
    fn copies_inside_the_library_are_refused() {
        let root = create_library("repair-inside");
        let library = root.0.join("Library");
        let before = snapshot(&library);
        for destination in [
            library.clone(),
            library.join("In"),
            root.0.clone(),
            PathBuf::new(),
        ] {
            let mut req = request(&root, &["Fine"]);
            req.destination_folder = destination.to_string_lossy().into_owned();
            assert!(copy_to_destination_impl(req, |_| {}).is_err());
        }
        assert_eq!(snapshot(&library), before);
        assert!(!library.join("In").exists());
    }

    #[cfg(unix)]
    #[test]
    fn copies_never_go_through_a_link_to_the_library() {
        let root = create_library("copy-link");
        let library = root.0.join("Library");
        let before = snapshot(&library);
        fs::create_dir(root.0.join("Copy")).unwrap();
        std::os::unix::fs::symlink(&library, root.0.join("Copy/Broken")).unwrap();
        let error = copy_to_destination_impl(request(&root, &["Broken"]), |_| {}).unwrap_err();
        assert_eq!(error.id, "backend.error.destinationInLibrary");
        assert_eq!(snapshot(&library), before);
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
        assert_eq!(result.files, 1);
        assert_eq!(result.folders, 1);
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
        req.settings.actions.push("track_sorting".to_owned());
        // Appears after everything was validated
        let in_the_way = library.join("Fine/T001-One.mp3");
        let result = repair_in_place_impl(req, |progress| {
            if progress.message.to_string().contains("Fine") {
                fs::write(&in_the_way, b"other").unwrap();
            }
        })
        .unwrap();
        assert!(result.error.is_some());
        assert_eq!((result.folders, result.files), (1, 2));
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

        let copied = copy(request(&root, &["Videos"]));
        assert_eq!(copied.official_videos, 2);
        let in_copy = root.0.join("Copy/Videos");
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
        req.settings.actions.push("track_sorting".to_owned());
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
        let copied = copy(request(&root, &["Playlist"]));
        assert_eq!(copied.unrepaired_folders, ["Playlist"]);
        let in_copy = root.0.join("Copy/Playlist");
        assert_eq!(snapshot(&in_copy), snapshot(&list));
        fs::remove_dir_all(root.0.join("Copy")).unwrap();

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
        copy(req.clone());
        assert_eq!(snapshot(&library), before, "the library was modified");
        assert_eq!(covers(&in_copy), vec![test_image(9); 3]);

        // The image is gone, so nothing may be written
        fs::rename(&image, root.0.join("moved.png")).unwrap();
        assert!(repair_in_place_impl(req.clone(), |_| {}).is_err());
        assert_eq!(snapshot(&library), before);

        fs::rename(root.0.join("moved.png"), &image).unwrap();
        let result = repair_in_place_impl(req, |_| {}).unwrap();
        assert_eq!((result.files, result.error), (3, None));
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
        with_action(request(root, folders), "artist_album_folders")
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
        copy(sorted_request(&root, &folders));
        assert_eq!(snapshot(&library), before, "the library was modified");
        let copied = root.0.join("Copy");
        assert_eq!(paths(&copied), expected);
        assert!(!copied.join("Fine").exists());
        assert!(copied.join("Band/Album/Scans/Empty").is_dir());

        let result = repair_in_place_impl(sorted_request(&root, &folders), |_| {}).unwrap();
        assert_eq!(result.error, None);
        assert_eq!(snapshot(&library), snapshot(&copied));
        assert!(!library.join("Fine").exists());
        assert!(library.join("Band/Album/Scans/Empty").is_dir());
        let artist = |file: &str| read_track_tags(&library.join(file)).unwrap().artist;
        assert_eq!(artist("Band/Album/01. One.mp3").as_deref(), Some("Band"));
        assert_eq!(artist("Cem/Album/01. One.mp3").as_deref(), Some("Cem"));

        // The sorted library can be checked again, and is fine except for the open choice
        let checked = check_with(&sorted_request(&root, &[]));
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
        // "Band/Album" is not moved away, so "Fine" can't take its place
        let error = repair_in_place_impl(sorted_request(&root, &["Fine"]), |_| {}).unwrap_err();
        assert_eq!(error.id, "backend.error.sameFolder");
        // "Fine" and "Other" are the same album
        add_track(&root.0.join("Library/Other"), "09. O.mp3", "BAND", "O", 9);
        let before = snapshot(&root.0);
        let req = sorted_request(&root, &["Fine", "Other"]);
        let error = copy_to_destination_impl(req, |_| {}).unwrap_err();
        assert_eq!(error.id, "backend.error.sameFolder");
        assert!(!root.0.join("Copy").exists());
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
