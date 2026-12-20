use std::{fs::DirEntry, path::Path};

use crate::paths::sanitize_component;

/// Words that describe the upload and not the song, unless the user configures others.
const DEFAULT_NOISE_WORDS: &[&str] = &[
    "official",
    "video",
    "audio",
    "lyric",
    "lyrics",
    "visualizer",
    "visualiser",
    "explicit",
    "clean",
    "hd",
    "hq",
    "4k",
    "mv",
    "1080p",
    "720p",
];
/// Could be the whole point of a title, so at the end of a name they are only noise when there
/// are more of them or a separator in front.
const AMBIGUOUS_WORDS: &[&str] = &["official", "video", "audio", "lyric", "explicit", "clean"];

pub struct NameShortener;

pub fn default_noise_words() -> Vec<String> {
    DEFAULT_NOISE_WORDS.iter().map(|w| w.to_string()).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFileName {
    pub source_file_name: String,
    pub dest_file_name: String,
}

impl NameShortener {
    pub fn plan(
        entries: &[DirEntry],
        artist: Option<&str>,
        noise: &[String],
    ) -> Vec<PlannedFileName> {
        entries
            .iter()
            .map(|entry| {
                let source = entry.file_name().to_string_lossy().into_owned();
                PlannedFileName {
                    dest_file_name: clean_file_name(&source, artist, noise),
                    source_file_name: source,
                }
            })
            .collect()
    }

    pub fn check(
        entries: &[DirEntry],
        artist: Option<&str>,
        noise: &[String],
    ) -> Result<String, String> {
        let changes = Self::plan(entries, artist, noise)
            .into_iter()
            .filter(|p| p.source_file_name != p.dest_file_name)
            .count();
        match changes {
            0 => Ok("Names already short.".to_owned()),
            n => Err(format!("{n} name(s) can be shortened.")),
        }
    }

    pub fn shorten(file_name: &str, artist: Option<&str>, noise: &[String]) -> String {
        clean_file_name(file_name, artist, noise)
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

/// Removes things like "(Official HD Video)", or "Official Video" at the end of a name.
fn without_noise(text: &str, noise: &[String]) -> String {
    let noise = split_noise(noise);
    let text = without_noise_brackets(text, &noise);
    let words: Vec<&str> = text.split_whitespace().collect();
    words[..trailing_noise_start(&words, &noise)].join(" ")
}

/// Brackets with a noise word are removed as a whole, to not leave "(Official )" behind.
/// All others are kept.
fn without_noise_brackets(text: &str, noise: &[Vec<String>]) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some(open) = rest.find(['(', '[']) {
        let close = if rest[open..].starts_with('(') {
            ')'
        } else {
            ']'
        };
        let Some(length) = rest[open..].find(close) else {
            break;
        };
        let end = open + length + 1;
        let is_noise = has_noise_word(&rest[open + 1..end - 1], noise);
        result.push_str(&rest[..if is_noise { open } else { end }]);
        rest = &rest[end..];
    }
    result.push_str(rest);
    result
}

/// Lowercase words without punctuation, so "Hi-Res" is the same as "hi res".
fn split_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Every noise entry can be one or more words.
fn split_noise(noise: &[String]) -> Vec<Vec<String>> {
    noise
        .iter()
        .map(|entry| split_words(entry))
        .filter(|words| !words.is_empty())
        .collect()
}

fn has_noise_word(text: &str, noise: &[Vec<String>]) -> bool {
    let words = split_words(text);
    noise
        .iter()
        .any(|entry| words.windows(entry.len()).any(|w| w == entry.as_slice()))
}

/// Index of the first word of the noise at the end, or the number of words if there is none.
fn trailing_noise_start(words: &[&str], noise: &[Vec<String>]) -> usize {
    let is_separator = |word: &str| !word.chars().any(char::is_alphanumeric);
    let mut start = words.len();
    let mut found: Vec<String> = Vec::new();
    while start > 0 {
        if is_separator(words[start - 1]) {
            if found.is_empty() {
                break;
            }
            start -= 1;
            continue;
        }
        let entry = (1..=start)
            .rev()
            .map(|length| (length, split_words(&words[start - length..start].join(" "))))
            .find(|(_, entry)| noise.contains(entry));
        if let Some((length, entry)) = entry {
            found.splice(0..0, entry);
            start -= length;
        } else if words[start - 1].eq_ignore_ascii_case("music")
            && found.first().is_some_and(|w| w == "video")
        {
            found.insert(0, "music".to_owned());
            start -= 1;
        } else {
            break;
        }
    }

    let after_separator = words.get(start).is_some_and(|w| is_separator(w));
    let is_clear = after_separator
        || match found.as_slice() {
            [word] => !AMBIGUOUS_WORDS.contains(&word.as_str()),
            more => !more.is_empty(),
        };
    let has_name_left = words[..start].iter().any(|w| !is_separator(w));
    if is_clear && has_name_left {
        start
    } else {
        words.len()
    }
}

/// Cleans a title tag. Unlike in file names, leading numbers are kept.
pub fn clean_title(title: &str, artist: Option<&str>, noise: &[String]) -> String {
    let cleaned = remove_artist(&without_noise(title, noise), artist.unwrap_or(""));
    if cleaned.chars().any(char::is_alphanumeric) {
        cleaned
    } else {
        title.trim().to_owned()
    }
}

const SEPARATORS: &[char] = &['-', '–', '—', '_', '|', '~', ':'];

/// Removes the artist from the start ("Artist - Song", "01. Artist Song") or from the end
/// ("Song - Artist") of a track title. Anywhere else it is likely part of the title.
/// The text is returned as it is if nothing else would be left, e.g. for self-titled songs.
pub fn remove_artist(text: &str, artist: &str) -> String {
    let text = text.trim();
    let artist = artist.trim();
    if artist.is_empty() {
        return text.to_owned();
    }
    [text, strip_leading_track_num(text)]
        .into_iter()
        .find_map(|t| without_leading_artist(t, artist))
        .or_else(|| without_trailing_artist(text, artist))
        .filter(|rest| rest.chars().any(char::is_alphanumeric))
        .unwrap_or(text)
        .to_owned()
}

fn without_leading_artist<'a>(text: &'a str, artist: &str) -> Option<&'a str> {
    let rest = strip_prefix_ignore_case(text, artist)?;
    // The name has to end there, unlike "Air" in "Airbag" or "Queen" in "Queen's Speech"
    if rest.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '\'' | '’')) {
        return None;
    }
    let rest = rest.trim_start();
    let lower = rest.to_lowercase();
    let has_more_artists = ["&", ",", "feat", "ft.", "ft "]
        .iter()
        .any(|s| lower.starts_with(s));
    if has_more_artists {
        // "Artist feat. Guest - Song"
        return rest.split_once(" - ").map(|(_, title)| title.trim());
    }
    Some(rest.trim_start_matches(|c: char| c.is_whitespace() || SEPARATORS.contains(&c)))
}

fn without_trailing_artist<'a>(text: &'a str, artist: &str) -> Option<&'a str> {
    let rest = strip_suffix_ignore_case(text, artist)?.trim_end();
    rest.ends_with(SEPARATORS)
        .then(|| rest.trim_end_matches(|c: char| c.is_whitespace() || SEPARATORS.contains(&c)))
}

fn same_letter(a: char, b: char) -> bool {
    a.to_lowercase().eq(b.to_lowercase())
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let mut chars = text.chars();
    for expected in prefix.chars() {
        chars.next().filter(|&c| same_letter(c, expected))?;
    }
    Some(chars.as_str())
}

fn strip_suffix_ignore_case<'a>(text: &'a str, suffix: &str) -> Option<&'a str> {
    let mut chars = text.chars();
    for expected in suffix.chars().rev() {
        chars.next_back().filter(|&c| same_letter(c, expected))?;
    }
    Some(chars.as_str())
}

/// Cleans a file name but keeps its extension
pub fn clean_file_name(raw_filename: &str, artist: Option<&str>, noise: &[String]) -> String {
    let path = Path::new(raw_filename);
    match (
        path.file_stem().and_then(|s| s.to_str()),
        path.extension().and_then(|e| e.to_str()),
    ) {
        (Some(stem), Some(ext)) => format!("{}.{ext}", clean_stem(stem, artist, noise)),
        _ => raw_filename.to_owned(),
    }
}

fn clean_stem(stem: &str, artist: Option<&str>, noise: &[String]) -> String {
    let without_num = strip_leading_track_num(stem);
    let artist = artist.unwrap_or("");
    let name = remove_artist(&without_noise(without_num, noise), artist);
    // File names can't have every character, so AC/DC is usually AC_DC there
    let name = remove_artist(&name, &sanitize_component(artist));
    let cleaned = name.trim_matches(|c: char| matches!(c, ' ' | '-' | '_' | '.'));

    if cleaned.is_empty() {
        without_num.trim().to_owned()
    } else {
        cleaned.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean_file_name(name: &str, artist: Option<&str>) -> String {
        super::clean_file_name(name, artist, &default_noise_words())
    }

    fn clean_title(title: &str, artist: Option<&str>) -> String {
        super::clean_title(title, artist, &default_noise_words())
    }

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
    fn artist_is_removed_from_the_start_or_end_of_a_title() {
        for title in [
            "Metallica - One",
            "METALLICA One",
            "01. Metallica - One",
            "One - Metallica",
            "Metallica feat. Somebody - One",
        ] {
            assert_eq!(remove_artist(title, "Metallica"), "One", "for {title:?}");
        }
    }

    #[test]
    fn titles_that_only_look_like_they_have_the_artist_are_left_alone() {
        for (title, artist) in [
            ("Airbag", "Air"),
            ("Fairy", "Air"),
            ("The Castle In The Air", "Air"),
            ("Queen's Speech", "Queen"),
            ("Metallica", "Metallica"),
            ("99 Luftballons", "Nena"),
            ("One", ""),
        ] {
            assert_eq!(remove_artist(title, artist), title);
        }
    }

    #[test]
    fn artist_at_the_end_of_a_file_name_is_removed_despite_noise_tags() {
        assert_eq!(
            clean_file_name("One - Metallica (Official Video).mp3", Some("Metallica")),
            "One.mp3"
        );
    }

    #[test]
    fn noise_is_removed_without_leftovers() {
        for name in [
            "System Of A Down - Hypnotize (Official HD Video).mp3",
            "System Of A Down - Hypnotize (Official ).mp3",
            "System Of A Down - Hypnotize [Official Music Video] (4K Remastered).mp3",
            "04. System Of A Down - Hypnotize - Official Video HD.mp3",
            "System Of A Down - Hypnotize Official Music Video.mp3",
            "Hypnotize (Lyrics).mp3",
            "Hypnotize (Official Video 2005).mp3",
        ] {
            assert_eq!(
                clean_file_name(name, Some("System Of A Down")),
                "Hypnotize.mp3",
                "for {name:?}"
            );
        }
    }

    #[test]
    fn noise_words_that_belong_to_the_title_are_kept() {
        for title in [
            "Video Killed the Radio Star",
            "Mr. Clean",
            "Video",
            "Hypnotize (Live)",
            "Hypnotize (Remastered)",
            "Hypnotize (feat. Somebody)",
            "Searching...",
            "99 Luftballons",
        ] {
            assert_eq!(clean_title(title, Some("Artist")), title);
        }
    }

    #[test]
    fn artist_is_found_in_its_file_name_form() {
        assert_eq!(
            clean_file_name("AC_DC - Thunderstruck.mp3", Some("AC/DC")),
            "Thunderstruck.mp3"
        );
    }

    #[test]
    fn only_the_configured_noise_words_are_removed() {
        let noise = ["Karaoke", "full album", " - "].map(str::to_owned);
        for (title, expected) in [
            ("Song (Karaoke Night)", "Song"),
            ("Song karaoke", "Song"),
            ("Song [Full Album]", "Song"),
            ("Song - Full Album", "Song"),
            ("Song (Full Moon)", "Song (Full Moon)"),
            ("Song (Official Video)", "Song (Official Video)"),
        ] {
            assert_eq!(super::clean_title(title, None, &noise), expected);
        }
        assert_eq!(super::clean_title("Song (HD)", None, &[]), "Song (HD)");
    }

    #[test]
    fn name_without_extension_is_left_alone() {
        assert_eq!(clean_file_name("cover", Some("Metallica")), "cover");
    }
}
