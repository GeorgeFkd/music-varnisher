use crate::types::{self, CalculatePlanRequest};
use music_varnisher::actions::album_tagger::{AlbumTagger, ArtistTagger};
use music_varnisher::actions::cover_art::{CoverReport, check_covers};
use music_varnisher::actions::library_repair::needs_volume;
use music_varnisher::actions::name_shortener::{NameShortener, clean_title, remove_artist};
use music_varnisher::actions::{TrackSorter, numbered_name};
use music_varnisher::backend::cover::{Cover, load_cover};
use music_varnisher::backend::genre_lookup::MAX_GENRES;
use music_varnisher::backend::id3_wrapper::{
    TagChanges, TrackNumber, get_title_from, read_track_tags, write_tag_changes,
};
use music_varnisher::backend::loudness::MeasuredGain;
use music_varnisher::backend::lyrics::{LyricsState, load_lyrics};
use music_varnisher::backend::scanner::{FolderScan, scan};
use music_varnisher::backend::tag_rules::{TagRule, TagRules, check_rule};
use music_varnisher::backend::video_list::{OfficialVideo, update_video_list};
use music_varnisher::ids::*;
use music_varnisher::message::{Message, raw};
use music_varnisher::msg;
use music_varnisher::paths::*;
use std::collections::HashMap;
use std::collections::HashSet;
use std::fs::{self, DirEntry};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::Emitter;
use types::*;

#[tauri::command]
pub async fn scan_music_folder(folder_path: String) -> Result<FolderScan, Message> {
    tauri::async_runtime::spawn_blocking(move || {
        scan(Path::new(&folder_path)).map_err(|e| {
            msg!(
                "backend.error.cannotRead",
                path = &folder_path,
                reason = raw(e)
            )
        })
    })
    .await
    .map_err(|e| msg!("backend.error.crashed", reason = raw(e)))?
}

#[tauri::command]
pub async fn calculate_plan(req: CalculatePlanRequest) -> Result<Plan, Message> {
    tauri::async_runtime::spawn_blocking(move || calculate_plan_impl(req))
        .await
        .map_err(|e| msg!("backend.error.crashed", reason = raw(e)))?
}

/// Cleans the tracks of a folder once the user has settled on its artist.
#[tauri::command]
pub fn remove_artist_from_tracks(
    artist: String,
    tracks: Vec<PlannedTrack>,
    global: GlobalSettings,
) -> Vec<PlannedTrack> {
    if !plugin_enabled(&global.plugins, "name_shortening") {
        return tracks;
    }
    tracks
        .into_iter()
        .map(|track| {
            let target_name =
                NameShortener::shorten(&track.source_file, Some(&artist), &global.noise_words);
            let folder = track
                .target_relative_path
                .rsplit_once('/')
                .map_or("", |(folder, _)| folder);
            PlannedTrack {
                title: remove_artist(&track.title, &artist),
                target_relative_path: format!(
                    "{folder}/{}",
                    numbered_name(track.track_number as usize, &target_name)
                ),
                target_name,
                ..track
            }
        })
        .collect()
}

#[tauri::command]
pub async fn execute_plan(
    app: tauri::AppHandle,
    req: ExecutePlanRequest,
) -> Result<Message, Message> {
    tauri::async_runtime::spawn_blocking(move || {
        execute_plan_impl(req, |progress| {
            let _ = app.emit("execute-progress", progress);
        })
    })
    .await
    .map_err(|e| msg!("backend.error.crashed", reason = raw(e)))?
}

fn plugin_enabled(req: &[PluginConfig], name: &str) -> bool {
    req.iter().any(|p| p.name == name && p.enabled)
}

struct CopyJob {
    source: PathBuf,
    target: PathBuf,
    tags: TagChanges,
}

fn choose_pinned_album_or_recalculate(
    entries: &[DirEntry],
    ovr: Option<&FolderOverride>,
    prev: Option<&PlannedSubfolder>,
    plugins: &[PluginConfig],
    warnings: &mut Vec<Message>,
    conflicts: &mut Vec<TagConflict>,
) -> String {
    let pinned_album = ovr.filter(|o| o.pinned_album).and_then(|o| o.album.clone());
    let prev_album = prev.map(|p| p.album.clone()).filter(|a| !a.is_empty());
    match pinned_album.or(prev_album) {
        Some(album) => album,
        None if plugin_enabled(plugins, "album_tagging") => {
            // Looking it up takes long, so the UI does that afterwards and shows its state
            let plan = AlbumTagger::plan(entries, None);
            if plan.conflicting_names.is_empty() {
                if !plugin_enabled(plugins, "album_lookup") {
                    warnings.extend(plan.warning);
                }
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
    warnings: &mut Vec<Message>,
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

fn plan_cover(
    dir: &Path,
    entries: &[DirEntry],
    ovr: Option<&FolderOverride>,
) -> Option<CoverReport> {
    let mut tracks: Vec<_> = entries
        .iter()
        .filter_map(|entry| {
            let tags = read_track_tags(&entry.path()).ok()?;
            Some((entry.file_name().to_string_lossy().into_owned(), tags.cover))
        })
        .collect();
    tracks.sort_by(|a, b| a.0.cmp(&b.0));
    let covers: Vec<_> = tracks
        .iter()
        .map(|(name, cover)| (name.as_str(), cover.as_ref()))
        .collect();
    let choice = ovr.and_then(|o| o.cover.as_ref());
    check_covers(dir, &covers, false, choice, None).ok()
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
        NameShortener::plan(&entries, Some(&artist), &req.global.noise_words)
            .into_iter()
            .map(|p| (p.source_file_name, p.dest_file_name))
            .collect()
    } else {
        HashMap::new()
    };

    let handles_lyrics = plugin_enabled(&req.global.plugins, "lyrics_lookup");
    let handles_volume = plugin_enabled(&req.global.plugins, "volume_normalisation");
    let track_volume = handles_volume && plugin_enabled(&req.global.plugins, "track_volume");
    // Checked by `calculate_plan_impl`
    let rules = TagRules::compile(&req.global.tag_rules).unwrap_or_default();
    let mut unwanted: Vec<UnwantedCount> = Vec::new();
    let mut lyrics_states: HashMap<String, LyricsState> = HashMap::new();
    let mut gains = Vec::new();
    if handles_lyrics || handles_volume || !rules.is_empty() {
        for entry in &entries {
            let tags = read_track_tags(&entry.path()).ok();
            let found = tags.as_ref().map(|t| rules.unwanted(&t.frames));
            let mut labels: Vec<String> = found
                .unwrap_or_default()
                .iter()
                .map(|u| u.key.label())
                .collect();
            labels.dedup();
            for tag in labels {
                match unwanted.iter_mut().find(|u| u.tag == tag) {
                    Some(count) => count.songs += 1,
                    None => unwanted.push(UnwantedCount { tag, songs: 1 }),
                }
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            gains.push(
                tags.as_ref()
                    .map_or((None, None), |t| (t.album_gain, t.track_gain)),
            );
            lyrics_states.insert(name, tags.map(|t| t.lyrics).unwrap_or_default());
        }
    }
    if !handles_lyrics {
        lyrics_states.clear();
    }
    // Copies keep the tags they have, so only songs without the same ones are measured
    let needs_volume = handles_volume && needs_volume(gains, track_volume);
    let measured_gain = prev
        .and_then(|p| p.measured_gain.clone())
        .filter(|m| needs_volume && is_measurement_current(m, dir, &entries));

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
                let edited_title = previous.filter(|t| t.title_edited).map(|t| t.title.clone());
                let title_edited = edited_title.is_some();
                let title = edited_title.unwrap_or_else(|| {
                    let original = get_title_from(&item.entry).unwrap_or_else(|_| {
                        item.entry
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    });
                    if shorten_enabled {
                        clean_title(&original, Some(&artist), &req.global.noise_words)
                    } else {
                        original
                    }
                });

                let lyrics_state = lyrics_states.get(&source_file).copied().unwrap_or_default();
                let target_name = shortened.get(&source_file).unwrap_or(&source_file).clone();
                let formatted_track_path = format!(
                    "{}/{}",
                    target_folder(&req.global.plugins, &folder_name, &artist, &album),
                    finish_name(sort_enabled, track_number, &target_name)
                );
                PlannedTrack {
                    id,
                    target_relative_path: formatted_track_path,
                    target_name,
                    source_file,
                    track_number,
                    title,
                    title_edited,
                    included,
                    needs_review: missing_metadata,
                    review_prompt: None,
                    lyrics_state,
                    lyrics: None,
                }
            })
            .collect()
    } else {
        prev.map(|p| p.tracks.clone()).unwrap_or_default()
    };

    let needs_lookup = album.is_empty()
        && plugin_enabled(&req.global.plugins, "album_tagging")
        && plugin_enabled(&req.global.plugins, "album_lookup")
        && !ovr.is_some_and(|o| o.pinned_album)
        && !conflicts
            .iter()
            .any(|c| matches!(c.field, ConflictField::Album));
    let cover = plugin_enabled(&req.global.plugins, "cover_art")
        .then(|| plan_cover(dir, &entries, ovr))
        .flatten();
    let needs_review = !warnings.is_empty()
        || !conflicts.is_empty()
        || missing_metadata
        || cover.as_ref().is_some_and(|c| c.needs_choice);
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
        needs_lookup,
        cover,
        needs_volume,
        measured_gain,
        unwanted_tags: unwanted,
        // Set by the UI
        genres: Vec::new(),
    })
}

/// The genres come from the UI, so they are checked before they are written.
fn checked_genres(genres: &[String]) -> Result<Vec<String>, Message> {
    let is_bad = |g: &String| g.trim().is_empty() || g.len() > 100 || g.contains('\0');
    if genres.len() > MAX_GENRES || genres.iter().any(is_bad) {
        return Err(msg!(
            "backend.error.invalidGenres",
            genres = genres.join(", ")
        ));
    }
    Ok(genres.to_vec())
}

/// Checks a rule of the user, before it is saved.
#[tauri::command]
pub fn check_tag_rule(rule: TagRule) -> Result<(), Message> {
    check_rule(&rule)
}

/// True if the songs of the folder are exactly the measured ones, and are unchanged.
fn is_measurement_current(measured: &MeasuredGain, dir: &Path, entries: &[DirEntry]) -> bool {
    let names: Vec<String> = entries
        .iter()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    measured.is_current(dir, &names)
}

/// Where the tracks of a folder go, inside the destination. Without an artist and an album,
/// as for playlists, folders keep their names.
fn target_folder(plugins: &[PluginConfig], name: &str, artist: &str, album: &str) -> String {
    match plugin_enabled(plugins, "artist_album_folders") {
        true => artist_album_folder(artist, album),
        false => None,
    }
    .unwrap_or_else(|| name.to_owned())
}

pub fn calculate_plan_impl(req: CalculatePlanRequest) -> Result<Plan, Message> {
    let root = Path::new(&req.source_folder);
    if !root.is_dir() {
        return Err(msg!(
            "backend.error.invalidFolder",
            path = &req.source_folder
        ));
    }

    TagRules::compile(&req.global.tag_rules)?;
    let mut subfolders = HashMap::new();
    let cannot_read =
        |e: std::io::Error| msg!("backend.error.cannotRead", path = root, reason = raw(e));
    for entry in fs::read_dir(root).map_err(cannot_read)? {
        let dir = entry.map_err(cannot_read)?.path();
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
) -> Result<Message, Message> {
    let library = req.source_folder.as_path();
    if !library.is_dir() {
        return Err(msg!(
            "backend.error.invalidFolder",
            path = &req.source_folder
        ));
    }
    let library_root = resolve_path(library)
        .map_err(|e| msg!("backend.error.cannotRead", path = library, reason = raw(e)))?;
    let write_album_tags = plugin_enabled(&req.global.plugins, "album_tagging");
    let write_covers = plugin_enabled(&req.global.plugins, "cover_art");
    let write_lyrics = plugin_enabled(&req.global.plugins, "lyrics_lookup");
    let write_volume = plugin_enabled(&req.global.plugins, "volume_normalisation");
    let write_track_volume = write_volume && plugin_enabled(&req.global.plugins, "track_volume");
    let rules = TagRules::compile(&req.global.tag_rules)?;
    let write_genres = plugin_enabled(&req.global.plugins, "genre_lookup");

    // Pass 1: validate everything. Nothing is written until all of it passes.
    let mut jobs: Vec<CopyJob> = Vec::new();
    let mut seen_targets: HashSet<PathBuf> = HashSet::new();
    let mut album_dirs: HashMap<String, &str> = HashMap::new();
    let mut videos: Vec<OfficialVideo> = Vec::new();

    for sub in req.plan.subfolders.values() {
        let destination = req
            .overrides
            .get(&sub.id)
            .and_then(|o| o.destination_folder.as_ref())
            .filter(|d| !d.trim().is_empty())
            .unwrap_or(&req.global.destination_folder);
        let trimmed = destination.trim();
        if trimmed.is_empty() {
            return Err(msg!("backend.error.noDestination", folder = &sub.name));
        }
        let destination = expand_tilde(trimmed);
        check_destination_outside_library(library, &destination)?;

        if !is_plain_name(&sub.name) {
            return Err(msg!("backend.error.invalidFolder", path = &sub.name));
        }
        let chosen_cover = sub.cover.as_ref().and_then(|c| c.chosen.as_ref());
        let cover: Option<Arc<Cover>> = match chosen_cover.filter(|_| write_covers) {
            Some(chosen) => {
                let cover = load_cover(&library.join(&sub.name), chosen)
                    .map_err(|e| msg!("backend.error.cover", folder = &sub.name, reason = e))?;
                Some(Arc::new(cover))
            }
            None => None,
        };
        let folder = target_folder(&req.global.plugins, &sub.name, &sub.artist, &sub.album);
        let album_dir = destination.join(folder);
        // Two albums in one folder would mix their songs. Some systems ignore the case.
        let key = album_dir.to_string_lossy().to_lowercase();
        if sub.tracks.iter().any(|t| t.included)
            && let Some(other) = album_dirs.insert(key, &sub.name)
        {
            return Err(msg!(
                "backend.error.sameFolder",
                first = other,
                second = &sub.name,
                target = &album_dir
            ));
        }
        // Not measured yet means no tags. A change since then means the plan is outdated.
        let source_dir = library.join(&sub.name);
        let measured = sub
            .measured_gain
            .as_ref()
            .filter(|_| write_volume && sub.needs_volume);
        let measured = match measured {
            Some(m)
                if is_measurement_current(m, &source_dir, &get_only_audio_files(&source_dir)) =>
            {
                Some(m)
            }
            Some(_) => {
                return Err(msg!("backend.error.songsChanged", folder = &sub.name));
            }
            None => None,
        };

        for track in sub.tracks.iter().filter(|t| t.included) {
            if !is_plain_name(&track.source_file) {
                return Err(msg!(
                    "backend.error.invalidFileName",
                    file = &track.source_file
                ));
            }
            if !is_plain_name(&track.target_name) {
                return Err(msg!(
                    "backend.error.invalidFileName",
                    file = &track.target_name
                ));
            }
            let source = library.join(&sub.name).join(&track.source_file);
            if !source.is_file() {
                return Err(msg!("backend.error.sourceMissing", path = &source));
            }
            let track_number = TrackNumber::try_from(track.track_number)
                .map_err(|_| msg!("backend.error.trackNumber", number = track.track_number))?;

            let new_lyrics = track
                .lyrics
                .as_ref()
                .filter(|l| write_lyrics && l.improves(track.lyrics_state));
            let lyrics = match new_lyrics {
                Some(found) => Some(load_lyrics(found).map_err(|e| {
                    msg!(
                        "backend.error.lyrics",
                        file = &track.source_file,
                        reason = e
                    )
                })?),
                None => None,
            };

            // Rebuilt from the current plan values, since UI edits don't
            // update the stored target_relative_path.
            let target = album_dir.join(numbered_name(
                track.track_number as usize,
                &track.target_name,
            ));
            if target.exists() {
                return Err(msg!("backend.error.targetExists", path = &target));
            }
            if !seen_targets.insert(target.clone()) {
                return Err(msg!("backend.error.sameTarget", path = &target));
            }

            let genres = match write_genres && !sub.genres.is_empty() {
                true => Some(checked_genres(&sub.genres)?),
                false => None,
            };

            // Read again, as the song may have changed since the plan was made
            let remove = match rules.is_empty() {
                true => Vec::new(),
                false => read_track_tags(&source)
                    .map(|t| rules.unwanted(&t.frames))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|u| u.key)
                    .collect(),
            };

            let video = OfficialVideo {
                artist: artist_opt(&sub.artist).map(str::to_owned),
                title: track.title.clone(),
                album: (!sub.album.is_empty()).then(|| sub.album.clone()),
                file: target.clone(),
                original_file_name: track.source_file.clone(),
                original_title: get_title_from(&source).ok(),
            };
            if video.lost_its_marker() {
                videos.push(video);
            }

            jobs.push(CopyJob {
                source,
                target,
                tags: TagChanges {
                    album: (write_album_tags && !sub.album.is_empty()).then(|| sub.album.clone()),
                    artist: (write_album_tags && !sub.artist.is_empty())
                        .then(|| sub.artist.clone()),
                    number: Some(track_number),
                    title: Some(track.title.clone()),
                    cover: cover.clone(),
                    lyrics,
                    album_gain: measured.map(|m| m.gain),
                    remove,
                    genres,
                    track_gain: measured
                        .filter(|_| write_track_volume)
                        .and_then(|m| m.track_gain(&track.source_file)),
                },
            });
        }
    }

    if jobs.is_empty() {
        return Err(msg!("backend.error.nothingToCopy"));
    }

    let official_videos = videos.len();
    let list_file = expand_tilde(req.official_videos_file.trim());
    update_video_list(&list_file, videos, &HashMap::new())?;

    let total = jobs.len();
    on_progress(ExecuteProgress {
        current: 0,
        total,
        message: msg!("backend.progress.starting", count = total),
    });

    // Pass 2: copy, then tag the copy.
    for (idx, job) in jobs.iter().enumerate() {
        let resolved = resolve_path(&job.target).map_err(|e| {
            msg!(
                "backend.error.cannotRead",
                path = &job.target,
                reason = raw(e)
            )
        })?;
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
            message: msg!("backend.progress.copying", name = &file_label),
        });

        if let Some(parent) = job.target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| msg!("backend.error.cannotCreate", path = parent, reason = raw(e)))?;
        }

        fs::copy(&job.source, &job.target).map_err(|e| {
            msg!(
                "backend.error.copyingFailed",
                path = &job.source,
                reason = raw(e)
            )
        })?;

        if let Err(e) = write_tag_changes(&job.target, &job.tags) {
            let _ = fs::remove_file(&job.target);
            return Err(msg!(
                "backend.error.taggingFailed",
                path = &job.target,
                reason = Message::from_error(e)
            ));
        }

        on_progress(ExecuteProgress {
            current: idx + 1,
            total,
            message: msg!("backend.progress.tagged", name = &file_label),
        });
    }

    let copied = msg!("backend.done.copied", count = jobs.len());
    if official_videos == 0 {
        return Ok(copied);
    }
    let videos = msg!(
        "backend.done.videos",
        count = official_videos,
        path = &list_file
    );
    Ok(msg!("backend.sentences", first = copied, second = videos))
}

#[cfg(test)]
mod tests {
    use super::*;
    use music_varnisher::actions::name_shortener::default_noise_words;
    use music_varnisher::backend::id3_wrapper::{
        set_artist_to, set_id3_album_name_to, set_title_to,
    };

    #[test]
    fn artist_picked_in_review_is_removed_from_titles_and_copied_files() {
        let root = std::env::temp_dir().join(format!("varnisher-review-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let album = root.join("library/Album");
        fs::create_dir_all(&album).unwrap();
        for (title, artist) in [("One", "Metallica"), ("Battery", "Someone")] {
            let file = album.join(format!("Metallica - {title}.mp3"));
            fs::write(&file, b"").unwrap();
            set_title_to(&file, &format!("Metallica - {title}")).unwrap();
            set_artist_to(&file, artist).unwrap();
        }

        let global = GlobalSettings {
            destination_folder: root.join("out").to_string_lossy().into_owned(),
            plugins: ["album_tagging", "track_sorting", "name_shortening"]
                .map(|name| PluginConfig {
                    name: name.to_owned(),
                    enabled: true,
                    options: vec![],
                })
                .to_vec(),
            noise_words: default_noise_words(),
            tag_rules: vec![],
            genre_min_votes: 1,
        };
        let calculate = |existing_plan| {
            calculate_plan_impl(CalculatePlanRequest {
                source_folder: root.join("library"),
                global: global.clone(),
                overrides: HashMap::new(),
                existing_plan,
            })
            .unwrap()
        };

        let mut plan = calculate(None);
        let sub = plan.subfolders.values_mut().next().unwrap();
        assert_eq!(sub.conflicts.len(), 1);
        sub.artist = "Metallica".to_owned();
        sub.album = "Album".to_owned();
        sub.tracks =
            remove_artist_from_tracks(sub.artist.clone(), sub.tracks.clone(), global.clone());

        // Recalculating must not bring the artist back
        let plan = calculate(Some(plan));
        let tracks = plan.subfolders.values().next().unwrap().tracks.clone();
        execute_plan_impl(
            ExecutePlanRequest {
                source_folder: root.join("library"),
                global: global.clone(),
                overrides: HashMap::new(),
                plan,
                official_videos_file: String::new(),
            },
            |_| {},
        )
        .unwrap();

        for track in tracks {
            assert!(["One", "Battery"].contains(&track.title.as_str()));
            let copy = root.join("out").join(&track.target_relative_path);
            assert!(copy.ends_with(format!("T{:03}-{}.mp3", track.track_number, track.title)));
            assert_eq!(get_title_from(&copy).unwrap(), track.title);
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn known_artist_and_noise_are_removed_without_a_review() {
        let root = std::env::temp_dir().join(format!("varnisher-names-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("SOAD rip");
        fs::create_dir_all(&dir).unwrap();
        let name = "System Of A Down - Hypnotize (Official HD Video)";
        let file = dir.join(format!("{name}.mp3"));
        fs::write(&file, b"").unwrap();
        set_title_to(&file, name).unwrap();
        set_artist_to(&file, "System Of A Down").unwrap();
        set_id3_album_name_to(&file, "Hypnotize").unwrap();

        let calculate = |existing_plan| {
            let plan = calculate_plan_impl(CalculatePlanRequest {
                source_folder: root.clone(),
                global: GlobalSettings {
                    destination_folder: String::new(),
                    plugins: ["album_tagging", "track_sorting", "name_shortening"]
                        .map(|name| PluginConfig {
                            name: name.to_owned(),
                            enabled: true,
                            options: vec![],
                        })
                        .to_vec(),
                    noise_words: default_noise_words(),
                    tag_rules: vec![],
                    genre_min_votes: 1,
                },
                overrides: HashMap::new(),
                existing_plan,
            });
            plan.unwrap()
        };

        let mut plan = calculate(None);
        let sub = plan.subfolders.values_mut().next().unwrap();
        assert!(!sub.needs_review);
        assert_eq!(sub.tracks[0].title, "Hypnotize");
        assert_eq!(
            sub.tracks[0].target_relative_path,
            "SOAD rip/T001-Hypnotize.mp3"
        );

        // What the user typed wins over the cleanup
        sub.tracks[0].title = name.to_owned();
        sub.tracks[0].title_edited = true;
        let plan = calculate(Some(plan));
        assert_eq!(
            plan.subfolders.values().next().unwrap().tracks[0].title,
            name
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_folders_without_any_album_tag_are_looked_up() {
        let root = std::env::temp_dir().join(format!("varnisher-lookup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (folder, album) in [("With", Some("Album")), ("Without", None)] {
            let file = root.join(folder).join("Song.mp3");
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, b"").unwrap();
            set_artist_to(&file, "Band").unwrap();
            if let Some(album) = album {
                set_id3_album_name_to(&file, album).unwrap();
            }
        }
        let needing_lookup = |enabled: &[&str]| -> Vec<String> {
            let plan = calculate_plan_impl(CalculatePlanRequest {
                source_folder: root.clone(),
                global: GlobalSettings {
                    destination_folder: String::new(),
                    plugins: enabled
                        .iter()
                        .map(|name| PluginConfig {
                            name: name.to_string(),
                            enabled: true,
                            options: vec![],
                        })
                        .collect(),
                    noise_words: vec![],
                    tag_rules: vec![],
                    genre_min_votes: 1,
                },
                overrides: HashMap::new(),
                existing_plan: None,
            });
            let subfolders = plan.unwrap().subfolders.into_values();
            subfolders
                .filter(|s| s.needs_lookup)
                .map(|s| s.name)
                .collect()
        };
        assert_eq!(
            needing_lookup(&["album_tagging", "album_lookup"]),
            ["Without"]
        );
        assert!(needing_lookup(&["album_tagging"]).is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn importing_gives_all_tracks_the_chosen_cover() {
        use music_varnisher::backend::cover::test_image;
        use music_varnisher::backend::id3_wrapper::read_cover_data;
        let root = std::env::temp_dir().join(format!("varnisher-covers-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("library/Folder");
        fs::create_dir_all(&dir).unwrap();
        for name in ["A.mp3", "B.mp3"] {
            let file = dir.join(name);
            fs::write(&file, b"audio").unwrap();
            set_artist_to(&file, "Band").unwrap();
            set_id3_album_name_to(&file, "Album").unwrap();
        }
        fs::write(dir.join("cover.jpg"), test_image(4)).unwrap();
        let global = GlobalSettings {
            destination_folder: root.join("out").to_string_lossy().into_owned(),
            plugins: ["album_tagging", "track_sorting", "cover_art"]
                .map(|name| PluginConfig {
                    name: name.to_owned(),
                    enabled: true,
                    options: vec![],
                })
                .to_vec(),
            noise_words: vec![],
            tag_rules: vec![],
            genre_min_votes: 1,
        };
        let execute = || {
            let plan = calculate_plan_impl(CalculatePlanRequest {
                source_folder: root.join("library"),
                global: global.clone(),
                overrides: HashMap::new(),
                existing_plan: None,
            })
            .unwrap();
            move |global: &GlobalSettings| {
                execute_plan_impl(
                    ExecutePlanRequest {
                        source_folder: plan.source_folder.clone(),
                        global: global.clone(),
                        overrides: HashMap::new(),
                        plan: plan.clone(),
                        official_videos_file: String::new(),
                    },
                    |_| {},
                )
            }
        };

        let run = execute();
        fs::write(dir.join("cover.jpg"), test_image(5)).unwrap();
        assert!(run(&global).is_err(), "not the image that was shown");
        assert!(!root.join("out").exists());

        execute()(&global).unwrap();
        let album = root.join("out/Folder");
        let copies: Vec<PathBuf> = fs::read_dir(&album)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(copies.len(), 2, "no image file is written");
        for copy in copies {
            assert_eq!(read_cover_data(&copy).unwrap(), Some(test_image(5)));
            assert!(fs::read(&copy).unwrap().ends_with(b"audio"));
        }
        assert_eq!(read_cover_data(&dir.join("A.mp3")).unwrap(), None);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn importing_removes_unwanted_tags_and_writes_genres() {
        use id3::{TagLike, Version, frame::Comment};
        use music_varnisher::backend::tag_rules::TagRule;
        let root =
            std::env::temp_dir().join(format!("varnisher-import-unwanted-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("library/Folder");
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("A.mp3");
        // An ID3v1 tag at the end, as downloaders leave it
        let mut bytes = b"audio".to_vec();
        bytes.extend(b"TAG");
        bytes.resize(bytes.len() + 125, 0);
        fs::write(&source, &bytes).unwrap();
        let mut tag = id3::Tag::new();
        tag.set_artist("Band");
        tag.set_album("Album");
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
        let plugins = ["album_tagging", "track_sorting", "genre_lookup"].map(|name| PluginConfig {
            name: name.to_owned(),
            enabled: true,
            options: vec![],
        });
        let mut global = GlobalSettings {
            destination_folder: root.join("out").to_string_lossy().into_owned(),
            plugins: plugins.to_vec(),
            noise_words: vec![],
            tag_rules: vec![rule("COMM", "youtube"), rule("ID3v1", "")],
            genre_min_votes: 1,
        };
        let calculate = |global: &GlobalSettings| {
            calculate_plan_impl(CalculatePlanRequest {
                source_folder: root.join("library"),
                global: global.clone(),
                overrides: HashMap::new(),
                existing_plan: None,
            })
        };
        let mut plan = calculate(&global).unwrap();
        // As the UI fills them in after the lookup
        for sub in plan.subfolders.values_mut() {
            sub.genres = vec!["jazz".to_owned(), "cool jazz".to_owned()];
        }
        let sub = plan.subfolders.values().next().unwrap();
        let counts: Vec<(&str, usize)> = sub
            .unwanted_tags
            .iter()
            .map(|u| (u.tag.as_str(), u.songs))
            .collect();
        assert_eq!(counts, [("COMM", 1), ("ID3v1", 1)]);

        execute_plan_impl(
            ExecutePlanRequest {
                source_folder: plan.source_folder.clone(),
                global: global.clone(),
                overrides: HashMap::new(),
                plan: plan.clone(),
                official_videos_file: String::new(),
            },
            |_| {},
        )
        .unwrap();
        let copy = root.join("out").join(&sub.tracks[0].target_relative_path);
        let copied = read_track_tags(&copy).unwrap();
        let labels: Vec<String> = copied.frames.iter().map(|(k, _)| k.label()).collect();
        assert_eq!(
            labels
                .iter()
                .filter(|l| *l == "COMM" || *l == "ID3v1")
                .count(),
            0
        );
        assert_eq!(copied.artist.as_deref(), Some("Band"));
        assert_eq!(copied.genres, ["jazz", "cool jazz"]);
        assert!(fs::read(&copy).unwrap().ends_with(b"audio"));
        assert_eq!(
            fs::read(&source).unwrap(),
            before,
            "the source is not changed"
        );

        global.tag_rules = vec![rule("APIC", "")];
        assert!(calculate(&global).unwrap_err().to_string().contains("APIC"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn importing_writes_the_measured_volume() {
        use music_varnisher::backend::loudness::{MeasuredFile, ReplayGain};
        let root =
            std::env::temp_dir().join(format!("varnisher-import-gain-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("library/Folder");
        fs::create_dir_all(&dir).unwrap();
        let old = ReplayGain {
            gain_hundredths: 100,
            peak_millionths: 500_000,
        };
        for (name, gain) in [("A.mp3", None), ("B.mp3", Some(old))] {
            fs::write(dir.join(name), b"audio").unwrap();
            let tags = TagChanges {
                artist: Some("Band".to_owned()),
                album: Some("Album".to_owned()),
                album_gain: gain,
                ..Default::default()
            };
            write_tag_changes(&dir.join(name), &tags).unwrap();
        }
        let plugins = [
            "album_tagging",
            "track_sorting",
            "volume_normalisation",
            "track_volume",
        ]
        .map(|name| PluginConfig {
            name: name.to_owned(),
            enabled: true,
            options: vec![],
        });
        let global = GlobalSettings {
            destination_folder: root.join("out").to_string_lossy().into_owned(),
            plugins: plugins.to_vec(),
            noise_words: vec![],
            tag_rules: vec![],
            genre_min_votes: 1,
        };
        let calculate = |existing_plan: Option<Plan>| {
            calculate_plan_impl(CalculatePlanRequest {
                source_folder: root.join("library"),
                global: global.clone(),
                overrides: HashMap::new(),
                existing_plan,
            })
            .unwrap()
        };
        let mut plan = calculate(None);
        let sub = plan.subfolders.values_mut().next().unwrap();
        assert!(sub.needs_volume && sub.measured_gain.is_none());
        let gain = ReplayGain {
            gain_hundredths: -652,
            peak_millionths: 988_312,
        };
        let measure = || MeasuredGain {
            gain,
            files: ["A.mp3", "B.mp3"]
                .map(|f| MeasuredFile::read(&dir, f).unwrap())
                .into(),
            tracks: vec![Some(old), None],
        };
        sub.measured_gain = Some(measure());
        // Kept while the songs are unchanged
        let plan = calculate(Some(plan));
        let sub = plan.subfolders.values().next().unwrap();
        assert_eq!(sub.measured_gain, Some(measure()));

        let execute = |plan: &Plan| {
            let req = ExecutePlanRequest {
                source_folder: plan.source_folder.clone(),
                global: global.clone(),
                overrides: HashMap::new(),
                plan: plan.clone(),
                official_videos_file: String::new(),
            };
            execute_plan_impl(req, |_| {})
        };
        let file = fs::File::options()
            .write(true)
            .open(dir.join("A.mp3"))
            .unwrap();
        file.set_modified(std::time::SystemTime::UNIX_EPOCH)
            .unwrap();
        assert!(execute(&plan).unwrap_err().id == "backend.error.songsChanged");
        assert!(!root.join("out").exists());
        assert_eq!(
            calculate(Some(plan.clone()))
                .subfolders
                .values()
                .next()
                .unwrap()
                .measured_gain,
            None
        );

        let mut plan = plan;
        plan.subfolders.values_mut().next().unwrap().measured_gain = Some(measure());
        execute(&plan).unwrap();
        for track in &plan.subfolders.values().next().unwrap().tracks {
            let copy = root.join("out").join(&track.target_relative_path);
            let tags = read_track_tags(&copy).unwrap();
            // B.mp3 was silent, so it has no gain of its own
            let track_gain = (track.source_file == "A.mp3").then_some(100);
            assert_eq!((tags.album_gain, tags.track_gain), (Some(-652), track_gain));
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn importing_writes_better_lyrics() {
        use music_varnisher::backend::lyrics::{Lyrics, describe_lyrics_file};
        let root =
            std::env::temp_dir().join(format!("varnisher-import-lrc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("library/Folder");
        fs::create_dir_all(&dir).unwrap();
        for (name, lyrics) in [("A.mp3", "Old"), ("B.mp3", "[00:01.00]Old")] {
            fs::write(dir.join(name), b"audio").unwrap();
            let tags = TagChanges {
                artist: Some("Band".to_owned()),
                album: Some("Album".to_owned()),
                lyrics: Lyrics::parse(lyrics),
                ..Default::default()
            };
            write_tag_changes(&dir.join(name), &tags).unwrap();
        }
        let plugins =
            ["album_tagging", "track_sorting", "lyrics_lookup"].map(|name| PluginConfig {
                name: name.to_owned(),
                enabled: true,
                options: vec![],
            });
        let global = GlobalSettings {
            destination_folder: root.join("out").to_string_lossy().into_owned(),
            plugins: plugins.to_vec(),
            noise_words: vec![],
            tag_rules: vec![],
            genre_min_votes: 1,
        };
        let mut plan = calculate_plan_impl(CalculatePlanRequest {
            source_folder: root.join("library"),
            global: global.clone(),
            overrides: HashMap::new(),
            existing_plan: None,
        })
        .unwrap();
        let found = root.join("found.lrc");
        fs::write(&found, "[00:02.00]New").unwrap();
        let sub = plan.subfolders.values_mut().next().unwrap();
        assert!(!sub.needs_review);
        for track in &mut sub.tracks {
            track.lyrics = Some(describe_lyrics_file(&found).unwrap());
        }
        let execute = || {
            let req = ExecutePlanRequest {
                source_folder: plan.source_folder.clone(),
                global: global.clone(),
                overrides: HashMap::new(),
                plan: plan.clone(),
                official_videos_file: String::new(),
            };
            execute_plan_impl(req, |_| {})
        };
        fs::write(&found, "[00:02.00]Changed").unwrap();
        assert!(execute().is_err());
        assert!(!root.join("out").exists());

        fs::write(&found, "[00:02.00]New").unwrap();
        execute().unwrap();
        for track in &plan.subfolders.values().next().unwrap().tracks {
            let copy = fs::read(root.join("out").join(&track.target_relative_path)).unwrap();
            let has = |text: &[u8]| copy.windows(text.len()).any(|w| w == text);
            let was_plain = track.source_file == "A.mp3";
            assert_eq!((has(b"New"), has(b"Old")), (was_plain, !was_plain));
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn importing_lists_official_videos() {
        let root = std::env::temp_dir().join(format!("varnisher-videos-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("library/Folder");
        fs::create_dir_all(&dir).unwrap();
        for name in ["A (Official Video).mp3", "B.mp3"] {
            let file = dir.join(name);
            fs::write(&file, b"").unwrap();
            set_artist_to(&file, "Band").unwrap();
            set_id3_album_name_to(&file, "Album").unwrap();
        }
        let global = GlobalSettings {
            destination_folder: root.join("out").to_string_lossy().into_owned(),
            plugins: ["album_tagging", "track_sorting", "name_shortening"]
                .map(|name| PluginConfig {
                    name: name.to_owned(),
                    enabled: true,
                    options: vec![],
                })
                .to_vec(),
            noise_words: vec!["video".to_owned()],
            tag_rules: vec![],
            genre_min_votes: 1,
        };
        let plan = calculate_plan_impl(CalculatePlanRequest {
            source_folder: root.join("library"),
            global: global.clone(),
            overrides: HashMap::new(),
            existing_plan: None,
        })
        .unwrap();
        let list_file = root.join("videos.json");
        let message = execute_plan_impl(
            ExecutePlanRequest {
                source_folder: root.join("library"),
                global,
                overrides: HashMap::new(),
                plan,
                official_videos_file: list_file.to_string_lossy().into_owned(),
            },
            |_| {},
        )
        .unwrap();
        assert!(
            message
                .to_string()
                .contains("backend.done.videos (count: 1"),
            "{message}"
        );
        let list: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&list_file).unwrap()).unwrap();
        let tracks = list["tracks"].as_array().unwrap();
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0]["title"], "A");
        assert_eq!(tracks[0]["artist"], "Band");
        assert_eq!(tracks[0]["originalFileName"], "A (Official Video).mp3");
        assert!(Path::new(tracks[0]["file"].as_str().unwrap()).is_file());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn importing_can_sort_into_artist_folders() {
        let root = std::env::temp_dir().join(format!("varnisher-sort-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let add = |folder: &str, artist: &str, album: Option<&str>| {
            let dir = root.join("library").join(folder);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("A.mp3"), b"audio").unwrap();
            let tags = TagChanges {
                artist: Some(artist.to_owned()),
                album: album.map(str::to_owned),
                ..Default::default()
            };
            write_tag_changes(&dir.join("A.mp3"), &tags).unwrap();
        };
        add("One", "AC/DC", Some("Live"));
        add("Mix", "Band", None);
        let plugins = ["album_tagging", "track_sorting", "artist_album_folders"];
        let global = GlobalSettings {
            destination_folder: root.join("out").to_string_lossy().into_owned(),
            plugins: plugins
                .map(|name| PluginConfig {
                    name: name.to_owned(),
                    enabled: true,
                    options: vec![],
                })
                .to_vec(),
            noise_words: vec![],
            tag_rules: vec![],
            genre_min_votes: 1,
        };
        let import = || {
            let plan = calculate_plan_impl(CalculatePlanRequest {
                source_folder: root.join("library"),
                global: global.clone(),
                overrides: HashMap::new(),
                existing_plan: None,
            })
            .unwrap();
            let planned: Vec<PathBuf> = plan
                .subfolders
                .values()
                .map(|s| root.join("out").join(&s.tracks[0].target_relative_path))
                .collect();
            let req = ExecutePlanRequest {
                source_folder: plan.source_folder.clone(),
                global: global.clone(),
                overrides: HashMap::new(),
                plan,
                official_videos_file: String::new(),
            };
            execute_plan_impl(req, |_| {}).map(|_| planned)
        };
        for path in import().unwrap() {
            assert!(path.is_file(), "{path:?}");
        }
        assert!(root.join("out/AC_DC/Live/T001-A.mp3").is_file());
        assert!(root.join("out/Mix/T001-A.mp3").is_file());

        // The same album twice, only the case differs
        fs::remove_dir_all(root.join("out")).unwrap();
        add("Two", "ac/dc", Some("LIVE"));
        assert!(import().unwrap_err().to_string().contains("sameFolder"));
        assert!(!root.join("out").exists());
        fs::remove_dir_all(&root).unwrap();
    }
}
