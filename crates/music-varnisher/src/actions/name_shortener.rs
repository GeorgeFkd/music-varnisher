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

fn normalize_for_match(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_noise_tag(segment: &str) -> bool {
    let normalized = normalize_for_match(segment);
    NOISE_TAGS.contains(&normalized.as_str())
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

fn split_trailing_bracket(input: &str) -> Option<(&str, &str)> {
    let trimmed = input.trim_end();
    let (open_ch, close_ch) = if trimmed.ends_with(')') {
        ('(', ')')
    } else if trimmed.ends_with(']') {
        ('[', ']')
    } else {
        return None;
    };

    let mut depth = 0usize;
    for (idx, ch) in trimmed.char_indices().rev() {
        if ch == close_ch {
            depth += 1;
        } else if ch == open_ch {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                let before = &trimmed[..idx];
                let inside = &trimmed[idx + ch.len_utf8()..trimmed.len() - close_ch.len_utf8()];
                return Some((before, inside));
            }
        }
    }

    None
}

fn strip_leading_artist(input: &str, artist: &str) -> String {
    let artist_norm = normalize_for_match(artist);
    if artist_norm.is_empty() {
        return input.trim().to_string();
    }

    // Walk character boundaries to find where a normalized prefix of `artist_norm.len()` ends.
    let mut norm_acc = String::new();
    let mut byte_end = None;

    for (idx, ch) in input.char_indices() {
        let piece: String = if ch.is_alphanumeric() {
            ch.to_lowercase().collect()
        } else {
            " ".to_string()
        };

        for p_ch in piece.chars() {
            if p_ch == ' ' {
                if !norm_acc.ends_with(' ') && !norm_acc.is_empty() {
                    norm_acc.push(' ');
                }
            } else {
                norm_acc.push(p_ch);
            }

            if norm_acc.len() >= artist_norm.len() {
                byte_end = Some(idx + ch.len_utf8());
                break;
            }
        }

        if byte_end.is_some() {
            break;
        }
    }

    if normalize_for_match(&norm_acc) == artist_norm {
        if let Some(end) = byte_end {
            let remainder = input[end..].trim_start_matches(|c: char| !c.is_alphanumeric());
            if !remainder.is_empty() {
                return remainder.to_string();
            }
        }
    }

    input.trim().to_string()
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

pub fn clean_track_title(raw_filename: &str, artist: &str) -> String {
    let stem = raw_filename
        .rsplit_once('.')
        .map(|(s, _)| s)
        .unwrap_or(raw_filename);

    let without_num = strip_leading_track_num(stem);
    let mut s = remove_ignore_case(without_num, artist.trim());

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
    fn cleans_band_song_and_video_tags() {
        assert_eq!(
            clean_track_title(
                "Metallica Master of Puppets (Official Video).mp3",
                "Metallica"
            ),
            "Master of Puppets"
        );
        assert_eq!(
            clean_track_title(
                "01 Band Name Song Title [Official Music Video] (HD).mp3",
                "Band Name"
            ),
            "Song Title"
        );
        assert_eq!(
            clean_track_title("Band Name Song Title Lyrics.mp3", "Band Name"),
            "Song Title"
        );
    }
}
