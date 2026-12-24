//! Decides which cover the tracks of a folder should share. Nothing is written here.

use std::{io, path::Path};

use serde::{Deserialize, Serialize};

use crate::backend::cover::{
    CoverInfo, CoverRef, CoverSource, describe_cover, find_folder_images, load_cover, read_image,
};
use crate::{message::Message, msg};

/// With fewer tracks, all of them being different doesn't say much.
const MIN_TRACKS_OF_PLAYLIST: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CoverState {
    /// All tracks have the same one
    Same,
    /// Some or all tracks have none, and it is clear which one they should get
    Incomplete,
    Different,
    /// Every track has its own, so none of them fits the others
    Playlist,
    /// There is none anywhere
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CoverChoice {
    /// The tracks keep what they have
    Keep,
    Use(CoverRef),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverOption {
    pub id: String,
    pub source: CoverSource,
    /// How many tracks have it already
    pub track_count: usize,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverReport {
    pub state: CoverState,
    pub options: Vec<CoverOption>,
    pub chosen: Option<CoverRef>,
    /// The user decided to not change anything
    pub is_kept: bool,
    pub needs_choice: bool,
    /// Why the choice of the user can't be used
    pub problem: Option<Message>,
}

fn to_option(info: &CoverInfo, source: CoverSource, track_count: usize) -> Option<CoverOption> {
    let (width, height) = info.size?;
    Some(CoverOption {
        id: info.id.clone(),
        source,
        track_count,
        width,
        height,
    })
}

impl CoverOption {
    fn to_ref(&self) -> CoverRef {
        CoverRef {
            id: self.id.clone(),
            source: self.source.clone(),
        }
    }
}

/// An image from anywhere on the computer.
pub fn option_from_image(path: &Path) -> Result<CoverOption, Message> {
    let info = describe_cover(&read_image(path)?.data);
    let source = CoverSource::Image {
        path: path.to_owned(),
    };
    to_option(&info, source, 0).ok_or_else(|| {
        msg!(
            "backend.reason.cannotUse",
            path = path,
            reason = msg!("backend.reason.notAnImage")
        )
    })
}

/// `tracks` are the file names with their current covers. `online` is one that was downloaded.
/// It is chosen by default only if there is no other cover, otherwise it is just offered, also
/// when all tracks already share a cover.
///
/// Images of the folder come first, but are only chosen by default if there is nothing else.
/// Otherwise the cover that most tracks have is chosen, except in a playlist, where the cover
/// of a single song says nothing about the others.
pub fn check_covers(
    dir: &Path,
    tracks: &[(&str, Option<&CoverInfo>)],
    is_playlist: bool,
    choice: Option<&CoverChoice>,
    online: Option<&CoverOption>,
) -> io::Result<CoverReport> {
    // Most used first, otherwise in the order of the tracks
    let mut covers: Vec<(&CoverInfo, &str, usize)> = Vec::new();
    for (file, cover) in tracks {
        let Some(cover) = cover else { continue };
        match covers.iter_mut().find(|(info, _, _)| info.id == cover.id) {
            Some((_, _, count)) => *count += 1,
            None => covers.push((cover, file, 1)),
        }
    }
    covers.sort_by_key(|(_, _, count)| std::cmp::Reverse(*count));
    let with_cover: usize = covers.iter().map(|(_, _, count)| count).sum();

    let mut report = CoverReport {
        state: CoverState::Same,
        options: Vec::new(),
        chosen: None,
        is_kept: false,
        needs_choice: false,
        problem: None,
    };
    let is_same = covers.len() == 1 && with_cover == tracks.len();
    let is_online_new = online.is_some_and(|o| !covers.iter().any(|(c, _, _)| c.id == o.id));
    if tracks.is_empty() || (is_same && !is_online_new) {
        return Ok(report);
    }

    let from_tracks = covers.iter().filter_map(|(info, file, count)| {
        let file = file.to_string();
        to_option(info, CoverSource::Track { file }, *count)
    });
    let mut from_folder: Vec<CoverOption> = Vec::new();
    for (file, info) in find_folder_images(dir)? {
        let is_known = covers.iter().any(|(c, _, _)| c.id == info.id)
            || from_folder.iter().any(|o| o.id == info.id);
        if !is_known {
            from_folder.extend(to_option(&info, CoverSource::Folder { file }, 0));
        }
    }

    let all_different = with_cover >= MIN_TRACKS_OF_PLAYLIST && covers.len() == with_cover;
    // Used without asking, as there is nothing else
    let is_only_image = covers.is_empty() && from_folder.len() == 1;
    report.state = match (covers.len(), from_folder.len()) {
        _ if is_same => CoverState::Same,
        (0, 0) => CoverState::Missing,
        (0, 1) | (1, _) => CoverState::Incomplete,
        (0, _) => CoverState::Different,
        _ if is_playlist || all_different => CoverState::Playlist,
        _ => CoverState::Different,
    };
    let online = online.filter(|o| is_online_new && !from_folder.iter().any(|f| f.id == o.id));
    report.options = match report.state {
        CoverState::Missing => online.cloned().into_iter().collect(),
        // Images for the whole album first, then the ones of single tracks
        _ => from_folder
            .into_iter()
            .chain(online.cloned())
            .chain(from_tracks)
            .collect(),
    };

    match choice {
        Some(CoverChoice::Keep) => report.is_kept = true,
        Some(CoverChoice::Use(cover)) => match load_cover(dir, cover) {
            Ok(loaded) => {
                if !report.options.iter().any(|o| o.id == cover.id) {
                    let info = describe_cover(&loaded.data);
                    // First, as there can be a lot of others
                    let picked = to_option(&info, cover.source.clone(), 0);
                    report.options.splice(0..0, picked);
                }
                report.chosen = Some(cover.clone());
            }
            Err(e) => report.problem = Some(e),
        },
        None => {
            let default = match report.state {
                CoverState::Playlist => None,
                CoverState::Missing => report.options.first(),
                _ if is_only_image => report.options.first(),
                // The one that most tracks have
                _ => report
                    .options
                    .iter()
                    .find(|o| matches!(o.source, CoverSource::Track { .. })),
            };
            report.chosen = default.map(CoverOption::to_ref);
        }
    }
    let is_open = match report.state {
        CoverState::Different | CoverState::Playlist => true,
        CoverState::Missing => !report.options.is_empty(),
        CoverState::Same | CoverState::Incomplete => false,
    };
    report.needs_choice =
        report.problem.is_some() || (is_open && report.chosen.is_none() && !report.is_kept);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::cover::test_image;
    use std::{fs, path::PathBuf};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(test: &str, images: &[(&str, u8)]) -> Self {
            let name = format!("varnisher-cover-{test}-{}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            for (file, variant) in images {
                fs::write(dir.join(file), test_image(*variant)).unwrap();
            }
            Self(dir)
        }

        /// 0 is a track without a cover
        fn check(&self, covers: &[u8], choice: Option<&CoverChoice>) -> CoverReport {
            self.check_as(covers, choice, false, None)
        }

        fn check_as(
            &self,
            covers: &[u8],
            choice: Option<&CoverChoice>,
            is_playlist: bool,
            online: Option<&CoverOption>,
        ) -> CoverReport {
            let infos: Vec<_> = covers
                .iter()
                .map(|&c| (c > 0).then(|| describe_cover(&test_image(c))))
                .collect();
            let tracks: Vec<_> = infos.iter().map(|i| ("a.mp3", i.as_ref())).collect();
            check_covers(&self.0, &tracks, is_playlist, choice, online).unwrap()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn id(variant: u8) -> String {
        describe_cover(&test_image(variant)).id
    }

    fn ids(report: &CoverReport) -> Vec<String> {
        report.options.iter().map(|o| o.id.clone()).collect()
    }

    fn chosen(report: &CoverReport) -> Option<String> {
        report.chosen.as_ref().map(|c| c.id.clone())
    }

    #[test]
    fn same_covers_are_fine_whatever_is_in_the_folder() {
        let dir = TempDir::new("same", &[("cover.png", 9)]);
        let report = dir.check(&[1, 1], None);
        assert_eq!(report.state, CoverState::Same);
        assert!(report.options.is_empty() && !report.needs_choice);
    }

    #[test]
    fn clear_covers_are_filled_in() {
        let dir = TempDir::new("fill-track", &[("cover.png", 9)]);
        let report = dir.check(&[0, 1, 1], None);
        assert_eq!(report.state, CoverState::Incomplete);
        // The image of the folder is offered first, but not chosen
        assert_eq!(ids(&report), [id(9), id(1)]);
        assert_eq!(chosen(&report), Some(id(1)));
        assert!(!report.needs_choice);

        // Also if the extension is wrong, and the same image twice is only one
        let dir = TempDir::new("fill-folder", &[("Cover.JPG", 9), ("folder.png", 9)]);
        let report = dir.check(&[0, 0], None);
        assert_eq!(report.state, CoverState::Incomplete);
        assert_eq!(chosen(&report), Some(id(9)));
        assert!(!report.needs_choice);
        assert_eq!(chosen(&dir.check(&[0, 0], Some(&CoverChoice::Keep))), None);
    }

    #[test]
    fn most_used_cover_is_chosen_by_default() {
        let dir = TempDir::new("different", &[("cover.png", 9)]);
        let report = dir.check(&[1, 2, 2], None);
        assert_eq!(report.state, CoverState::Different);
        assert_eq!(ids(&report), [id(9), id(2), id(1)]);
        assert_eq!((chosen(&report), report.needs_choice), (Some(id(2)), false));

        let kept = dir.check(&[1, 2, 2], Some(&CoverChoice::Keep));
        assert!(kept.is_kept && !kept.needs_choice && kept.chosen.is_none());

        // Which of several images is the cover can't be told
        let dir = TempDir::new("two-images", &[("scan.png", 7), ("front.png", 9)]);
        let report = dir.check(&[0], None);
        assert_eq!(report.state, CoverState::Different);
        assert_eq!(ids(&report), [id(9), id(7)]);
        assert!(report.chosen.is_none() && report.needs_choice);
        let playlist = dir.check(&[1, 2, 3], None);
        assert_eq!(playlist.state, CoverState::Playlist);
        assert!(playlist.chosen.is_none() && playlist.needs_choice);
        assert_eq!(ids(&playlist), [id(9), id(7), id(1), id(2), id(3)]);
    }

    #[test]
    fn nothing_is_chosen_if_every_track_has_its_own() {
        let dir = TempDir::new("playlist", &[("me.png", 7)]);
        let report = dir.check(&[1, 2, 3, 0], None);
        assert_eq!(report.state, CoverState::Playlist);
        assert_eq!(ids(&report), [id(7), id(1), id(2), id(3)]);
        assert!(report.chosen.is_none() && report.needs_choice);
        assert_eq!(dir.check(&[1, 2], None).state, CoverState::Different);
        let marked = dir.check_as(&[1, 2, 2], None, true, None);
        assert_eq!(marked.state, CoverState::Playlist);
        assert!(marked.chosen.is_none() && marked.needs_choice);

        let path = dir.0.join("me.png");
        let own = CoverChoice::Use(option_from_image(&path).unwrap().to_ref());
        let report = dir.check(&[1, 2, 3], Some(&own));
        assert_eq!((chosen(&report), report.needs_choice), (Some(id(7)), false));
        assert_eq!(ids(&report), [id(7), id(1), id(2), id(3)]);

        // Replaced by another image since it was picked
        fs::write(&path, test_image(8)).unwrap();
        let report = dir.check(&[1, 2, 3], Some(&own));
        assert!(report.problem.is_some() && report.needs_choice && report.chosen.is_none());
    }

    #[test]
    fn downloaded_cover_is_only_used_if_there_is_none() {
        let dir = TempDir::new("missing", &[("cover.jpg", 0)]);
        fs::write(dir.0.join("cover.jpg"), b"not an image").unwrap();
        let report = dir.check(&[0, 0], None);
        assert_eq!(report.state, CoverState::Missing);
        assert!(!report.needs_choice);

        // Downloads are kept elsewhere
        let downloads = TempDir::new("downloads", &[("download.png", 5)]);
        let online = option_from_image(&downloads.0.join("download.png")).unwrap();
        let report = dir.check_as(&[0, 0], None, false, Some(&online));
        assert_eq!(ids(&report), [id(5)]);
        assert_eq!((chosen(&report), report.needs_choice), (Some(id(5)), false));
        // Otherwise it is offered after the images of the folder, but not chosen
        let report = dir.check_as(&[1, 0], None, false, Some(&online));
        assert_eq!(ids(&report), [id(5), id(1)]);
        assert_eq!(chosen(&report), Some(id(1)));
        let dir = TempDir::new("offered", &[("front.png", 9)]);
        let report = dir.check_as(&[1, 2, 2], None, false, Some(&online));
        assert_eq!(ids(&report), [id(9), id(5), id(2), id(1)]);
        assert_eq!(chosen(&report), Some(id(2)));

        // Also when the tracks share one, which they keep unless it is chosen
        let report = dir.check_as(&[1, 1], None, false, Some(&online));
        assert_eq!(report.state, CoverState::Same);
        assert_eq!(ids(&report), [id(9), id(5), id(1)]);
        assert_eq!((chosen(&report), report.needs_choice), (Some(id(1)), false));
        let choice = CoverChoice::Use(online.to_ref());
        let report = dir.check_as(&[1, 1], Some(&choice), false, Some(&online));
        assert_eq!(chosen(&report), Some(id(5)));
        // The same image as the tracks is nothing new
        let same = option_from_image(&dir.0.join("front.png")).unwrap();
        let report = dir.check_as(&[9, 9], None, false, Some(&same));
        assert!(report.options.is_empty());
    }
}
