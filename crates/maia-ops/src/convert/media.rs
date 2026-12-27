//! Sound and video through `ffmpeg`.

use std::io;
use std::path::Path;
use std::time::Duration;

use maia_base::paths;
use maia_base::tool::Tools;
use maia_base::work::Cancel;

use super::Target;
use crate::ffmpeg::{self, ffmpeg, file};
use crate::job::Work;
use crate::job::program::Program;

/// The longest that listing the encoders may take.
const LIST: Duration = Duration::from_secs(20);

/// The encoders this `ffmpeg` has: distributions leave different ones out.
#[derive(Debug, Default)]
pub(super) struct Encoders(Vec<String>);

impl Encoders {
    pub(super) fn of(tools: &Tools, cancel: &Cancel) -> io::Result<Self> {
        let tool = tools.tool("ffmpeg")?.args(["-hide_banner", "-encoders"]);
        let answer = tool.timeout(LIST).cancel(cancel).run()?;
        Ok(Self::listed(&answer.text()))
    }

    /// From lines such as " V....D libx264  libx264 H.264 …", after a legend that ends in dashes.
    fn listed(text: &str) -> Self {
        let lines = text.lines().skip_while(|line| line.trim() != "------");
        let name = |line: &str| {
            let mut words = line.split_whitespace();
            let flags = words.next()?;
            let encodes = flags.len() == 6 && flags.starts_with(['V', 'A', 'S']);
            words.next().filter(|_| encodes).map(str::to_owned)
        };
        Self(lines.skip(1).filter_map(name).collect())
    }

    /// When nothing is known the usual ones are tried.
    fn has(&self, name: &str) -> bool {
        self.0.is_empty() || self.0.iter().any(|known| known == name)
    }

    /// The arguments of the first of `choices` that is there, or `refusal`.
    fn first(&self, choices: &[&[&'static str]], refusal: &str) -> io::Result<Vec<&'static str>> {
        // Each is told as "-c:v name …".
        let has = |choice: &&&[&str]| choice.get(1).is_some_and(|name| self.has(name));
        let choice = choices.iter().find(has);
        choice
            .map(|args| args.to_vec())
            .ok_or_else(|| io::Error::other(refusal.to_owned()))
    }

    fn mp3(&self) -> io::Result<Vec<&'static str>> {
        self.first(
            &[&["-c:a", "libmp3lame", "-q:a", "2", "-id3v2_version", "3"]],
            "this ffmpeg can't write MP3: it has no LAME",
        )
    }

    fn opus(&self) -> io::Result<Vec<&'static str>> {
        let choices: [&[&str]; 2] = [
            &["-c:a", "libopus", "-b:a", "128k"],
            // Its own, which it calls experimental.
            &["-c:a", "opus", "-strict", "-2", "-b:a", "128k"],
        ];
        self.first(&choices, "this ffmpeg can't write Opus sound")
    }

    /// `ffmpeg`'s arguments between the input and the output.
    fn args(&self, to: Target, cover: bool) -> io::Result<Vec<&'static str>> {
        let mut args: Vec<&str> = match to {
            Target::Mp4 | Target::Webm => vec!["-map", "0:v:0", "-map", "0:a:0?"],
            _ if cover => {
                let cover = [
                    "-map",
                    "0:v:0?",
                    "-c:v",
                    "copy",
                    "-disposition:v:0",
                    "attached_pic",
                ];
                [&["-map", "0:a:0"][..], &cover].concat()
            }
            _ => vec!["-map", "0:a:0", "-vn"],
        };
        match to {
            Target::Mp3 | Target::SoundOnly => {
                args.extend(self.mp3()?);
                args.extend(["-f", "mp3"]);
            }
            Target::Opus => {
                args.extend(self.opus()?);
                args.extend(["-f", "opus"]);
            }
            Target::Flac => args.extend(["-c:a", "flac", "-f", "flac"]),
            Target::Mp4 => {
                // Such video cannot have an odd width or height.
                args.extend(["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2"]);
                args.extend(["-pix_fmt", "yuv420p"]);
                let choices: [&[&str]; 3] = [
                    &["-c:v", "libx264", "-crf", "23", "-preset", "medium"],
                    &["-c:v", "libopenh264", "-b:v", "6M"],
                    &["-c:v", "mpeg4", "-q:v", "3"],
                ];
                args.extend(self.first(&choices, "this ffmpeg can't write MP4 video")?);
                args.extend(["-c:a", "aac", "-b:a", "160k"]);
                // What a player needs first comes first, so that it starts at once.
                args.extend(["-movflags", "+faststart", "-f", "mp4"]);
            }
            Target::Webm => {
                let vp9 = ["-c:v", "libvpx-vp9", "-crf", "32", "-b:v", "0"];
                let vp9 = [&vp9[..], &["-row-mt", "1", "-cpu-used", "4"]].concat();
                let choices: [&[&str]; 2] = [&vp9, &["-c:v", "libvpx", "-crf", "10", "-b:v", "4M"]];
                args.extend(self.first(&choices, "this ffmpeg can't write WebM video")?);
                args.extend(self.opus()?);
                args.extend(["-f", "webm"]);
            }
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        }
        Ok(args)
    }
}

/// Converts the sound or video at `source` into the new file `part`. When it is the only one at
/// work, it tells how far it is.
pub(super) fn convert(
    work: &Work<'_>,
    encoders: &Encoders,
    source: &Path,
    to: Target,
    part: &Path,
    alone: bool,
) -> io::Result<()> {
    let source = paths::whole(source)?;
    let length = if alone {
        ffmpeg::length(work.tools, &source, work.state.cancel_signal())
    } else {
        None
    };
    let one = |cover: bool| {
        let tool = ffmpeg(work.tools, part.parent().unwrap_or(part))?
            .arg("-i")
            .arg(file(&source));
        let tool = tool.args(encoders.args(to, cover)?);
        // One that failed may have begun it.
        let tool = tool.arg("-y").arg(file(part));
        ffmpeg::run(Program::new(work.state, tool), work.state, length)
    };
    let holds_cover = matches!(to, Target::Mp3 | Target::Flac);
    match one(holds_cover) {
        // A cover that does not fit into this format: the sound alone.
        Err(error) if holds_cover && error.kind() != io::ErrorKind::Interrupted => one(false),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn having(names: &[&str]) -> Encoders {
        Encoders(names.iter().map(|&name| name.to_owned()).collect())
    }

    #[test]
    fn the_best_encoder_there_is_does_it() {
        let listing = "Encoders:\n V..... = Video\n A..... = Audio\n ------\n \
                       V....D libx264              libx264 H.264\n A....D aac   AAC\n";
        assert_eq!(Encoders::listed(listing).0, ["libx264", "aac"]);
        let video = |names: &[&str], to| {
            let args = having(names).args(to, false).ok()?;
            let at = args.iter().position(|&arg| arg == "-c:v")?;
            Some(args[at + 1])
        };
        for name in ["libx264", "libopenh264", "mpeg4"] {
            assert_eq!(video(&["aac", name], Target::Mp4), Some(name));
        }
        assert_eq!(video(&["mpeg4", "libx264"], Target::Mp4), Some("libx264"));
        assert_eq!(video(&["libvpx", "opus"], Target::Webm), Some("libvpx"));
        assert_eq!(video(&["libvpx"], Target::Webm), None, "no sound for it");
        assert_eq!(
            video(&[], Target::Webm),
            Some("libvpx-vp9"),
            "the usual when not known"
        );
        let own = having(&["opus"]).args(Target::Opus, false).unwrap();
        assert!(own.windows(2).any(|pair| pair == ["-strict", "-2"]));
        let refused = having(&["aac"]).args(Target::Mp3, true).unwrap_err();
        assert!(refused.to_string().contains("LAME"));
    }
}
