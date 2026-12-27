//! What a sound file says about itself, and what of it is to be changed.

use std::path::PathBuf;

/// One tag, in the order they are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "each is what its name says")]
pub enum Tag {
    Title,
    Artist,
    Album,
    AlbumArtist,
    Track,
    Year,
    Genre,
}

impl Tag {
    /// All of them, in their order.
    pub const ALL: [Self; 7] = [
        Self::Title,
        Self::Artist,
        Self::Album,
        Self::AlbumArtist,
        Self::Track,
        Self::Year,
        Self::Genre,
    ];

    /// What it is called.
    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Artist => "Artist",
            Self::Album => "Album",
            Self::AlbumArtist => "Album artist",
            Self::Track => "Track",
            Self::Year => "Year",
            Self::Genre => "Genre",
        }
    }

    /// The name `ffmpeg` has for it, and the other names files have for it.
    fn keys(self) -> &'static [&'static str] {
        match self {
            Self::Title => &["title"],
            Self::Artist => &["artist"],
            Self::Album => &["album"],
            Self::AlbumArtist => &["album_artist", "albumartist", "album artist"],
            Self::Track => &["track", "tracknumber"],
            Self::Year => &["date", "year"],
            Self::Genre => &["genre"],
        }
    }

    pub(super) fn key(self) -> &'static str {
        self.keys().first().copied().unwrap_or_default()
    }

    /// The name that is usual for it in an Ogg, in the capitals that are usual there.
    pub(super) fn key_in_ogg(self) -> &'static str {
        match self {
            Self::Title => "TITLE",
            Self::Artist => "ARTIST",
            Self::Album => "ALBUM",
            Self::AlbumArtist => "ALBUMARTIST",
            Self::Track => "TRACKNUMBER",
            Self::Year => "DATE",
            Self::Genre => "GENRE",
        }
    }

    pub(super) fn of(key: &str) -> Option<Self> {
        let same = |known: &&str| known.eq_ignore_ascii_case(key);
        Self::ALL
            .into_iter()
            .find(|tag| tag.keys().iter().any(same))
    }
}

/// The tags of a file. One that it does not have is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tags {
    values: [String; Tag::ALL.len()],
    /// Whether it holds a cover.
    pub cover: bool,
}

impl Tags {
    /// The value of `tag`.
    pub fn get(&self, tag: Tag) -> &str {
        self.values.get(tag as usize).map_or("", String::as_str)
    }

    /// Sets the value of `tag`.
    pub fn set(&mut self, tag: Tag, value: impl Into<String>) {
        if let Some(old) = self.values.get_mut(tag as usize) {
            *old = value.into();
        }
    }

    /// The track for the name of a file, so that names sort: "03" for "3/12".
    pub fn track_number(&self) -> String {
        let track = self.get(Tag::Track);
        let track = track.split('/').next().unwrap_or_default().trim();
        match track.parse::<u32>() {
            Ok(track) => format!("{track:02}"),
            Err(_) => track.to_owned(),
        }
    }

    /// From what `ffprobe -of flat` prints about the tags of the file and its streams. Ogg keeps
    /// them with the first stream.
    pub(super) fn of(flat: &str) -> Self {
        let mut tags = Self::default();
        for line in flat.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            if key.ends_with(".disposition.attached_pic") {
                tags.cover |= unquoted(value) == "1";
                continue;
            }
            let own = key.strip_prefix("format.tags.");
            let own = own.or_else(|| key.strip_prefix("streams.stream.0.tags."));
            let Some(tag) = own.and_then(Tag::of) else {
                continue;
            };
            if tags.get(tag).is_empty() {
                tags.set(tag, unquoted(value).trim());
            }
        }
        tags
    }
}

/// A value without its quotes and the backslashes that `ffprobe` puts before what a shell would
/// read something into.
fn unquoted(value: &str) -> String {
    let value = value.trim();
    let inside = value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'));
    let mut text = String::new();
    let mut chars = inside.unwrap_or(value).chars();
    while let Some(char) = chars.next() {
        text.extend(match char {
            '\\' => match chars.next() {
                Some('n') => Some('\n'),
                Some('r') => Some('\r'),
                other => other,
            },
            _ => Some(char),
        });
    }
    text
}

/// What becomes of the cover.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Cover {
    /// Each file keeps its own.
    #[default]
    Keep,
    /// This picture, in the files that can hold one.
    Set(PathBuf),
    /// None any more.
    Remove,
}

/// What is to be changed in some files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// Tags and their new values; an empty one takes the tag away.
    pub tags: Vec<(Tag, String)>,
    /// The cover.
    pub cover: Cover,
}

impl Changes {
    /// Whether nothing is to be changed.
    pub fn is_empty(&self) -> bool {
        self.tags.is_empty() && self.cover == Cover::Keep
    }
}

/// The value of `tag` that all files share, `None` when they differ.
pub fn shared(all: &[Tags], tag: Tag) -> Option<&str> {
    let (first, rest) = all.split_first()?;
    let value = first.get(tag);
    rest.iter()
        .all(|tags| tags.get(tag) == value)
        .then_some(value)
}

/// What typing means for files with the tags `all`: each value that some file does not have yet.
/// `None` is a field nobody typed in, which leaves every file its own.
pub fn changes(all: &[Tags], typed: &[(Tag, Option<String>)]) -> Vec<(Tag, String)> {
    let new = typed.iter().filter_map(|(tag, value)| {
        let value = value.as_ref()?.trim();
        let changes = all.iter().any(|tags| tags.get(*tag) != value);
        changes.then(|| (*tag, value.to_owned()))
    });
    new.collect()
}
