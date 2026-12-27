//! What a film or a piece of music says about itself.

use std::path::Path;
use std::time::Duration;

use maia_base::Sockets;
use maia_base::tool::{NOWHERE, Tools};
use maia_base::work::Cancel;

use super::address;
use crate::calendar::Date;

/// A file on a slow disk may take a moment to be read; more is a file that never ends.
const PATIENCE: Duration = Duration::from_secs(15);
/// What `ffprobe` may say. A film with a hundred subtitles says a few hundred kilobytes.
const MOST_SAID: usize = 4 << 20;

/// What a film or a piece of music says about itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probe {
    /// How long it plays, in seconds. 0 when it does not say.
    pub duration: f64,
    /// The size of its picture, as it is shown. A cover is no film.
    pub video: Option<[u32; 2]>,
    /// Whether it has sound.
    pub audio: bool,
    /// Its title.
    pub title: Option<String>,
    /// Who made it.
    pub artist: Option<String>,
    /// The album it is from.
    pub album: Option<String>,
    /// How the picture is stored, or the sound when there is no picture.
    pub codec: String,
    /// How the sound is stored.
    pub audio_codec: String,
    /// When it says it was made, in seconds since 1970.
    pub created: Option<i64>,
}

/// Asks `ffprobe` about a file. None when it is not installed or knows no such file.
pub fn probe(path: &Path, tools: &Tools, cancel: &Cancel) -> Option<Probe> {
    let answer = tools
        .tool("ffprobe")
        .ok()?
        .args([
            "-v",
            "error",
            "-of",
            "flat",
            "-show_format",
            "-show_streams",
        ])
        .arg(address(path))
        .confined(NOWHERE, Sockets::None)
        .timeout(PATIENCE)
        .most_output(MOST_SAID)
        .cancel(cancel)
        .run()
        .ok()?;
    parse_probe(&answer.or_complaint().ok()?)
}

#[derive(Default)]
struct Stream {
    index: String,
    kind: String,
    codec: String,
    width: u32,
    height: u32,
    cover: bool,
    turned: bool,
}

/// Reads the answer of `ffprobe -of flat`: lines of `name="value"`.
pub(crate) fn parse_probe(said: &[u8]) -> Option<Probe> {
    let said = String::from_utf8_lossy(said);
    let mut probe = Probe::default();
    let mut streams: Vec<Stream> = vec![];
    for line in said.lines() {
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let value = unquoted(value.trim());
        if let Some(tag) = name.strip_prefix("format.tags.") {
            take_tag(&mut probe, tag, value);
        } else if name == "format.duration" {
            probe.duration = value.parse().unwrap_or(0.0);
        } else if let Some(rest) = name.strip_prefix("streams.stream.")
            && let Some((index, name)) = rest.split_once('.')
        {
            if streams.last().is_none_or(|stream| stream.index != index) {
                streams.push(Stream {
                    index: index.to_owned(),
                    ..Stream::default()
                });
            }
            if let Some(stream) = streams.last_mut() {
                stream.take(name, value);
            }
        }
    }
    if !probe.duration.is_finite() || probe.duration < 0.0 {
        probe.duration = 0.0;
    }
    let films = |stream: &&Stream| {
        stream.kind == "video" && !stream.cover && stream.width > 0 && stream.height > 0
    };
    let film = streams.iter().find(films);
    let sound = streams.iter().find(|stream| stream.kind == "audio");
    probe.video = film.map(|film| {
        if film.turned {
            [film.height, film.width]
        } else {
            [film.width, film.height]
        }
    });
    probe.audio = sound.is_some();
    probe.audio_codec = sound.map(|sound| sound.codec.clone()).unwrap_or_default();
    let codec = film.map(|film| film.codec.clone());
    probe.codec = codec.unwrap_or_else(|| probe.audio_codec.clone());
    (film.is_some() || sound.is_some()).then_some(probe)
}

impl Stream {
    fn take(&mut self, name: &str, value: String) {
        match name {
            "codec_type" => self.kind = value,
            "codec_name" => self.codec = value,
            "width" => self.width = value.parse().unwrap_or(0),
            "height" => self.height = value.parse().unwrap_or(0),
            "disposition.attached_pic" => self.cover = value == "1",
            // A phone held upright stores its films lying down.
            name if name.ends_with(".rotation") || name == "tags.rotate" => {
                self.turned = value
                    .parse::<f64>()
                    .is_ok_and(|degrees| (degrees.abs() % 180.0 - 90.0).abs() < 1.0);
            }
            _ => {}
        }
    }
}

/// Names of tags come in any case.
fn take_tag(probe: &mut Probe, tag: &str, value: String) {
    let is = |name: &str| tag.eq_ignore_ascii_case(name);
    if value.trim().is_empty() {
        return;
    }
    if is("title") {
        probe.title = Some(value);
    } else if is("artist") {
        probe.artist = Some(value);
    } else if is("album") {
        probe.album = Some(value);
    } else if is("creation_time") {
        probe.created = moment(&value);
    }
}

fn unquoted(value: &str) -> String {
    let inner = value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'));
    let mut out = String::with_capacity(value.len());
    let mut letters = inner.unwrap_or(value).chars();
    while let Some(letter) = letters.next() {
        out.push(match letter {
            '\\' => match letters.next() {
                Some('n') => '\n',
                Some('r') => '\r',
                Some(other) => other,
                None => '\\',
            },
            other => other,
        });
    }
    out
}

/// A time as `ffprobe` writes it, in UTC: `2024-05-01T10:00:00.000000Z`. Cameras whose clock was
/// never set say 1904 or 1970, which is no time.
fn moment(text: &str) -> Option<i64> {
    let mut numbers = text
        .split(|letter: char| !letter.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .map(|part| part.parse::<i64>().ok());
    let mut next = || numbers.next().flatten();
    let (year, month, day) = (next()?, next()?, next()?);
    let (hour, minute, second) = (next()?, next()?, next()?);
    if !(1971..=9999).contains(&year) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let date = Date::new(year, u32::try_from(month).ok()?, u32::try_from(day).ok()?)?;
    Some(date.day() * 86_400 + hour * 3600 + minute * 60 + second)
}
