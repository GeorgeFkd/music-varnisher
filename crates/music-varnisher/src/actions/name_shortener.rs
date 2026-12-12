use std::{fs::DirEntry, path::Path};

use crate::backend::id3_wrapper::get_artist_from;

const NOISE_TAGS: &[&str] = &[
    "official video",
    "official music video",
    "official audio",
    "official lyric video",
    "lyric video",
    "lyrics",
    "music video",
    "visualizer",
    "audio",
    "video",
    "hd",
    "4k",
    "hq",
    "mv",
    "explicit",
    "clean",
];

pub struct NameShortener;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFileName {
    pub source_file_name: String,
    pub dest_file_name: String,
}

impl NameShortener {
    pub fn plan(entries: &[DirEntry], artist: Option<&str>) -> Vec<PlannedFileName> {
        entries
            .iter()
            .map(|entry| {
                let source = entry.file_name().to_string_lossy().into_owned();
                PlannedFileName {
                    dest_file_name: clean_file_name(&source, artist),
                    source_file_name: source,
                }
            })
            .collect()
    }

    pub fn check(entries: &[DirEntry], artist: Option<&str>) -> Result<String, String> {
        let changes = Self::plan(entries, artist)
            .into_iter()
            .filter(|p| p.source_file_name != p.dest_file_name)
            .count();
        match changes {
            0 => Ok("Names already short.".to_owned()),
            n => Err(format!("{n} name(s) can be shortened.")),
        }
    }

    pub fn shorten(file_name: &str, artist: Option<&str>) -> String {
        clean_file_name(file_name, artist)
    }
}

fn strip_leading_track_num(input: &str) -> &str {
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 {
        return input;
    }

    let rest = &input[i..];
    let trimmed_start = rest.trim_start_matches(|c: char| !c.is_alphanumeric());
    if trimmed_start.len() < rest.len() {
        trimmed_start
    } else {
        input
    }
}

fn remove_ignore_case(haystack: &str, needle: &str) -> String {
    if needle.is_empty() {
        return haystack.to_string();
    }

    let lower_haystack = haystack.to_lowercase();
    let lower_needle = needle.to_lowercase();

    let mut result = String::new();
    let mut last_end = 0;

    for (start, _) in lower_haystack.match_indices(&lower_needle) {
        result.push_str(&haystack[last_end..start]);
        last_end = start + lower_needle.len();
    }
    result.push_str(&haystack[last_end..]);
    result
}

/// Cleans a file name but keeps its extension
pub fn clean_file_name(raw_filename: &str, artist: Option<&str>) -> String {
    let path = Path::new(raw_filename);
    match (
        path.file_stem().and_then(|s| s.to_str()),
        path.extension().and_then(|e| e.to_str()),
    ) {
        (Some(stem), Some(ext)) => format!("{}.{ext}", clean_stem(stem, artist)),
        _ => raw_filename.to_owned(),
    }
}

fn clean_stem(stem: &str, artist: Option<&str>) -> String {
    let without_num = strip_leading_track_num(stem);
    let mut s = remove_ignore_case(without_num, artist.unwrap_or("").trim());

    for tag in NOISE_TAGS {
        s = remove_ignore_case(&s, tag);
    }

    // Clean up leftover empty brackets and extra spaces/dashes
    let cleaned: String = s
        .replace("()", "")
        .replace("[]", "")
        .trim_matches(|c: char| matches!(c, ' ' | '-' | '_' | '.'))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    if cleaned.is_empty() {
        without_num.trim().to_string()
    } else {
        cleaned
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    //this will probably be implemented connecting it to an LLM.
    //One folder/album per LLM call to not be too wasteful.
    #[test]
    fn keeps_the_extension() {
        assert_eq!(
            clean_file_name(
                "Metallica Master of Puppets (Official Video).mp3",
                Some("Metallica")
            ),
            "Master of Puppets.mp3"
        );
    }

    #[test]
    fn does_not_use_band_name_if_not_passed_in_but_cleans_up_noise_tags() {
        assert_eq!(
            clean_file_name("Metallica Master of Puppets (Official Video).mp3", None),
            "Metallica Master of Puppets.mp3"
        )
    }

    #[test]
    fn name_without_extension_is_left_alone() {
        assert_eq!(clean_file_name("cover", Some("Metallica")), "cover");
    }
}
