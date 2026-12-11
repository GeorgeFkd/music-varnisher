pub mod actions;
pub mod backend;
pub mod types;

fn fnv1a(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn deterministic_track_id(folder_id: &str, file_name: &str) -> String {
    format!("{folder_id}-{:016x}", fnv1a(file_name))
}

pub fn hello_world(name: Option<&str>) -> String {
    match name {
        Some(n) => format!("Hello {n}"),
        None => "Hello World kind anonymous stranger".to_string(),
    }
}

use std::{
    collections::HashMap,
    fs::{self, DirEntry},
    path::{Path, PathBuf},
};

use crate::{
    actions::{
        album_tagger::{AlbumTagger, ArtistTagger},
        get_only_audio_files,
        track_sorter::{TrackSorter, numbered_name},
    },
    backend::{id3_wrapper::get_title_from, track_lookup::find_album_for_track},
    types::{
        CalculatePlanRequest, ExecutePlanRequest, ExecuteProgress, FolderOverride, Plan,
        PlannedSubfolder, PlannedTrack, PluginConfig,
    },
};

fn plugin_enabled(req: &[PluginConfig], name: &str) -> bool {
    req.iter().any(|p| p.name == name && p.enabled)
}

/// Keeps a tag value usable as a single path component.
fn sanitize_component(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

fn deterministic_folder_id(dir: &PathBuf) -> String {
    let path = dir.to_string_lossy().into_owned();
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in path.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("sub-{hash:016x}")
}

pub fn calculate_plan_impl(req: CalculatePlanRequest) -> Result<Plan, String> {
    let root = Path::new(&req.source_folder);
    if !root.is_dir() {
        return Err(format!("Invalid source folder: {:?}", req.source_folder));
    }

    let mut subfolders = HashMap::new();
    for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
        let dir = entry.map_err(|e| e.to_string())?.path();
        if !dir.is_dir() {
            continue;
        }
        if let Some(sub) = plan_subfolder(&req, &dir) {
            subfolders.insert(sub.id.clone(), sub);
        }
    }

    let highlight_destination = req.global.destination_folder.trim().is_empty();
    Ok(Plan {
        source_folder: req.source_folder,
        global_prompt: None,
        highlight_destination,
        subfolders,
    })
}

// Album priority: pinned by the user > previous plan > freshly computed.
// Reusing the previous value also avoids repeating the online lookup on every recalculation.
fn choose_pinned_album_or_recalculate(
    entries: &[DirEntry],
    ovr: Option<&FolderOverride>,
    prev: Option<&PlannedSubfolder>,
    plugins: &[PluginConfig],
    warnings: &mut Vec<String>,
) -> String {
    let pinned_album = ovr.filter(|o| o.pinned_album).and_then(|o| o.album.clone());
    let prev_album = prev.map(|p| p.album.clone()).filter(|a| !a.is_empty());
    match pinned_album.or(prev_album) {
        Some(album) => album,
        None if plugin_enabled(plugins, "album_tagging") => {
            let plan = AlbumTagger::plan_for_entries(entries, find_album_for_track);
            warnings.extend(plan.warning);
            plan.album.unwrap_or_default()
        }
        None => String::new(),
    }
}

fn choose_pinned_artist_or_recalculate(
    entries: &[DirEntry],
    ovr: Option<&FolderOverride>,
    prev: Option<&PlannedSubfolder>,
    plugins: &[PluginConfig],
    warnings: &mut Vec<String>,
) -> String {
    // Same priority for the artist. Reading tags is local and cheap, so it's always computed.
    let pinned_artist = ovr
        .filter(|o| o.pinned_artist)
        .and_then(|o| o.artist.clone());
    let prev_artist = prev.map(|p| p.artist.clone()).filter(|a| !a.is_empty());
    match pinned_artist.or(prev_artist) {
        Some(artist) => artist,
        None => {
            let plan = ArtistTagger::plan_for_entries(entries);
            warnings.extend(plan.warning);
            plan.artist.unwrap_or_default()
        }
    }
}

/// None for folders without audio files, so the plan matches what the scan lists.
fn plan_subfolder(req: &CalculatePlanRequest, dir: &PathBuf) -> Option<PlannedSubfolder> {
    let entries = get_only_audio_files(dir);
    if entries.is_empty() {
        return None;
    }

    let folder_id = deterministic_folder_id(dir);
    let folder_name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ovr = req.overrides.get(&folder_id);
    let prev = req
        .existing_plan
        .as_ref()
        .and_then(|p| p.subfolders.get(&folder_id));

    let mut warnings = Vec::new();

    let album =
        choose_pinned_album_or_recalculate(&entries, ovr, prev, &req.global.plugins, &mut warnings);

    let artist = choose_pinned_artist_or_recalculate(
        &entries,
        ovr,
        prev,
        &req.global.plugins,
        &mut warnings,
    );

    let destination = ovr
        .and_then(|o| o.destination_folder.as_ref())
        .filter(|d| !d.trim().is_empty())
        .unwrap_or(&req.global.destination_folder)
        .clone();

    let missing_metadata = album.is_empty() || artist.is_empty();
    let tracks = if plugin_enabled(&req.global.plugins, "track_sorting") {
        TrackSorter::plan(dir)
            .into_iter()
            .map(|item| {
                let source_file = item
                    .entry
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let id = deterministic_track_id(&folder_id, &source_file);

                // Keep the user's edits from the previous plan
                let previous = prev.and_then(|p| p.tracks.iter().find(|t| t.id == id));
                let track_number = previous.map_or(item.track_number, |t| t.track_number);
                let included = previous.is_none_or(|t| t.included);
                let title = previous.map(|t| t.title.clone()).unwrap_or_else(|| {
                    get_title_from(&item.entry).unwrap_or_else(|_| {
                        item.entry
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    })
                });
                //this is a whole feature in 5 lines. Nice!
                let formatted_track_path = format!(
                    "{}/{}/{}",
                    sanitize_component(&artist),
                    sanitize_component(&album),
                    numbered_name(track_number as usize, &source_file)
                );
                PlannedTrack {
                    id,
                    target_relative_path: formatted_track_path,
                    source_file,
                    track_number,
                    title,
                    included,
                    needs_review: missing_metadata,
                    review_prompt: None,
                }
            })
            .collect()
    } else {
        prev.map(|p| p.tracks.clone()).unwrap_or_default()
    };

    let needs_review = !warnings.is_empty() || missing_metadata;
    let prompt = warnings.first().cloned();

    Some(PlannedSubfolder {
        id: folder_id,
        name: folder_name,
        album,
        artist,
        effective_destination: destination,
        needs_review,
        prompt,
        tracks,
        warnings,
    })
}

use std::{collections::HashSet, ffi::OsStr, io};

use crate::backend::id3_wrapper::{
    ErrorType, TrackNumber, set_artist_to, set_id3_album_name_to, set_title_to, set_track_number_to,
};

struct TrackTags {
    album: Option<String>,
    artist: Option<String>,
    track_number: TrackNumber,
    title: String,
}

struct CopyJob {
    source: PathBuf,
    target: PathBuf,
    tags: TrackTags,
}

pub fn execute_plan_impl(
    req: ExecutePlanRequest,
    mut on_progress: impl FnMut(ExecuteProgress),
) -> Result<String, String> {
    let library = req.source_folder.as_path();
    if !library.is_dir() {
        return Err(format!("Invalid source folder: {:?}", req.source_folder));
    }
    let library_root = resolve_path(library).map_err(|e| e.to_string())?;
    let write_album_tags = plugin_enabled(&req.global.plugins, "album_tagging");

    // Pass 1: validate everything. Nothing is written until all of it passes.
    let mut jobs: Vec<CopyJob> = Vec::new();
    let mut seen_targets: HashSet<PathBuf> = HashSet::new();

    for sub in req.plan.subfolders.values() {
        let destination = req
            .overrides
            .get(&sub.id)
            .and_then(|o| o.destination_folder.as_ref())
            .filter(|d| !d.trim().is_empty())
            .unwrap_or(&req.global.destination_folder);
        let trimmed = destination.trim();
        if trimmed.is_empty() {
            return Err(format!("No destination folder set for {:?}", sub.name));
        }
        let destination = expand_tilde(trimmed);
        check_destination_outside_library(library, &destination)?;

        if !is_plain_name(&sub.name) {
            return Err(format!("Invalid subfolder name: {:?}", sub.name));
        }
        let album_dir = destination
            .join(safe_component(&sub.artist, "Unknown Artist"))
            .join(safe_component(&sub.album, "Unknown Album"));

        for track in sub.tracks.iter().filter(|t| t.included) {
            if !is_plain_name(&track.source_file) {
                return Err(format!("Invalid file name: {:?}", track.source_file));
            }
            let source = library.join(&sub.name).join(&track.source_file);
            if !source.is_file() {
                return Err(format!("Source file is missing: {source:?}"));
            }
            let track_number = TrackNumber::try_from(track.track_number)
                .map_err(|_| format!("Track number out of range: {}", track.track_number))?;

            // Rebuilt from the current plan values, since UI edits don't
            // update the stored target_relative_path.
            let target = album_dir.join(numbered_name(
                track.track_number as usize,
                &track.source_file,
            ));
            if target.exists() {
                return Err(format!(
                    "Target already exists, not overwriting: {target:?}"
                ));
            }
            if !seen_targets.insert(target.clone()) {
                return Err(format!("Two tracks would be written to {target:?}"));
            }

            jobs.push(CopyJob {
                source,
                target,
                tags: TrackTags {
                    album: (write_album_tags && !sub.album.is_empty()).then(|| sub.album.clone()),
                    artist: (write_album_tags && !sub.artist.is_empty())
                        .then(|| sub.artist.clone()),
                    track_number,
                    title: track.title.clone(),
                },
            });
        }
    }

    if jobs.is_empty() {
        return Err("Nothing to copy: the plan has no included tracks.".to_owned());
    }

    let total = jobs.len();
    on_progress(ExecuteProgress {
        current: 0,
        total,
        message: format!("Starting execution for {total} tracks..."),
    });

    // Pass 2: copy, then tag the copy.
    for (idx, job) in jobs.iter().enumerate() {
        let resolved = resolve_path(&job.target).map_err(|e| e.to_string())?;
        assert!(
            !resolved.starts_with(&library_root),
            "refusing to write inside the library: {resolved:?}"
        );

        let file_label = job
            .target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();

        on_progress(ExecuteProgress {
            current: idx,
            total,
            message: format!("Copying {file_label}..."),
        });

        if let Some(parent) = job.target.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{parent:?}: {e}"))?;
        }

        fs::copy(&job.source, &job.target)
            .map_err(|e| format!("Copying {:?} failed: {e}", job.source))?;

        if let Err(e) = tag_copy(&job.target, &job.tags) {
            let _ = fs::remove_file(&job.target);
            return Err(format!("Tagging {:?} failed: {e}", job.target));
        }

        on_progress(ExecuteProgress {
            current: idx + 1,
            total,
            message: format!("Tagged {file_label}"),
        });
    }

    Ok(format!(
        "Copied {} track(s) to the destination. The library was not modified.",
        jobs.len()
    ))
}

fn tag_copy(target: &Path, tags: &TrackTags) -> Result<(), ErrorType> {
    if let Some(album) = &tags.album {
        set_id3_album_name_to(target, album)?;
    }
    if let Some(artist) = &tags.artist {
        set_artist_to(target, artist)?;
    }
    set_track_number_to(target, tags.track_number)?;
    set_title_to(target, &tags.title)?;
    Ok(())
}

/// Resolves symlinks and `..` even if the path doesn't exist yet,
/// by canonicalizing the deepest existing ancestor.
fn resolve_path(path: &Path) -> io::Result<PathBuf> {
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

fn expand_tilde(path: &str) -> PathBuf {
    if path == "~" || path.starts_with("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(path[1..].trim_start_matches('/'));
        }
    }
    PathBuf::from(path)
}

/// Err unless the destination is a different folder that is neither inside
/// the library nor contains it.
fn check_destination_outside_library(library: &Path, destination: &Path) -> Result<(), String> {
    let library =
        resolve_path(library).map_err(|e| format!("Cannot resolve library folder: {e}"))?;
    let destination =
        resolve_path(destination).map_err(|e| format!("Cannot resolve destination folder: {e}"))?;
    if destination.starts_with(&library) || library.starts_with(&destination) {
        return Err(format!(
            "The destination {destination:?} must be a different folder than the library {library:?}, \
             and must not be inside it or contain it."
        ));
    }
    Ok(())
}

fn is_plain_name(name: &str) -> bool {
    Path::new(name).file_name() == Some(OsStr::new(name))
}

/// A tag value usable as one path component, never empty, `.` or `..`.
fn safe_component(text: &str, fallback: &str) -> String {
    let cleaned = sanitize_component(text);
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        fallback.to_owned()
    } else {
        cleaned
    }
}
