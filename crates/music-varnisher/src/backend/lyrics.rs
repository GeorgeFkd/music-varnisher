//! Lyrics, either plain or with the time of every line in the LRC format: "[00:34.03]Text".

use std::{
    fs,
    hash::{DefaultHasher, Hasher},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    message::{Message, raw},
    msg,
};

/// Anything bigger isn't the lyrics of a song.
const MAX_LYRICS_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LyricsState {
    #[default]
    None,
    Plain,
    Timed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lyrics {
    /// With the time marks if there are any
    pub text: String,
    /// Milliseconds and text of every line. Empty for plain lyrics.
    pub lines: Vec<(u32, String)>,
}

impl Lyrics {
    /// `None` if there is no text. Timed lyrics are written in the same simple form.
    pub fn parse(text: &str) -> Option<Self> {
        let lines = parse_lrc(text);
        let text = if lines.is_empty() {
            text.replace("\r\n", "\n").trim().to_owned()
        } else {
            let marked: Vec<String> = lines.iter().map(|(t, l)| to_lrc_line(*t, l)).collect();
            marked.join("\n")
        };
        let has_words = !text.is_empty()
            && (lines.is_empty() || lines.iter().any(|(_, line)| !line.is_empty()));
        has_words.then_some(Self { text, lines })
    }

    /// The same words without the times.
    pub fn without_times(&self) -> Option<Self> {
        if self.lines.is_empty() {
            return Some(self.clone());
        }
        let lines: Vec<&str> = self.lines.iter().map(|(_, l)| l.as_str()).collect();
        Self::parse(&lines.join("\n"))
    }

    pub fn state(&self) -> LyricsState {
        if self.lines.is_empty() {
            LyricsState::Plain
        } else {
            LyricsState::Timed
        }
    }
}

/// Some programs write "[au: instrumental]" instead of lyrics.
pub fn is_instrumental_note(text: &str) -> bool {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let is_note = |line: &str| {
        let words: String = line.split_whitespace().collect();
        words.eq_ignore_ascii_case("[au:instrumental]")
    };
    // Other information like "[ti:Title]" is fine, words are not
    text.lines().any(is_note) && lines.all(|l| l.starts_with('[') && l.ends_with(']'))
}

/// Downloaded lyrics, without the text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricsRef {
    /// To notice if the file was changed in the meantime
    pub id: String,
    pub path: PathBuf,
    pub state: LyricsState,
}

impl LyricsRef {
    /// Plain lyrics are only replaced by timed ones, and timed ones never.
    pub fn improves(&self, current: LyricsState) -> bool {
        self.state > current
    }
}

fn read_lyrics_file(path: &Path) -> Result<(LyricsRef, Lyrics), Message> {
    let size = fs::metadata(path)
        .map_err(|e| msg!("backend.reason.cannotRead", path = path, reason = raw(e)))?;
    if !path.is_absolute() || size.len() > MAX_LYRICS_BYTES {
        return Err(msg!("backend.reason.notLyrics", path = path));
    }
    let text = fs::read_to_string(path)
        .map_err(|e| msg!("backend.reason.cannotRead", path = path, reason = raw(e)))?;
    let lyrics =
        Lyrics::parse(&text).ok_or_else(|| msg!("backend.reason.emptyLyrics", path = path))?;
    let mut hasher = DefaultHasher::new();
    hasher.write(text.as_bytes());
    let reference = LyricsRef {
        id: format!("{:016x}-{}", hasher.finish(), text.len()),
        path: path.to_owned(),
        state: lyrics.state(),
    };
    Ok((reference, lyrics))
}

pub fn describe_lyrics_file(path: &Path) -> Result<LyricsRef, Message> {
    Ok(read_lyrics_file(path)?.0)
}

pub fn read_lyrics(path: &Path) -> Result<Lyrics, Message> {
    Ok(read_lyrics_file(path)?.1)
}

pub fn load_lyrics(wanted: &LyricsRef) -> Result<Lyrics, Message> {
    let (found, lyrics) = read_lyrics_file(&wanted.path)?;
    if found != *wanted {
        return Err(msg!("backend.reason.lyricsChanged"));
    }
    Ok(lyrics)
}

fn to_lrc_line(time: u32, text: &str) -> String {
    let (minutes, seconds) = (time / 60_000, time / 1000 % 60);
    format!("[{minutes:02}:{seconds:02}.{:02}]{text}", time % 1000 / 10)
}

/// "01:02.345" in milliseconds. Some programs write "01:02:34" or leave out the fraction.
fn parse_time(text: &str) -> Option<u32> {
    let (minutes, rest) = text.trim().split_once(':')?;
    let (seconds, fraction) = rest.split_once(['.', ':']).unwrap_or((rest, "0"));
    let number = |s: &str| -> Option<u32> {
        s.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| s.parse().ok())?
    };
    let digits: String = fraction.chars().chain("000".chars()).take(3).collect();
    number(minutes)?
        .checked_mul(60_000)?
        .checked_add(number(seconds).filter(|s| *s < 60)? * 1000)?
        .checked_add(number(&digits)?)
}

/// Empty if no line has a time. Other lines, like "[ar:Band]", are left out.
fn parse_lrc(text: &str) -> Vec<(u32, String)> {
    let mut offset: i64 = 0;
    let mut lines = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let mut rest = line.trim();
        let mut times = Vec::new();
        // A repeated line has several times
        while let Some((mark, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            if let Some(time) = parse_time(mark) {
                times.push(time);
            } else if let Some(value) = mark.strip_prefix("offset:") {
                offset = value.trim().parse().unwrap_or(0);
            } else {
                break;
            }
            rest = after.trim_start();
        }
        let words = without_word_times(rest);
        lines.extend(times.into_iter().map(|time| (time, words.clone())));
    }
    for (time, _) in &mut lines {
        // A positive offset shows the lyrics earlier
        *time = (i64::from(*time) - offset).clamp(0, u32::MAX.into()) as u32;
    }
    lines.sort_by_key(|(time, _)| *time);
    lines
}

/// Removes marks like "<00:12.34>", which some files have for every word.
fn without_word_times(text: &str) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        let (before, mark) = rest.split_at(start);
        result.push_str(before);
        let time = mark[1..].split_once('>');
        rest = match time.filter(|(time, _)| parse_time(time).is_some()) {
            Some((_, after)) => after,
            None => {
                result.push('<');
                &mark[1..]
            }
        };
    }
    result.push_str(rest);
    if result.len() == text.len() {
        return text.trim().to_owned();
    }
    result.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_is_parsed() {
        let text = "\u{feff}[ar:Band]\r\n[offset:+100]\r\n[00:34.03] Life <3 you\r\n\
            [01:02.5][00:10.123]Chorus\r\n[00:40]\r\n[01:10:20]<01:10.20> Two <01:11.00> words\r\n";
        let lyrics = Lyrics::parse(text).unwrap();
        let lines: Vec<_> = lyrics.lines.iter().map(|(t, l)| (*t, l.as_str())).collect();
        assert_eq!(
            lines,
            [
                (10_023, "Chorus"),
                (33_930, "Life <3 you"),
                (39_900, ""),
                (62_400, "Chorus"),
                (70_100, "Two words"),
            ]
        );
        assert!(lyrics.text.starts_with("[00:10.02]Chorus\n[00:33.93]Life"));
        // Its own form is read the same way
        assert_eq!(Lyrics::parse(&lyrics.text).unwrap().text, lyrics.text);
        assert_eq!(
            lyrics.without_times().unwrap().text,
            "Chorus\nLife <3 you\n\nChorus\nTwo words"
        );
    }

    #[test]
    fn plain_lyrics_stay_as_they_are() {
        let lyrics = Lyrics::parse("[Chorus]\r\nΓειά σου\n\n10:30 <b>\n").unwrap();
        assert_eq!(lyrics.state(), LyricsState::Plain);
        assert_eq!(lyrics.text, "[Chorus]\nΓειά σου\n\n10:30 <b>");
        for empty in ["", " \n ", "[00:01.00]\n[00:02.00] "] {
            assert_eq!(Lyrics::parse(empty), None);
        }
    }
}
