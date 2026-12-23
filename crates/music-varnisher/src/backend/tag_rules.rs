//! Rules of the user for tags they don't want, like the links and video descriptions that
//! downloaders leave behind. A tag that a rule matches is removed as a whole.

use fancy_regex::Regex;
use id3::{Frame, Tag, frame::Content};
use serde::{Deserialize, Serialize};

/// A tag, as in `COMM`, `TXXX:purl` or `ID3v1`, and a regular expression for its text. An empty
/// pattern matches any text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagRule {
    pub frame: String,
    pub pattern: String,
}

/// Text frames of ID3v2.3 and 2.4, and some that iTunes added.
const TEXT_FRAMES: &[&str] = &[
    "TALB", "TBPM", "TCAT", "TCMP", "TCOM", "TCON", "TCOP", "TDAT", "TDEN", "TDES", "TDLY", "TDOR",
    "TDRC", "TDRL", "TDTG", "TENC", "TEXT", "TFLT", "TGID", "TIME", "TIT1", "TIT2", "TIT3", "TKEY",
    "TKWD", "TLAN", "TLEN", "TMED", "TMOO", "TOAL", "TOFN", "TOLY", "TOPE", "TORY", "TOWN", "TPE1",
    "TPE2", "TPE3", "TPE4", "TPOS", "TPRO", "TPUB", "TRCK", "TRDA", "TRSN", "TRSO", "TSIZ", "TSO2",
    "TSOA", "TSOC", "TSOP", "TSOT", "TSRC", "TSSE", "TSST", "TYER",
];

/// Link frames of ID3v2.3 and 2.4, and the one of podcasts.
const LINK_FRAMES: &[&str] = &[
    "WCOM", "WCOP", "WFED", "WOAF", "WOAR", "WOAS", "WORS", "WPAY", "WPUB",
];

/// Which frames a rule is about.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Selector {
    Text(String),
    Link(String),
    ExtendedText(String),
    ExtendedLink(String),
    Comment,
    Lyrics,
    Id3v1,
}

impl Selector {
    fn parse(frame: &str) -> Result<Self, String> {
        let frame = frame.trim();
        if frame.eq_ignore_ascii_case("ID3v1") {
            return Ok(Self::Id3v1);
        }
        let (id, description) = match frame.split_once(':') {
            Some((id, description)) => (id.trim().to_uppercase(), Some(description.trim())),
            None => (frame.to_uppercase(), None),
        };
        let selector = match (id.as_str(), description) {
            ("TXXX" | "WXXX", None | Some("")) => {
                return Err(format!(
                    "{id} needs a description after a colon, as in {id}:purl"
                ));
            }
            ("TXXX", Some(d)) => Self::ExtendedText(d.to_owned()),
            ("WXXX", Some(d)) => Self::ExtendedLink(d.to_owned()),
            (_, Some(_)) => return Err(format!("only TXXX and WXXX have a description, not {id}")),
            ("COMM", None) => Self::Comment,
            ("USLT", None) => Self::Lyrics,
            (id, None) if TEXT_FRAMES.contains(&id) => Self::Text(id.to_owned()),
            (id, None) if LINK_FRAMES.contains(&id) => Self::Link(id.to_owned()),
            (id, None) => {
                return Err(format!(
                    "{id:?} is not a tag that can be removed by its text. Use a text tag like \
                     TCON, TXXX:<description>, COMM, USLT, a link tag like WOAS, \
                     WXXX:<description>, or ID3v1"
                ));
            }
        };
        Ok(selector)
    }

    fn selects(&self, key: &FrameKey) -> bool {
        match (self, key) {
            (Self::Text(id), FrameKey::Text { id: other }) => id == other,
            (Self::Link(id), FrameKey::Link { id: other, .. }) => id == other,
            (Self::ExtendedText(d), FrameKey::ExtendedText { description }) => {
                d.eq_ignore_ascii_case(description)
            }
            (Self::ExtendedLink(d), FrameKey::ExtendedLink { description }) => {
                d.eq_ignore_ascii_case(description)
            }
            (Self::Comment, FrameKey::Comment { .. })
            | (Self::Lyrics, FrameKey::Lyrics { .. })
            | (Self::Id3v1, FrameKey::Id3v1) => true,
            _ => false,
        }
    }
}

/// One frame of a tag, exactly enough to remove only that one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FrameKey {
    Text {
        id: String,
    },
    /// Several frames can have the same id, with other links
    Link {
        id: String,
        url: String,
    },
    ExtendedText {
        description: String,
    },
    ExtendedLink {
        description: String,
    },
    Comment {
        lang: String,
        description: String,
    },
    Lyrics {
        lang: String,
        description: String,
    },
    /// The whole old tag at the end of the file
    Id3v1,
}

impl FrameKey {
    /// As the user writes it in a rule.
    pub fn label(&self) -> String {
        match self {
            Self::Text { id } | Self::Link { id, .. } => id.clone(),
            Self::ExtendedText { description } => format!("TXXX:{description}"),
            Self::ExtendedLink { description } => format!("WXXX:{description}"),
            Self::Comment { .. } => "COMM".to_owned(),
            Self::Lyrics { .. } => "USLT".to_owned(),
            Self::Id3v1 => "ID3v1".to_owned(),
        }
    }

    /// The key and the text of a frame, for the frames that rules can be about.
    pub fn of(frame: &Frame) -> Option<(Self, String)> {
        let id = frame.id().to_owned();
        let found = match frame.content() {
            Content::Text(text) if id.starts_with('T') && id != "TXXX" => {
                (Self::Text { id }, text.clone())
            }
            Content::ExtendedText(e) => (
                Self::ExtendedText {
                    description: e.description.clone(),
                },
                e.value.clone(),
            ),
            Content::Link(url) => (
                Self::Link {
                    id,
                    url: url.clone(),
                },
                url.clone(),
            ),
            Content::ExtendedLink(l) => (
                Self::ExtendedLink {
                    description: l.description.clone(),
                },
                l.link.clone(),
            ),
            Content::Comment(c) => (
                Self::Comment {
                    lang: c.lang.clone(),
                    description: c.description.clone(),
                },
                c.text.clone(),
            ),
            Content::Lyrics(l) => (
                Self::Lyrics {
                    lang: l.lang.clone(),
                    description: l.description.clone(),
                },
                l.text.clone(),
            ),
            _ => return None,
        };
        Some(found)
    }
}

/// The frames of `tag` that rules can be about, with their text.
pub fn rule_frames(tag: &Tag) -> Vec<(FrameKey, String)> {
    tag.frames().filter_map(FrameKey::of).collect()
}

/// The fields of an ID3v1 tag, one per line.
pub fn id3v1_text(tag: &id3::v1::Tag) -> String {
    let mut fields = vec![
        tag.title.clone(),
        tag.artist.clone(),
        tag.album.clone(),
        tag.year.clone(),
        tag.comment.clone(),
    ];
    fields.extend(tag.genre().map(str::to_owned));
    fields.retain(|f| !f.trim().is_empty());
    fields.join("\n")
}

/// A frame that a rule wants removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnwantedTag {
    pub key: FrameKey,
    /// Shortened, for showing
    pub value: String,
}

const SHOWN_CHARS: usize = 40;

fn shorten(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(SHOWN_CHARS) {
        Some((end, _)) => format!("{}…", &flat[..end]),
        None => flat,
    }
}

/// Checked rules, ready to be used.
#[derive(Debug, Clone, Default)]
pub struct TagRules {
    rules: Vec<(Selector, Regex)>,
}

/// Bounds the work of a pattern that backtracks a lot, as patterns come from the user.
const BACKTRACK_LIMIT: usize = 100_000;

impl TagRules {
    pub fn compile(rules: &[TagRule]) -> Result<Self, String> {
        let mut compiled = Vec::new();
        for rule in rules {
            compiled.push(compile(rule)?);
        }
        Ok(Self { rules: compiled })
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// The frames that a rule matches, in the order of `frames`. A frame with several values
    /// goes if any of them matches. A pattern that gives up counts as no match.
    pub fn unwanted(&self, frames: &[(FrameKey, String)]) -> Vec<UnwantedTag> {
        frames
            .iter()
            .filter(|(key, text)| {
                self.rules.iter().any(|(selector, regex)| {
                    selector.selects(key)
                        && text
                            .split('\0')
                            .any(|value| regex.is_match(value).unwrap_or(false))
                })
            })
            .map(|(key, text)| UnwantedTag {
                key: key.clone(),
                value: shorten(&text.replace('\0', ", ")),
            })
            .collect()
    }
}

fn compile(rule: &TagRule) -> Result<(Selector, Regex), String> {
    let name = || format!("{} {:?}", rule.frame.trim(), rule.pattern);
    let selector = Selector::parse(&rule.frame).map_err(|e| format!("The rule {}: {e}", name()))?;
    let regex = fancy_regex::RegexBuilder::new(&rule.pattern)
        .backtrack_limit(BACKTRACK_LIMIT)
        .build()
        .map_err(|e| format!("The rule {} has an invalid pattern: {e}", name()))?;
    Ok((selector, regex))
}

/// Checks a single rule, for the user to see right away if it can be used.
pub fn check_rule(rule: &TagRule) -> Result<(), String> {
    compile(rule).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(frame: &str, pattern: &str) -> TagRule {
        TagRule {
            frame: frame.to_owned(),
            pattern: pattern.to_owned(),
        }
    }

    fn labels(rules: &[TagRule], frames: &[(FrameKey, String)]) -> Vec<String> {
        let rules = TagRules::compile(rules).unwrap();
        rules
            .unwanted(frames)
            .iter()
            .map(|u| u.key.label())
            .collect()
    }

    fn text(id: &str, value: &str) -> (FrameKey, String) {
        (FrameKey::Text { id: id.to_owned() }, value.to_owned())
    }

    fn extended(description: &str, value: &str) -> (FrameKey, String) {
        let key = FrameKey::ExtendedText {
            description: description.to_owned(),
        };
        (key, value.to_owned())
    }

    #[test]
    fn only_tags_with_matching_text_are_unwanted() {
        let frames = [
            text("TIT2", "Song"),
            text("TCON", "Music"),
            text("TCON", "Rock\0Music"),
            extended("purl", "https://www.youtube.com/watch?v=1"),
            extended("MusicBrainz Album Id", "123"),
            extended("Description", "Subscribe! https://bit.ly/x"),
            (
                FrameKey::Id3v1,
                "Song\nhttps://www.youtube.com/watc".to_owned(),
            ),
        ];
        let rules = [
            rule("tcon", "^Music$"),
            rule("TXXX:PURL", ""),
            rule("TXXX:description", r"(?i)subscribe"),
            rule("ID3v1", "youtube"),
        ];
        assert_eq!(
            labels(&rules, &frames),
            ["TCON", "TCON", "TXXX:purl", "TXXX:Description", "ID3v1"]
        );
        assert!(labels(&[], &frames).is_empty());
    }

    #[test]
    fn links_that_are_not_musicbrainz_can_be_matched() {
        let comment = |text: &str| {
            let key = FrameKey::Comment {
                lang: "eng".to_owned(),
                description: String::new(),
            };
            (key, text.to_owned())
        };
        let frames = [
            comment("https://musicbrainz.org/release/1"),
            comment("see https://www.youtube.com/watch?v=1"),
        ];
        let rules = [rule("COMM", r"https?://(?!musicbrainz\.org)")];
        let rules = TagRules::compile(&rules).unwrap();
        let unwanted = rules.unwanted(&frames);
        assert_eq!(unwanted.len(), 1);
        assert_eq!(unwanted[0].value, "see https://www.youtube.com/watch?v=1");
    }

    #[test]
    fn wrong_rules_are_explained() {
        for (frame, pattern, expected) in [
            ("APIC", "", "is not a tag"),
            ("XYZ1", "", "is not a tag"),
            ("TXXX", "", "needs a description"),
            ("TXXX:", "", "needs a description"),
            ("COMM:x", "", "only TXXX and WXXX"),
            ("COMM", "(unclosed", "invalid pattern"),
        ] {
            let error = check_rule(&rule(frame, pattern)).unwrap_err();
            assert!(error.contains(expected), "{frame}: {error}");
            assert!(TagRules::compile(&[rule(frame, pattern)]).is_err());
        }
        for frame in ["WOAS", "wxxx:Site", "USLT", "id3v1", " TSSE "] {
            assert!(check_rule(&rule(frame, "x")).is_ok(), "{frame}");
        }
    }

    #[test]
    fn long_values_are_shortened() {
        let long = "word ".repeat(30);
        let frames = [extended("description", &long)];
        let rules = TagRules::compile(&[rule("TXXX:description", "")]).unwrap();
        let value = &rules.unwanted(&frames)[0].value;
        assert!(value.ends_with('…') && value.chars().count() == SHOWN_CHARS + 1);
    }
}
