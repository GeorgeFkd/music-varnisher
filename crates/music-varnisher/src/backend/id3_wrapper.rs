use std::{path::Path, sync::Arc};

use id3::{
    Tag, TagLike, Version,
    frame::{
        Comment, ExtendedText, Lyrics as LyricsFrame, Picture, PictureType, SynchronisedLyrics,
        SynchronisedLyricsType, TimestampFormat,
    },
};

use crate::backend::{
    cover::{Cover, CoverInfo, describe_cover},
    loudness::{ReplayGain, parse_gain},
    lyrics::{Lyrics, LyricsState, is_instrumental_note},
    tag_rules::{FrameKey, id3v1_text, rule_frames},
};

pub type ErrorType = Box<dyn std::error::Error>;
pub type TrackNumber = u16;

/// Missing or unreadable tags count as "empty" when we write.
fn read_tag_or_new(file: &Path) -> Tag {
    Tag::read_from_path(file).unwrap_or_else(|_| Tag::new())
}

fn write_tag(tag: &Tag, file: &Path) -> Result<(), ErrorType> {
    tag.write_to_path(file, Version::Id3v24)?;
    Ok(())
}

/// The front cover. Many programs don't say what a picture is, so a single one counts as well.
fn find_cover(tag: &Tag) -> Option<&Picture> {
    let front = tag
        .pictures()
        .find(|p| p.picture_type == PictureType::CoverFront);
    let mut all = tag.pictures();
    let single = all.next().filter(|_| all.next().is_none());
    front
        .or(single.filter(|p| p.picture_type == PictureType::Other))
        .filter(|p| !p.data.is_empty())
}

/// All other pictures, like the one of the artist, are kept.
fn set_cover(tag: &mut Tag, cover: &Cover) {
    if let Some(replaced) = find_cover(tag).map(|p| p.picture_type) {
        tag.remove_picture_by_type(replaced);
    }
    tag.remove_picture_by_type(PictureType::CoverFront);
    tag.add_frame(Picture {
        mime_type: cover.mime_type.to_owned(),
        picture_type: PictureType::CoverFront,
        description: String::new(),
        data: cover.data.clone(),
    });
}

/// Many programs put timed lyrics into the tag for plain ones, with the times as text.
fn find_lyrics_state(tag: &Tag) -> LyricsState {
    if tag.synchronised_lyrics().any(|l| !l.content.is_empty()) {
        return LyricsState::Timed;
    }
    tag.lyrics()
        .filter(|l| !is_instrumental_note(&l.text))
        .filter_map(|l| Lyrics::parse(&l.text))
        .map(|l| l.state())
        .max()
        .unwrap_or_default()
}

const LANGUAGE: &str = "TLAN";
/// The code for "no linguistic content"
const NO_LANGUAGE: &str = "zxx";
/// The ones of the original list of genres
const INSTRUMENTAL_GENRES: [&str; 3] = ["instrumental", "instrumental pop", "instrumental rock"];

fn has_no_language(tag: &Tag) -> bool {
    let languages: Vec<&str> = tag
        .get(LANGUAGE)
        .and_then(|frame| frame.content().text())
        .map(|text| text.split('\0').map(str::trim).collect())
        .unwrap_or_default();
    !languages.is_empty()
        && languages
            .iter()
            .all(|l| l.eq_ignore_ascii_case(NO_LANGUAGE))
}

/// There is no tag that is only for this, so programs write it in different ways.
fn is_instrumental(tag: &Tag) -> bool {
    let has_genre = || {
        let genres = tag.genres_parsed();
        genres
            .iter()
            .any(|g| INSTRUMENTAL_GENRES.contains(&g.trim().to_lowercase().as_str()))
    };
    has_no_language(tag)
        || tag.lyrics().any(|l| is_instrumental_note(&l.text))
        // Often the genre is the one of the album, not of every song
        || (find_lyrics_state(tag) == LyricsState::None && has_genre())
}

/// The text of the lyrics, with the times if they are in the text.
pub fn read_lyrics_text(file: &Path) -> Result<Option<String>, ErrorType> {
    let tag = match Tag::read_from_path(file) {
        Ok(tag) => tag,
        Err(e) if matches!(e.kind, id3::ErrorKind::NoTag) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let texts = tag
        .lyrics()
        .filter(|l| !is_instrumental_note(&l.text))
        .filter_map(|l| Lyrics::parse(&l.text));
    Ok(texts.max_by_key(Lyrics::state).map(|l| l.text))
}

/// Timed lyrics are written to both tags, as few players read the one that is meant for them.
fn set_lyrics(tag: &mut Tag, lyrics: &Lyrics) {
    const UNKNOWN_LANGUAGE: &str = "XXX";
    tag.remove_all_lyrics();
    tag.remove_all_synchronised_lyrics();
    tag.add_frame(LyricsFrame {
        lang: UNKNOWN_LANGUAGE.to_owned(),
        description: String::new(),
        text: lyrics.text.clone(),
    });
    if !lyrics.lines.is_empty() {
        tag.add_frame(SynchronisedLyrics {
            lang: UNKNOWN_LANGUAGE.to_owned(),
            timestamp_format: TimestampFormat::Ms,
            content_type: SynchronisedLyricsType::Lyrics,
            description: String::new(),
            content: lyrics.lines.clone(),
        });
    }
}

const ALBUM_GAIN: &str = "REPLAYGAIN_ALBUM_GAIN";
const ALBUM_PEAK: &str = "REPLAYGAIN_ALBUM_PEAK";
const TRACK_GAIN: &str = "REPLAYGAIN_TRACK_GAIN";
const TRACK_PEAK: &str = "REPLAYGAIN_TRACK_PEAK";

/// Programs write the names in different cases.
fn find_extended_text<'a>(tag: &'a Tag, name: &str) -> Option<&'a str> {
    tag.extended_texts()
        .find(|t| t.description.eq_ignore_ascii_case(name))
        .map(|t| t.value.as_str())
}

/// In hundredths of a dB
fn find_gain(tag: &Tag, name: &str) -> Option<i32> {
    find_extended_text(tag, name).and_then(parse_gain)
}

/// Replaces the gain and peak called `gain_name` and `peak_name`, whatever their case.
fn set_gain(tag: &mut Tag, gain: &ReplayGain, gain_name: &str, peak_name: &str) {
    for (name, value) in [(gain_name, gain.gain_text()), (peak_name, gain.peak_text())] {
        let old: Vec<String> = tag
            .extended_texts()
            .filter(|t| t.description.eq_ignore_ascii_case(name))
            .map(|t| t.description.clone())
            .collect();
        for description in old {
            tag.remove_extended_text(Some(&description), None);
        }
        tag.add_frame(ExtendedText {
            description: name.to_owned(),
            value,
        });
    }
}

/// `None` if the track has no cover.
pub fn read_cover_data(file: &Path) -> Result<Option<Vec<u8>>, ErrorType> {
    let tag = Tag::read_from_path(file)?;
    Ok(find_cover(&tag).map(|p| p.data.clone()))
}

/// What people call a song
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SongNames {
    pub artist: Option<String>,
    pub album: Option<String>,
    pub title: Option<String>,
}

/// Quicker than all tags. `None` if there are none or the file can't be read.
pub fn read_song_names(file: &Path) -> Option<SongNames> {
    let tag = Tag::read_from_path(file).ok()?;
    Some(SongNames {
        artist: tag.artist().map(str::to_owned),
        album: tag.album().map(str::to_owned),
        title: tag.title().map(str::to_owned),
    })
}

pub struct TrackTags {
    pub artist: Option<String>,
    pub album: Option<String>,
    pub title: Option<String>,
    pub number: Option<TrackNumber>,
    pub cover: Option<CoverInfo>,
    pub lyrics: LyricsState,
    /// The tags say that it has no words
    pub is_instrumental: bool,
    /// ReplayGain of the album, in hundredths of a dB
    pub album_gain: Option<i32>,
    /// ReplayGain of the track on its own, in hundredths of a dB
    pub track_gain: Option<i32>,
    /// The frames that rules of the user can remove, with their text
    pub frames: Vec<(FrameKey, String)>,
    /// Several in one tag are possible
    pub genres: Vec<String>,
}

/// Reads the file only once. No tag at all is fine, an error means that it is broken.
pub fn read_track_tags(file: &Path) -> Result<TrackTags, ErrorType> {
    let tag = match Tag::read_from_path(file) {
        Ok(tag) => tag,
        Err(e) if matches!(e.kind, id3::ErrorKind::NoTag) => Tag::new(),
        Err(e) => return Err(e.into()),
    };
    Ok(TrackTags {
        artist: tag.artist().map(str::to_owned),
        album: tag.album().map(str::to_owned),
        title: tag.title().map(str::to_owned),
        number: tag.track().and_then(|n| TrackNumber::try_from(n).ok()),
        cover: find_cover(&tag).map(|p| describe_cover(&p.data)),
        lyrics: find_lyrics_state(&tag),
        is_instrumental: is_instrumental(&tag),
        album_gain: find_gain(&tag, ALBUM_GAIN),
        track_gain: find_gain(&tag, TRACK_GAIN),
        frames: rule_frames(&tag)
            .into_iter()
            .chain(read_id3v1(file).map(|text| (FrameKey::Id3v1, text)))
            .collect(),
        // Old numbered ones like "(17)" become names
        genres: tag
            .genres_parsed()
            .into_iter()
            .map(|g| g.trim().to_owned())
            .filter(|g| !g.is_empty())
            .collect(),
    })
}

/// The text of the old tag at the end of the file, if there is one.
fn read_id3v1(file: &Path) -> Option<String> {
    id3::v1::Tag::read_from_path(file)
        .ok()
        .map(|tag| id3v1_text(&tag))
}

/// Removes exactly these frames, and keeps the others with the same id.
fn remove_frames(tag: &mut Tag, keys: &[FrameKey]) {
    let is_removed =
        |frame: &id3::Frame| FrameKey::of(frame).is_some_and(|(key, _)| keys.contains(&key));
    let mut ids: Vec<String> = tag
        .frames()
        .filter(|f| is_removed(f))
        .map(|f| f.id().to_owned())
        .collect();
    ids.sort();
    ids.dedup();
    for id in ids {
        for frame in tag.remove(&id) {
            if !is_removed(&frame) {
                tag.add_frame(frame);
            }
        }
    }
}

/// New values for the tags of a file. `None` keeps the current one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagChanges {
    pub artist: Option<String>,
    pub album: Option<String>,
    pub title: Option<String>,
    pub number: Option<TrackNumber>,
    /// Shared by all the tracks that get it
    pub cover: Option<Arc<Cover>>,
    /// Replaces all the lyrics of the file
    pub lyrics: Option<Lyrics>,
    pub album_gain: Option<ReplayGain>,
    pub track_gain: Option<ReplayGain>,
    /// Frames that go, before the new values are written
    pub remove: Vec<FrameKey>,
    /// Replace all genres
    pub genres: Option<Vec<String>>,
    /// Marks the song as one without words, or removes that mark
    pub instrumental: Option<bool>,
}

impl TagChanges {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Writes the file only once, so a failure can't leave it with half of the changes.
pub fn write_tag_changes(file: &Path, changes: &TagChanges) -> Result<(), ErrorType> {
    // At the end of the file, so the new tag at its start isn't affected
    if changes.remove.contains(&FrameKey::Id3v1) {
        id3::v1::Tag::remove_from_path(file)?;
    }
    let mut tag = read_tag_or_new(file);
    remove_frames(&mut tag, &changes.remove);
    if let Some(artist) = &changes.artist {
        tag.set_artist(artist);
    }
    if let Some(album) = &changes.album {
        tag.set_album(album);
    }
    if let Some(title) = &changes.title {
        tag.set_title(title);
    }
    if let Some(number) = changes.number {
        tag.set_track(number.into());
    }
    if let Some(cover) = &changes.cover {
        set_cover(&mut tag, cover);
    }
    if let Some(lyrics) = &changes.lyrics {
        set_lyrics(&mut tag, lyrics);
    }
    if let Some(gain) = &changes.album_gain {
        set_gain(&mut tag, gain, ALBUM_GAIN, ALBUM_PEAK);
    }
    if let Some(gain) = &changes.track_gain {
        set_gain(&mut tag, gain, TRACK_GAIN, TRACK_PEAK);
    }
    if let Some(genres) = &changes.genres {
        tag.set_text_values("TCON", genres);
    }
    match changes.instrumental {
        Some(true) => tag.set_text(LANGUAGE, NO_LANGUAGE),
        Some(false) if has_no_language(&tag) => {
            tag.remove(LANGUAGE);
        }
        _ => {}
    }
    write_tag(&tag, file)
}

/// What describes the song and its place in the album, not the recording or where it's from
const KEPT_FRAMES: &[&str] = &[
    "APIC", "GRP1", "PCNT", "POPM", "TALB", "TCMP", "TCOM", "TCON", "TCOP", "TDAT", "TDOR", "TDRC",
    "TDRL", "TEXT", "TIT1", "TIT2", "TIT3", "TLAN", "TMOO", "TOLY", "TOPE", "TORY", "TPE1", "TPE2",
    "TPE3", "TPE4", "TPOS", "TPUB", "TRCK", "TSO2", "TSOA", "TSOC", "TSOP", "TSOT", "TSST", "TYER",
];

fn is_kept(frame: &id3::Frame) -> bool {
    const TEXTS: [&str; 4] = ["ARTISTS", "ALBUMARTISTS", "BARCODE", "CATALOGNUMBER"];
    const START: [&str; 3] = [
        "MusicBrainz Album",
        "MusicBrainz Artist",
        "MusicBrainz Release Group",
    ];
    match frame.content().extended_text() {
        Some(text) => {
            TEXTS.contains(&text.description.to_uppercase().as_str())
                || START.iter().any(|s| text.description.starts_with(s))
        }
        None => KEPT_FRAMES.contains(&frame.id()),
    }
}

/// `file` is another recording of the song `old`: it gets the tags of that one, and loses all
/// of its own.
pub fn write_tags_of_replaced(
    file: &Path,
    old: &Path,
    title: &str,
    lyrics: Option<&Lyrics>,
) -> Result<(), ErrorType> {
    let mut tag = Tag::new();
    match Tag::read_from_path(old) {
        Ok(old) => {
            for frame in old.frames().filter(|f| is_kept(f)) {
                tag.add_frame(frame.clone());
            }
        }
        Err(e) if matches!(e.kind, id3::ErrorKind::NoTag) => {}
        Err(e) => return Err(e.into()),
    }
    if !title.is_empty() {
        tag.set_title(title);
    }
    if let Some(lyrics) = lyrics {
        set_lyrics(&mut tag, lyrics);
    }
    id3::v1::Tag::remove_from_path(file)?;
    write_tag(&tag, file)
}

pub fn get_id3_album_name_from(file: &Path) -> Result<String, ErrorType> {
    let tag = Tag::read_from_path(file)?;
    tag.album()
        .map(str::to_owned)
        .ok_or_else(|| "no album tag".into())
}

pub fn set_id3_album_name_to(file: &Path, album_name: &str) -> Result<String, ErrorType> {
    let mut tag = read_tag_or_new(file);
    tag.set_album(album_name);
    write_tag(&tag, file)?;
    Ok(format!("album set to {album_name:?}"))
}

pub fn remove_id3_album_name_from(file: &Path) -> Result<String, ErrorType> {
    let mut tag = read_tag_or_new(file);
    tag.remove_album();
    write_tag(&tag, file)?;
    Ok("album removed".to_owned())
}

pub fn remove_artist_from(file: &Path) -> Result<String, ErrorType> {
    let mut tag = read_tag_or_new(file);
    tag.remove_artist();
    write_tag(&tag, file)?;
    Ok("artist removed".to_owned())
}

pub fn get_artist_from(file: &Path) -> Result<String, ErrorType> {
    let tag = Tag::read_from_path(file)?;
    tag.artist()
        .map(str::to_owned)
        .ok_or_else(|| "no artist tag".into())
}

pub fn set_artist_to(file: &Path, artist_name: &str) -> Result<String, ErrorType> {
    let mut tag = read_tag_or_new(file);
    tag.set_artist(artist_name);
    write_tag(&tag, file)?;
    Ok(format!("artist set to {artist_name:?}"))
}

pub fn get_track_number(file: &Path) -> Result<TrackNumber, ErrorType> {
    let tag = Tag::read_from_path(file)?;
    let track = tag.track().ok_or("no track tag")?;
    Ok(TrackNumber::try_from(track)?)
}

pub fn set_track_number_to(file: &Path, track_num: TrackNumber) -> Result<String, ErrorType> {
    let mut tag = read_tag_or_new(file);
    tag.set_track(track_num as u32);
    write_tag(&tag, file)?;
    Ok(format!("track set to {track_num}"))
}

pub fn get_comment_from(file: &Path) -> Result<String, ErrorType> {
    let tag = Tag::read_from_path(file)?;
    tag.comments()
        .next()
        .map(|c| c.text.clone())
        .ok_or_else(|| "no comment tag".into())
}

pub fn set_comment_to(file: &Path, comment: &str) -> Result<String, ErrorType> {
    let mut tag = read_tag_or_new(file);
    tag.remove_comment(None, None);
    tag.add_frame(Comment {
        lang: "eng".to_owned(),
        description: String::new(),
        text: comment.to_owned(),
    });
    write_tag(&tag, file)?;
    Ok("comment set".to_owned())
}

pub fn get_title_from(file: &Path) -> Result<String, ErrorType> {
    let tag = Tag::read_from_path(file)?;
    tag.title()
        .map(str::to_owned)
        .ok_or_else(|| "no title tag".into())
}

pub fn set_title_to(file: &Path, title: &str) -> Result<String, ErrorType> {
    let mut tag = read_tag_or_new(file);
    tag.set_title(title);
    write_tag(&tag, file)?;
    Ok(format!("title set to {title:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::cover::{test_image, to_cover};

    /// An ID3v1 tag as yt-dlp leaves it, with a cut-off link as comment.
    pub(crate) fn id3v1_bytes(title: &str, comment: &str) -> Vec<u8> {
        let field = |text: &str, len: usize| {
            let mut bytes = text.as_bytes().to_vec();
            bytes.resize(len, 0);
            bytes
        };
        let mut tag = b"TAG".to_vec();
        for (text, len) in [(title, 30), ("Artist", 30), ("Album", 30), ("2020", 4)] {
            tag.extend(field(text, len));
        }
        tag.extend(field(comment, 30));
        tag.push(255);
        tag
    }

    #[test]
    fn instrumental_songs_are_recognised() {
        let with = |change: &dyn Fn(&mut Tag)| {
            let mut tag = Tag::new();
            change(&mut tag);
            is_instrumental(&tag)
        };
        let lyrics = |tag: &mut Tag, text: &str| {
            tag.add_frame(LyricsFrame {
                lang: "XXX".to_owned(),
                description: String::new(),
                text: text.to_owned(),
            });
        };
        assert!(!with(&|_| {}));
        for (language, expected) in [
            ("zxx", true),
            ("ZXX", true),
            ("eng", false),
            ("eng\0zxx", false),
        ] {
            assert_eq!(
                with(&|t| t.set_text("TLAN", language)),
                expected,
                "{language:?}"
            );
        }
        for (genre, expected) in [
            ("Instrumental", true),
            ("(33)", true),
            ("ambient\0Instrumental Rock", true),
            ("ambient", false),
        ] {
            assert_eq!(with(&|t| t.set_text("TCON", genre)), expected, "{genre:?}");
        }
        // The genre is wrong if there are words
        assert!(!with(&|t| {
            t.set_text("TCON", "Instrumental");
            lyrics(t, "La la");
        }));
        assert!(with(&|t| lyrics(t, "[ti:Song]\n[au: Instrumental]")));
        assert!(!with(&|t| lyrics(t, "[au: instrumental]\nLa la")));
        let mut tag = Tag::new();
        lyrics(&mut tag, "[au: instrumental]");
        assert_eq!(find_lyrics_state(&tag), LyricsState::None);
    }

    #[test]
    fn unwanted_frames_go_and_the_rest_stays() {
        use crate::backend::tag_rules::{TagRule, TagRules};
        use id3::frame::{Comment, ExtendedLink};
        let name = format!("varnisher-unwanted-{}.mp3", std::process::id());
        let file = std::env::temp_dir().join(name);
        let audio = b"\xff\xfbAUDIO";
        let mut bytes = audio.to_vec();
        bytes.extend(id3v1_bytes("Song", "https://www.youtube.com/watc"));
        std::fs::write(&file, &bytes).unwrap();

        let mut tag = Tag::new();
        tag.set_title("Song");
        tag.set_genre("Music");
        tag.add_frame(Comment {
            lang: "eng".to_owned(),
            description: String::new(),
            text: "https://www.youtube.com/watch?v=1".to_owned(),
        });
        for (description, value) in [
            ("purl", "https://www.youtube.com/watch?v=1"),
            ("description", "Subscribe! https://bit.ly/x"),
            ("MusicBrainz Album Id", "123"),
            ("REPLAYGAIN_ALBUM_GAIN", "-6.52 dB"),
        ] {
            tag.add_frame(ExtendedText {
                description: description.to_owned(),
                value: value.to_owned(),
            });
        }
        for url in ["https://youtube.com/x", "https://band.example/"] {
            tag.add_frame(id3::Frame::link("WOAR", url));
        }
        tag.add_frame(ExtendedLink {
            description: "Site".to_owned(),
            link: "https://musicbrainz.org/x".to_owned(),
        });
        tag.write_to_path(&file, Version::Id3v24).unwrap();

        let rule = |frame: &str, pattern: &str| TagRule {
            frame: frame.to_owned(),
            pattern: pattern.to_owned(),
        };
        let rules = TagRules::compile(&[
            rule("COMM", "youtube"),
            rule("TXXX:purl", ""),
            rule("TXXX:description", ""),
            rule("TCON", "^Music$"),
            rule("WOAR", "youtube"),
            rule("WXXX:site", r"https?://(?!musicbrainz\.org)"),
            rule("ID3v1", "youtube"),
        ])
        .unwrap();
        let tags = read_track_tags(&file).unwrap();
        let unwanted = rules.unwanted(&tags.frames);
        let labels: Vec<String> = unwanted.iter().map(|u| u.key.label()).collect();
        assert_eq!(
            labels,
            [
                "TCON",
                "COMM",
                "TXXX:purl",
                "TXXX:description",
                "WOAR",
                "ID3v1"
            ]
        );

        let changes = TagChanges {
            title: Some("New".to_owned()),
            remove: unwanted.into_iter().map(|u| u.key).collect(),
            ..Default::default()
        };
        write_tag_changes(&file, &changes).unwrap();
        let tags = read_track_tags(&file).unwrap();
        assert!(rules.unwanted(&tags.frames).is_empty());
        let mut left: Vec<String> = tags.frames.iter().map(|(k, _)| k.label()).collect();
        left.sort();
        assert_eq!(
            left,
            [
                "TIT2",
                "TXXX:MusicBrainz Album Id",
                "TXXX:REPLAYGAIN_ALBUM_GAIN",
                "WOAR",
                "WXXX:Site"
            ]
        );
        assert_eq!(tags.title.as_deref(), Some("New"));
        let tag = Tag::read_from_path(&file).unwrap();
        assert_eq!(
            tag.get("WOAR").unwrap().content().link(),
            Some("https://band.example/")
        );
        let bytes = std::fs::read(&file).unwrap();
        assert!(
            bytes.ends_with(audio),
            "the ID3v1 tag is gone, the audio stays"
        );
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn album_gain_replaces_the_old_one_only() {
        let name = format!("varnisher-album-gain-{}.mp3", std::process::id());
        let file = std::env::temp_dir().join(name);
        let audio = b"\xff\xfbAUDIO";
        let mut tag = Tag::new();
        tag.set_title("Song");
        for (description, value) in [
            ("replaygain_album_gain", "+1.00 dB"),
            ("REPLAYGAIN_TRACK_GAIN", "-3.00 dB"),
        ] {
            tag.add_frame(ExtendedText {
                description: description.to_owned(),
                value: value.to_owned(),
            });
        }
        std::fs::write(&file, audio).unwrap();
        tag.write_to_path(&file, Version::Id3v24).unwrap();
        assert_eq!(read_track_tags(&file).unwrap().album_gain, Some(100));

        let gain = ReplayGain {
            gain_hundredths: -652,
            peak_millionths: 988_312,
        };
        let changes = TagChanges {
            album_gain: Some(gain),
            ..Default::default()
        };
        write_tag_changes(&file, &changes).unwrap();
        let tag = Tag::read_from_path(&file).unwrap();
        let mut texts: Vec<(&str, &str)> = tag
            .extended_texts()
            .map(|t| (t.description.as_str(), t.value.as_str()))
            .collect();
        texts.sort();
        assert_eq!(
            texts,
            [
                ("REPLAYGAIN_ALBUM_GAIN", "-6.52 dB"),
                ("REPLAYGAIN_ALBUM_PEAK", "0.988312"),
                ("REPLAYGAIN_TRACK_GAIN", "-3.00 dB"),
            ]
        );
        assert_eq!(tag.title(), Some("Song"));
        let tags = read_track_tags(&file).unwrap();
        assert_eq!((tags.album_gain, tags.track_gain), (Some(-652), Some(-300)));

        let changes = TagChanges {
            track_gain: Some(ReplayGain {
                gain_hundredths: 120,
                peak_millionths: 500_000,
            }),
            ..Default::default()
        };
        write_tag_changes(&file, &changes).unwrap();
        let tag = Tag::read_from_path(&file).unwrap();
        assert_eq!(find_extended_text(&tag, TRACK_GAIN), Some("1.20 dB"));
        assert_eq!(find_extended_text(&tag, TRACK_PEAK), Some("0.500000"));
        assert_eq!(find_extended_text(&tag, ALBUM_GAIN), Some("-6.52 dB"));
        assert_eq!(tag.extended_texts().count(), 4);
        let bytes = std::fs::read(&file).unwrap();
        assert!(bytes.ends_with(audio));
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn lyrics_are_written_to_both_tags() {
        let name = format!("varnisher-lyrics-tag-{}.mp3", std::process::id());
        let file = std::env::temp_dir().join(name);
        std::fs::write(&file, b"audio").unwrap();
        set_title_to(&file, "Song").unwrap();
        assert_eq!(read_track_tags(&file).unwrap().lyrics, LyricsState::None);

        let timed = "[00:01.00]Γειά σου\n[00:02.50]こんにちは ♪";
        for (text, state) in [
            ("Γειά\nこ", LyricsState::Plain),
            (timed, LyricsState::Timed),
        ] {
            let changes = TagChanges {
                lyrics: Lyrics::parse(text),
                ..Default::default()
            };
            write_tag_changes(&file, &changes).unwrap();
            assert_eq!(read_track_tags(&file).unwrap().lyrics, state);
            let tag = Tag::read_from_path(&file).unwrap();
            let plain: Vec<_> = tag.lyrics().map(|l| l.text.as_str()).collect();
            assert_eq!((plain, tag.title()), (vec![text], Some("Song")));
            let lines = tag.synchronised_lyrics().flat_map(|l| l.content.clone());
            let expected = changes.lyrics.unwrap().lines;
            assert_eq!(lines.collect::<Vec<_>>(), expected);
        }
        assert!(std::fs::read(&file).unwrap().ends_with(b"audio"));

        // Only as text, like other programs do it
        let mut tag = Tag::read_from_path(&file).unwrap();
        tag.remove_all_synchronised_lyrics();
        write_tag(&tag, &file).unwrap();
        assert_eq!(read_track_tags(&file).unwrap().lyrics, LyricsState::Timed);
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn only_the_front_cover_is_replaced() {
        let name = format!("varnisher-cover-tag-{}.mp3", std::process::id());
        let file = std::env::temp_dir().join(name);
        let picture = |picture_type, variant| Picture {
            mime_type: "image/jpg".to_owned(),
            picture_type,
            description: String::new(),
            data: test_image(variant),
        };
        let new_cover = TagChanges {
            cover: Some(Arc::new(to_cover(test_image(9)).unwrap())),
            ..Default::default()
        };
        for (before, found, count) in [
            (vec![], None, 1),
            (vec![(PictureType::Other, 1)], Some(1), 1),
            (vec![(PictureType::Artist, 1)], None, 2),
            (
                vec![(PictureType::Artist, 1), (PictureType::CoverFront, 2)],
                Some(2),
                2,
            ),
        ] {
            std::fs::write(&file, b"audio").unwrap();
            let mut tag = Tag::new();
            tag.set_title("Song");
            for (kind, variant) in before {
                tag.add_frame(picture(kind, variant));
            }
            write_tag(&tag, &file).unwrap();
            assert_eq!(read_cover_data(&file).unwrap(), found.map(test_image));

            write_tag_changes(&file, &new_cover).unwrap();
            assert_eq!(read_cover_data(&file).unwrap(), Some(test_image(9)));
            let tag = Tag::read_from_path(&file).unwrap();
            assert_eq!((tag.pictures().count(), tag.title()), (count, Some("Song")));
            assert!(std::fs::read(&file).unwrap().ends_with(b"audio"));
        }
        std::fs::remove_file(&file).unwrap();
    }
}
