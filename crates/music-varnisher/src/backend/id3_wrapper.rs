use std::path::Path;

use id3::{Tag, TagLike, Version, frame::Comment};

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

pub struct TrackTags {
    pub artist: Option<String>,
    pub album: Option<String>,
    pub title: Option<String>,
    pub number: Option<TrackNumber>,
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
    })
}

/// New values for the tags of a file. `None` keeps the current one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagChanges {
    pub artist: Option<String>,
    pub album: Option<String>,
    pub title: Option<String>,
    pub number: Option<TrackNumber>,
}

impl TagChanges {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Writes the file only once, so a failure can't leave it with half of the changes.
pub fn write_tag_changes(file: &Path, changes: &TagChanges) -> Result<(), ErrorType> {
    let mut tag = read_tag_or_new(file);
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
