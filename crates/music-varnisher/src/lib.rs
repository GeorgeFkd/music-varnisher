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
    fs,
    path::{Path, PathBuf},
};

use crate::{
    actions::{
        album_tagger::{AlbumTagger, ArtistTagger},
        get_only_audio_files,
        track_sorter::{TrackSorter, numbered_name},
    },
    backend::{id3_wrapper::get_title_from, track_lookup::find_album_for_track},
    types::{CalculatePlanRequest,ExecutePlanRequest, Plan, PlannedSubfolder, PlannedTrack},
};

fn plugin_enabled(req: &CalculatePlanRequest, name: &str) -> bool {
    req.global.plugins.iter().any(|p| p.name == name && p.enabled)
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

    // Album priority: pinned by the user > previous plan > freshly computed.
    // Reusing the previous value also avoids repeating the online lookup on every recalculation.
    let pinned_album = ovr.filter(|o| o.pinned_album).and_then(|o| o.album.clone());
    let prev_album = prev.map(|p| p.album.clone()).filter(|a| !a.is_empty());
    let album = match pinned_album.or(prev_album) {
        Some(album) => album,
        None if plugin_enabled(req, "album_tagging") => {
            let plan = AlbumTagger::plan_for_entries(&entries, find_album_for_track);
            warnings.extend(plan.warning);
            plan.album.unwrap_or_default()
        }
        None => String::new(),
    };

    // Same priority for the artist. Reading tags is local and cheap, so it's always computed.
    let pinned_artist = ovr.filter(|o| o.pinned_artist).and_then(|o| o.artist.clone());
    let prev_artist = prev.map(|p| p.artist.clone()).filter(|a| !a.is_empty());
    let artist = match pinned_artist.or(prev_artist) {
        Some(artist) => artist,
        None => {
            let plan = ArtistTagger::plan_for_entries(&entries);
            warnings.extend(plan.warning);
            plan.artist.unwrap_or_default()
        }
    };

    let destination = ovr
        .and_then(|o| o.destination_folder.as_ref())
        .filter(|d| !d.trim().is_empty())
        .unwrap_or(&req.global.destination_folder)
        .clone();

    let missing_metadata = album.is_empty() || artist.is_empty();
    let tracks = if plugin_enabled(req, "track_sorting") {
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

                PlannedTrack {
                    id,
                    target_relative_path: format!(
                        "{}/{}/{}",
                        sanitize_component(&artist),
                        sanitize_component(&album),
                        numbered_name(track_number as usize, &source_file)
                    ),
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


// use std::{collections::BTreeMap, fs, path::Path};
//
// use crate::actions::album_tagger::AlbumTagger;
// use crate::actions::track_sorter::TrackSorter;
//
// use std::fs::DirEntry;
//
// /// FNV-1a hash of the folder's full path. Same path always gives the same id.

//
// pub fn calculate_plan_impl(req: CalculatePlanRequest) -> Result<Plan, String> {
//     let root = Path::new(&req.source_folder);
//     if !root.is_dir() {
//         return Err(format!("Invalid source folder: {:?}", req.source_folder));
//     }
//
//     let sort_enabled = req
//         .global
//         .plugins
//         .iter()
//         .any(|p| p.name == "track_sorting" && p.enabled);
//     let tag_enabled = req
//         .global
//         .plugins
//         .iter()
//         .any(|p| p.name == "album_tagging" && p.enabled);
//
//     let mut subfolders = HashMap::new();
//
//     for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
//         let dir = entry.map_err(|e| e.to_string())?.path();
//         if !dir.is_dir() {
//             continue;
//         }
//
//         let folder_id = deterministic_folder_id(&dir);
//         let folder_name = dir
//             .file_name()
//             .unwrap_or_default()
//             .to_string_lossy()
//             .into_owned();
//         let ovr = req.overrides.get(&folder_id);
//         let prev = req
//             .existing_plan
//             .as_ref()
//             .and_then(|p| p.subfolders.get(&folder_id));
//
//         let album_plan = tag_enabled.then(|| AlbumTagger::plan(&dir));
//         let sorted_tracks = sort_enabled.then(|| TrackSorter::plan(&dir));
//
//         let mut warnings = Vec::new();
//         if let Some(w) = album_plan.as_ref().and_then(|p| p.warning.as_ref()) {
//             warnings.push(w.clone());
//         }
//
//         let album = ovr
//             .filter(|o| o.pinned_album)
//             .and_then(|o| o.album.clone())
//             .or_else(|| album_plan.and_then(|p| p.album))
//             .or_else(|| prev.map(|p| p.album.clone()))
//             .unwrap_or_default();
//
//         let artist = ovr
//             .filter(|o| o.pinned_artist)
//             .and_then(|o| o.artist.clone())
//             .or_else(|| prev.map(|p| p.artist.clone()))
//             .unwrap_or_default();
//
//         let destination = ovr
//             .and_then(|o| o.destination_folder.as_ref())
//             .filter(|d| !d.trim().is_empty())
//             .unwrap_or(&req.global.destination_folder)
//             .clone();
//
//         let tracks = match sorted_tracks {
//             Some(items) => items
//                 .into_iter()
//                 .map(|item| PlannedTrack {
//                     id: deterministic_track_id(&folder_id, &item.planned_file_name.clone()),
//                     source_file: item.planned_file_name.clone(),
//                     track_number: item.track_number,
//                     title: item.planned_file_name.clone(),
//                     target_relative_path: format!("{artist}/{album}/{}", item.planned_file_name),
//                     included: true,
//                     needs_review: album.is_empty() || artist.is_empty(),
//                     review_prompt: None,
//                 })
//                 .collect(),
//             None => prev.map(|p| p.tracks.clone()).unwrap_or_default(),
//         };
//
//         let needs_review = !warnings.is_empty() || album.is_empty() || artist.is_empty();
//         let prompt = warnings.first().cloned();
//
//         subfolders.insert(
//             folder_id.clone(),
//             PlannedSubfolder {
//                 id: folder_id,
//                 name: folder_name,
//                 album,
//                 artist,
//                 effective_destination: destination,
//                 needs_review,
//                 prompt,
//                 tracks,
//                 warnings,
//             },
//         );
//     }
//
//     Ok(Plan {
//         source_folder: req.source_folder,
//         global_prompt: None,
//         highlight_destination: req.global.destination_folder.trim().is_empty(),
//         subfolders,
//     })
// }

pub fn execute_plan_impl(req: ExecutePlanRequest) -> Result<String, String> {
    Err("not implemented to execute plan".to_string())
}
