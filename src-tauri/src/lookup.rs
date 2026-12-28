//! Looks up one album, its cover or its lyrics online. The UI asks for them one by one in the background,
//! so it can show the results as they arrive and stop at any time.

use crate::missing::{has_own_genres, missing_list_path};
use crate::types::{
    AlbumLookup, AlbumLookupRequest, CoverLookup, CoverLookupRequest, GenreLookup,
    GenreLookupRequest, LyricsLookup, LyricsLookupRequest, SearchedSong, SongOutcome,
};
use music_varnisher::actions::album_tagger::get_track_queries;
use music_varnisher::actions::cover_art::option_from_image;
use music_varnisher::backend::album_cache::find_album_cached;
use music_varnisher::backend::album_lookup::{LookupError, MusicCatalog};
use music_varnisher::backend::cover::CoverSource;
use music_varnisher::backend::cover_lookup::find_cover_cached;
use music_varnisher::backend::duration::read_duration_seconds;
use music_varnisher::backend::genre_lookup::find_genres_cached;
use music_varnisher::backend::lrclib::Lrclib;
use music_varnisher::backend::lyrics::LyricsState;
use music_varnisher::backend::lyrics_lookup::{
    LyricsAnswer, LyricsCatalog, SongQuery, find_lyrics_cached,
};
use music_varnisher::backend::musicbrainz::MusicBrainz;
use music_varnisher::message::{Message, raw};
use music_varnisher::msg;
use music_varnisher::paths::{expand_tilde, get_only_audio_files, is_folder_path, is_plain_name};
use std::collections::BTreeMap;

#[tauri::command]
pub async fn look_up_album(req: AlbumLookupRequest) -> Result<AlbumLookup, Message> {
    tauri::async_runtime::spawn_blocking(move || look_up_album_impl(req, &MusicBrainz))
        .await
        .map_err(|e| msg!("backend.error.crashed", reason = raw(e)))?
}

fn look_up_album_impl(
    req: AlbumLookupRequest,
    catalog: &dyn MusicCatalog,
) -> Result<AlbumLookup, Message> {
    let dir = expand_tilde(&req.parent_folder).join(&req.folder);
    if !is_folder_path(&req.folder) || !dir.is_dir() {
        return Err(msg!("backend.error.invalidFolder", path = &dir));
    }
    let files = get_only_audio_files(&dir);
    let result = find_album_cached(
        catalog,
        &expand_tilde(&req.cache_file),
        &get_track_queries(&files),
        files.len(),
    );
    let service_failed = matches!(result.album, Err(LookupError::Catalog(_)));
    let (album, message) = match result.album {
        Ok(album) => (Some(album), None),
        Err(e) => (None, Some(e.into_message())),
    };
    Ok(AlbumLookup {
        album,
        message,
        service_failed,
        cache_problem: result.cache_problem,
    })
}

#[tauri::command]
pub async fn look_up_cover(req: CoverLookupRequest) -> Result<CoverLookup, Message> {
    tauri::async_runtime::spawn_blocking(move || {
        let cache_dir = expand_tilde(&req.cache_file).with_file_name("covers");
        let found = find_cover_cached(&MusicBrainz, &cache_dir, &req.artist, &req.album, req.retry);
        let service_failed = matches!(found, Err(LookupError::Catalog(_)));
        let cover = found.map_err(LookupError::into_message).and_then(|path| {
            let mut cover = option_from_image(&path)?;
            cover.source = CoverSource::Download { path };
            Ok(cover)
        });
        let (cover, message) = match cover {
            Ok(cover) => (Some(cover), None),
            Err(e) => (None, Some(e)),
        };
        CoverLookup {
            cover,
            message,
            service_failed,
        }
    })
    .await
    .map_err(|e| msg!("backend.error.crashed", reason = raw(e)))
}

#[tauri::command]
pub async fn look_up_genres(
    app: tauri::AppHandle,
    req: GenreLookupRequest,
) -> Result<GenreLookup, Message> {
    let missing_file = missing_list_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let folder = expand_tilde(req.parent_folder.trim()).join(&req.folder);
        if has_own_genres(&missing_file, &folder) {
            return GenreLookup {
                genres: Vec::new(),
                from_artist: false,
                is_own: true,
                message: Some(msg!("backend.missing.ownGenres")),
                service_failed: false,
            };
        }
        let cache_dir = expand_tilde(&req.cache_file).with_file_name("genres");
        let genre_backend = &MusicBrainz;
        let found = find_genres_cached(
            genre_backend,
            &cache_dir,
            &req.artist,
            &req.album,
            req.min_votes,
        );
        let service_failed = matches!(found, Err(LookupError::Catalog(_)));
        match found {
            Ok(found) => GenreLookup {
                genres: found.genres,
                from_artist: found.from_artist,
                is_own: false,
                message: None,
                service_failed,
            },
            Err(e) => GenreLookup {
                genres: Vec::new(),
                from_artist: false,
                is_own: false,
                message: Some(e.into_message()),
                service_failed,
            },
        }
    })
    .await
    .map_err(|e| msg!("backend.error.crashed", reason = raw(e)))
}

#[tauri::command]
pub async fn look_up_lyrics(req: LyricsLookupRequest) -> Result<LyricsLookup, Message> {
    tauri::async_runtime::spawn_blocking(move || look_up_lyrics_impl(req, &Lrclib))
        .await
        .map_err(|e| msg!("backend.error.crashed", reason = raw(e)))?
}

fn look_up_lyrics_impl(
    req: LyricsLookupRequest,
    catalog: &dyn LyricsCatalog,
) -> Result<LyricsLookup, Message> {
    let dir = expand_tilde(&req.parent_folder).join(&req.folder);
    if !is_folder_path(&req.folder) || !dir.is_dir() {
        return Err(msg!("backend.error.invalidFolder", path = &dir));
    }
    let cache_dir = expand_tilde(&req.cache_file).with_file_name("lyrics");

    let mut found = BTreeMap::new();
    let mut songs = Vec::new();
    let (mut timed, mut plain, mut instrumental, mut missing) = (0usize, 0usize, 0usize, 0usize);
    let mut error = None;
    for track in req.tracks {
        if !is_plain_name(&track.file) {
            return Err(msg!("backend.error.invalidFileName", file = track.file));
        }
        let song = SongQuery {
            seconds: read_duration_seconds(&dir.join(&track.file)),
            artist: track.artist.clone(),
            title: track.title.clone(),
            album: track.album.clone(),
        };
        let file = track.file.clone();
        let outcome = match find_lyrics_cached(catalog, &cache_dir, &song) {
            Ok(LyricsAnswer::Found(lyrics)) => {
                let is_timed = lyrics.state == LyricsState::Timed;
                found.insert(file.clone(), lyrics);
                if is_timed {
                    timed += 1;
                    SongOutcome::Found
                } else {
                    plain += 1;
                    SongOutcome::Plain
                }
            }
            Ok(LyricsAnswer::Instrumental) => {
                instrumental += 1;
                SongOutcome::Found
            }
            Ok(LyricsAnswer::NotFound) | Err(LookupError::NoMatch(_)) => {
                missing += 1;
                SongOutcome::Missing
            }
            // The other tracks would most likely fail as well
            Err(LookupError::Catalog(e)) => {
                error = Some(e);
                break;
            }
        };
        songs.push(SearchedSong {
            file,
            artist: track.artist,
            title: track.title,
            album: track.album,
            outcome,
        });
    }

    let counts = [
        (timed, msg!("backend.lyrics.timed", count = timed)),
        (plain, msg!("backend.lyrics.plain", count = plain)),
        (
            instrumental,
            msg!("backend.lyrics.instrumental", count = instrumental),
        ),
        (missing, msg!("backend.lyrics.notFound", count = missing)),
    ];
    let mut parts: Vec<Message> = counts
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(_, message)| message)
        .collect();
    let service_failed = error.is_some();
    parts.extend(error);
    Ok(LyricsLookup {
        found,
        songs,
        message: msg!("backend.lyrics.summary", parts = parts),
        service_failed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use music_varnisher::actions::library_repair::LyricsQuery;
    use music_varnisher::backend::album_lookup::ErrorType;
    use music_varnisher::backend::lyrics_lookup::SongLyrics;

    struct Catalog;

    impl LyricsCatalog for Catalog {
        fn find_exact(&self, _: &SongQuery) -> Result<Option<SongLyrics>, ErrorType> {
            unreachable!("the files have no length")
        }
        fn search(&self, song: &SongQuery) -> Result<Vec<SongLyrics>, ErrorType> {
            if song.title == "Offline" {
                return Err("offline".into());
            }
            Ok(vec![SongLyrics {
                artist: song.artist.clone(),
                title: "One".to_owned(),
                plain: Some("Words".to_owned()),
                ..Default::default()
            }])
        }
    }

    #[test]
    fn lyrics_found_before_a_failure_are_kept() {
        let root =
            std::env::temp_dir().join(format!("varnisher-look-up-lyrics-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Folder")).unwrap();
        let look_up = |titles: &[&str]| {
            let track = |title: &&str| LyricsQuery {
                file: format!("{title}.mp3"),
                artist: "Band".to_owned(),
                title: title.to_string(),
                album: None,
            };
            let req = LyricsLookupRequest {
                parent_folder: root.to_string_lossy().into_owned(),
                folder: "Folder".to_owned(),
                tracks: titles.iter().map(track).collect(),
                cache_file: root.join("albums.json").to_string_lossy().into_owned(),
            };
            let answer = look_up_lyrics_impl(req, &Catalog).unwrap();
            let files: Vec<String> = answer.found.into_keys().collect();
            let searched: Vec<SongOutcome> = answer.songs.iter().map(|s| s.outcome).collect();
            let expected: &[SongOutcome] = match answer.service_failed {
                true => &[SongOutcome::Plain],
                false => &[SongOutcome::Plain, SongOutcome::Missing],
            };
            assert_eq!(searched, expected);
            (files, answer.message, answer.service_failed)
        };
        let one = || vec!["One.mp3".to_owned()];
        let plain = || msg!("backend.lyrics.plain", count = 1usize);
        let summary = |second| msg!("backend.lyrics.summary", parts = vec![plain(), second]);
        assert_eq!(
            look_up(&["One", "Two"]),
            (
                one(),
                summary(msg!("backend.lyrics.notFound", count = 1usize)),
                false
            )
        );
        assert_eq!(
            look_up(&["One", "Offline", "Two"]),
            (one(), summary(msg!("backend.text", text = "offline")), true)
        );
        std::fs::remove_dir_all(&root).unwrap();
    }
}
