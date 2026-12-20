use crate::types::{self, CalculatePlanRequest};
use music_varnisher::actions::album_tagger::{AlbumTagger, ArtistTagger};
use music_varnisher::actions::name_shortener::NameShortener;
use music_varnisher::actions::{TrackSorter, numbered_name};
use music_varnisher::backend::album_lookup::MusicCatalog;
use music_varnisher::backend::id3_wrapper::{TrackNumber, get_title_from};
use music_varnisher::backend::musicbrainz::MusicBrainz;
use music_varnisher::backend::scanner::{FolderScan, scan};
use music_varnisher::ids::*;
use music_varnisher::paths::*;
use music_varnisher::{TrackTags, tag_copy};
use std::collections::HashMap;
use std::collections::HashSet;
use std::fs::{self, DirEntry};
use std::path::{Path, PathBuf};
use tauri::Emitter;
use types::*;

#[tauri::command]
pub async fn scan_music_folder(folder_path: String) -> Result<FolderScan, String> {
    tauri::async_runtime::spawn_blocking(move || {
        scan(Path::new(&folder_path)).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn calculate_plan(req: CalculatePlanRequest) -> Result<Plan, String> {
    tauri::async_runtime::spawn_blocking(move || calculate_plan_impl(req))
        .await
        .map_err(|e| format!("Plan calculation task failed: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn execute_plan(
    app: tauri::AppHandle,
    req: ExecutePlanRequest,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        execute_plan_impl(req, |progress| {
            let _ = app.emit("execute-progress", progress);
        })
    })
    .await
    .map_err(|e| format!("Plan execution task failed: {e}"))?
    .map_err(|e| e.to_string())
}

fn plugin_enabled(req: &[PluginConfig], name: &str) -> bool {
    req.iter().any(|p| p.name == name && p.enabled)
}

struct CopyJob {
    source: PathBuf,
    target: PathBuf,
    tags: TrackTags,
}

fn choose_pinned_album_or_recalculate(
    entries: &[DirEntry],
    ovr: Option<&FolderOverride>,
    prev: Option<&PlannedSubfolder>,
    plugins: &[PluginConfig],
    warnings: &mut Vec<String>,
    conflicts: &mut Vec<TagConflict>,
) -> String {
    let pinned_album = ovr.filter(|o| o.pinned_album).and_then(|o| o.album.clone());
    let prev_album = prev.map(|p| p.album.clone()).filter(|a| !a.is_empty());
    match pinned_album.or(prev_album) {
        Some(album) => album,
        None if plugin_enabled(plugins, "album_tagging") => {
            let catalog: Option<&dyn MusicCatalog> =
                plugin_enabled(plugins, "album_lookup").then_some(&MusicBrainz);
            let plan = AlbumTagger::plan(entries, catalog);
            if plan.conflicting_names.is_empty() {
                warnings.extend(plan.warning);
            } else {
                conflicts.push(TagConflict {
                    field: ConflictField::Album,
                    names: plan.conflicting_names,
                });
            }
            plan.album.unwrap_or_default()
        }
        None => String::new(),
    }
}

fn artist_opt(artist: &str) -> Option<&str> {
    let trimmed = artist.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn choose_pinned_artist_or_recalculate(
    entries: &[DirEntry],
    ovr: Option<&FolderOverride>,
    prev: Option<&PlannedSubfolder>,
    plugins: &[PluginConfig],
    warnings: &mut Vec<String>,
    conflicts: &mut Vec<TagConflict>,
) -> String {
    // Same priority for the artist. Reading tags is local and cheap, so it's always computed.
    let pinned_artist = ovr
        .filter(|o| o.pinned_artist)
        .and_then(|o| o.artist.clone());
    let prev_artist = prev.map(|p| p.artist.clone()).filter(|a| !a.is_empty());
    match pinned_artist.or(prev_artist) {
        Some(artist) => artist,
        None if plugin_enabled(plugins, "album_tagging") => {
            let plan = ArtistTagger::plan(entries);
            if plan.conflicting_names.is_empty() {
                warnings.extend(plan.warning);
            } else {
                conflicts.push(TagConflict {
                    field: ConflictField::Artist,
                    names: plan.conflicting_names,
                });
            }
            plan.artist.unwrap_or_default()
        }
        None => String::new(),
    }
}

/// The numbering step. Used by planning and executing.
fn finish_name(sort: bool, track_number: u32, name: &str) -> String {
    if sort {
        numbered_name(track_number as usize, name)
    } else {
        name.to_owned()
    }
}

///Album Tagging -> Cover Art fill in(cover.jpg for now) -> Name Shortener -> Track Sorting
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
    let mut conflicts = Vec::new();

    let album = choose_pinned_album_or_recalculate(
        &entries,
        ovr,
        prev,
        &req.global.plugins,
        &mut warnings,
        &mut conflicts,
    );
    let artist = choose_pinned_artist_or_recalculate(
        &entries,
        ovr,
        prev,
        &req.global.plugins,
        &mut warnings,
        &mut conflicts,
    );

    let destination = ovr
        .and_then(|o| o.destination_folder.as_ref())
        .filter(|d| !d.trim().is_empty())
        .unwrap_or(&req.global.destination_folder)
        .clone();

    let sort_enabled = plugin_enabled(&req.global.plugins, "track_sorting");
    let shorten_enabled = plugin_enabled(&req.global.plugins, "name_shortening");
    let missing_metadata = album.is_empty() || artist.is_empty();

    // Source name -> shortened name, from the shortener's own plan
    let shortened: HashMap<String, String> = if shorten_enabled {
        // Till we have complete artists per track/album it is not ideal yet.
        NameShortener::plan(&entries, None)
            .into_iter()
            .map(|p| (p.source_file_name, p.dest_file_name))
            .collect()
    } else {
        HashMap::new()
    };

    let tracks = if sort_enabled {
        TrackSorter::plan(&entries)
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

                let short_name = shortened.get(&source_file).unwrap_or(&source_file);
                let formatted_track_path = format!(
                    "{}/{}/{}",
                    safe_component(&artist, "Unknown Artist"),
                    safe_component(&album, "Unknown Album"),
                    finish_name(sort_enabled, track_number, short_name)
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

    let needs_review = !warnings.is_empty() || !conflicts.is_empty() || missing_metadata;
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
        conflicts,
    })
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
