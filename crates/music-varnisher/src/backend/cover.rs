//! Cover images: reading them from tracks and files, and checking what they are.

use std::{
    fs,
    hash::{DefaultHasher, Hasher},
    io::Read,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{backend::id3_wrapper::read_cover_data, paths::is_plain_name};

/// Every track gets its own copy, so anything bigger is likely a mistake.
pub const MAX_COVER_BYTES: u64 = 10 * 1024 * 1024;

/// Images with these names (and any case) belong to the album.
const FOLDER_IMAGE_NAMES: &[&str] = &["cover", "folder", "front", "album"];
const FOLDER_IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png"];

/// What can be said about a cover without keeping the image itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverInfo {
    /// The same for the same bytes
    pub id: String,
    /// `None` if it isn't a JPEG or PNG image, or a damaged one
    pub size: Option<(u32, u32)>,
}

/// An image that can be written to tracks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cover {
    pub mime_type: &'static str,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CoverSource {
    /// Inside of this track
    Track {
        file: String,
    },
    /// An image file next to the tracks
    Folder {
        file: String,
    },
    /// Picked by the user, from anywhere
    Image {
        path: PathBuf,
    },
    Download {
        path: PathBuf,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverRef {
    /// To notice if the image was replaced in the meantime
    pub id: String,
    pub source: CoverSource,
}

pub fn describe_cover(data: &[u8]) -> CoverInfo {
    let mut hasher = DefaultHasher::new();
    hasher.write(data);
    CoverInfo {
        id: format!("{:016x}-{}", hasher.finish(), data.len()),
        size: image_type_and_size(data).map(|(_, size)| size),
    }
}

/// Checks the content, as file extensions and MIME types in tags are often wrong.
fn image_type_and_size(data: &[u8]) -> Option<(&'static str, (u32, u32))> {
    let (mime_type, size) = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        ("image/png", png_size(data)?)
    } else if data.starts_with(&[0xff, 0xd8, 0xff]) {
        ("image/jpeg", jpeg_size(data)?)
    } else {
        return None;
    };
    (size.0 > 0 && size.1 > 0).then_some((mime_type, size))
}

fn png_size(data: &[u8]) -> Option<(u32, u32)> {
    let number = |at: usize| Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?));
    (data.get(12..16)? == b"IHDR").then_some((number(16)?, number(20)?))
}

fn jpeg_size(data: &[u8]) -> Option<(u32, u32)> {
    let number = |at: usize| Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?));
    let mut at = 2;
    loop {
        if *data.get(at)? != 0xff {
            return None;
        }
        match *data.get(at + 1)? {
            // Padding
            0xff => at += 1,
            // Without content
            0x01 | 0xd0..=0xd8 => at += 2,
            // The frame header, which comes before the image data
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                return Some((number(at + 7)?.into(), number(at + 5)?.into()));
            }
            0xd9 | 0xda => return None,
            _ => at += 2 + usize::from(number(at + 2)?),
        }
    }
}

pub fn to_cover(data: Vec<u8>) -> Result<Cover, String> {
    if data.len() as u64 > MAX_COVER_BYTES {
        return Err("the image is bigger than 10 MB".to_owned());
    }
    let (mime_type, _) =
        image_type_and_size(&data).ok_or("it is not a JPEG or PNG image, or it is damaged")?;
    Ok(Cover { mime_type, data })
}

pub fn read_image(path: &Path) -> Result<Cover, String> {
    let describe = |e: std::io::Error| format!("cannot read {path:?}: {e}");
    let mut data = Vec::new();
    fs::File::open(path)
        .map_err(describe)?
        .take(MAX_COVER_BYTES + 1)
        .read_to_end(&mut data)
        .map_err(describe)?;
    to_cover(data).map_err(|e| format!("cannot use {path:?}: {e}"))
}

/// Images that belong to the album, sorted by name. Unusable ones are left out.
pub fn find_folder_images(dir: &Path) -> std::io::Result<Vec<(String, CoverInfo)>> {
    let mut images = Vec::new();
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if is_folder_image(&name)
            && let Ok(cover) = read_image(&dir.join(&name))
        {
            images.push((name, describe_cover(&cover.data)));
        }
    }
    images.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(images)
}

fn is_folder_image(file_name: &str) -> bool {
    file_name
        .to_lowercase()
        .rsplit_once('.')
        .is_some_and(|(name, extension)| {
            FOLDER_IMAGE_NAMES.contains(&name) && FOLDER_IMAGE_EXTENSIONS.contains(&extension)
        })
}

/// Loads a cover of the folder `dir`, and makes sure that it is still the same image.
pub fn load_cover(dir: &Path, cover: &CoverRef) -> Result<Cover, String> {
    let loaded = match &cover.source {
        CoverSource::Track { file } if is_plain_name(file) => read_cover_data(&dir.join(file))
            .map_err(|e| format!("cannot read {file:?}: {e}"))
            .and_then(|data| data.ok_or(format!("{file:?} has no cover anymore")))
            .and_then(to_cover)?,
        CoverSource::Folder { file } if is_plain_name(file) && is_folder_image(file) => {
            read_image(&dir.join(file))?
        }
        CoverSource::Image { path } | CoverSource::Download { path } if path.is_absolute() => {
            read_image(path)?
        }
        source => return Err(format!("invalid cover: {source:?}")),
    };
    if describe_cover(&loaded.data).id != cover.id {
        return Err("the image was changed in the meantime, choose it again".to_owned());
    }
    Ok(loaded)
}

/// Small but valid headers, different for every `variant`.
#[doc(hidden)]
pub fn test_image(variant: u8) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend([0, 0, 2, 88, 0, 0, 2, 88, variant]);
    png
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_and_size_come_from_the_content() {
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2];
        jpeg.extend([0xff, 0xc0, 0, 11, 8, 2, 208, 5, 0, 1, 0, 0, 0]);
        let cover = to_cover(jpeg.clone()).unwrap();
        assert_eq!(cover.mime_type, "image/jpeg");
        assert_eq!(describe_cover(&jpeg).size, Some((1280, 720)));
        assert_eq!(to_cover(test_image(1)).unwrap().mime_type, "image/png");
        assert_eq!(describe_cover(&test_image(1)).size, Some((600, 600)));

        for end in 0..jpeg.len() - 6 {
            assert!(to_cover(jpeg[..end].to_vec()).is_err(), "cut off at {end}");
        }
        assert!(to_cover(b"RIFF....WEBP".to_vec()).is_err());
        assert_ne!(
            describe_cover(&test_image(1)).id,
            describe_cover(&test_image(2)).id
        );
    }

    #[test]
    fn only_known_image_names_are_read() {
        assert!(is_folder_image("Cover.JPG") && is_folder_image("folder.png"));
        assert!(!is_folder_image("cover.txt") && !is_folder_image("me.jpg"));
        for source in [
            CoverSource::Folder {
                file: "../cover.jpg".to_owned(),
            },
            CoverSource::Folder {
                file: "private.jpg".to_owned(),
            },
            CoverSource::Track {
                file: "../a.mp3".to_owned(),
            },
            CoverSource::Image {
                path: "cover.jpg".into(),
            },
        ] {
            let cover = CoverRef {
                id: String::new(),
                source,
            };
            let error = load_cover(Path::new("/"), &cover).unwrap_err();
            assert!(error.starts_with("invalid cover"), "{error}");
        }
    }
}
