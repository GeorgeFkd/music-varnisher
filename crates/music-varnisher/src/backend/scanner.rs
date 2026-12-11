use std::{fs, path::Path};

use serde::Serialize;

use crate::{actions::is_audio_and_supported, deterministic_folder_id};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderScanSummary {
    source_folder: String,
    total_mp3s: u32,
    subfolder_count: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubfolderConfig {
    id: String,
    name: String,
    mp3_count: u32,
}

impl Default for SubfolderConfig {
    fn default() -> Self {
        Self {
            id: "0".to_owned(),
            name: "".to_owned(),
            mp3_count: 0,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderScanResult {
    folders: Vec<SubfolderConfig>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderScan {
    summary: FolderScanSummary,
    result: FolderScanResult,
}

pub fn scan(dir: &Path) -> std::io::Result<FolderScan> {
    let mut total_mp3s = 0;
    let mut subfolder_count = 0;
    let mut mp3s_inside_folder = 0;
    let mut music_folders: Vec<SubfolderConfig> = vec![];
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            mp3s_inside_folder = 0;
            let mut res = SubfolderConfig::default();
            for inner in fs::read_dir(&path)? {
                let inner = inner?.path();
                if !inner.is_dir() {
                    let supported_audio = is_audio_and_supported(&inner);
                    if supported_audio {
                        mp3s_inside_folder += 1;
                    }
                } else {
                    println!("Skipping subfolders of subfolders");
                }
            }
            if mp3s_inside_folder > 0 {
                res.id = deterministic_folder_id(&path);
                res.mp3_count = mp3s_inside_folder;
                let name: String = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                res.name = name;
                music_folders.push(res);
                subfolder_count += 1;
                total_mp3s += mp3s_inside_folder;
            }
        }
    }
    music_folders.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(FolderScan {
        summary: FolderScanSummary {
            source_folder: dir.to_string_lossy().into_owned(),
            total_mp3s,
            subfolder_count,
        },
        result: FolderScanResult {
            folders: music_folders,
        },
    })
}
