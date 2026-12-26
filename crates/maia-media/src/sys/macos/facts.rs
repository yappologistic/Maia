//! What films and music say about themselves: what the system has noted of a file, and for music
//! on a disk where it takes no notes, what its program for sound reads.

use std::path::Path;
use std::time::Duration;

use maia_base::Sockets;
use maia_base::tool::{NOWHERE, Tools};
use maia_base::work::Cancel;

use crate::facts::Fact;

pub(crate) const CAN: bool = true;

const PATIENCE: Duration = Duration::from_secs(10);

pub(crate) fn read(path: &Path, tools: &Tools, cancel: &Cancel) -> Fact {
    let ask = |name: &str, args: &[&str]| {
        let tool = tools.tool(name).ok()?.args(args).arg(path);
        let answer = tool
            .confined(NOWHERE, Sockets::None)
            .timeout(PATIENCE)
            .most_output(1 << 20)
            .cancel(cancel)
            .run();
        Some(answer.ok()?.text())
    };
    let names = [
        "-name",
        "kMDItemDurationSeconds",
        "-name",
        "kMDItemPixelWidth",
        "-name",
        "kMDItemPixelHeight",
    ];
    let mut fact = noted(&ask("mdls", &names).unwrap_or_default());
    if fact.duration.is_none() {
        fact.duration = heard(&ask("afinfo", &[]).unwrap_or_default());
    }
    fact
}

/// Lines such as `kMDItemPixelWidth = 1920`, with `(null)` for what is not known.
fn noted(said: &str) -> Fact {
    let number = |name: &str| {
        let line = said
            .lines()
            .find(|line| line.trim_start().starts_with(name));
        line?.split_once('=')?.1.trim().parse::<f64>().ok()
    };
    let side = |name| {
        number(name)
            .filter(|side| *side >= 1.0)
            .map(|side| side as u32)
    };
    Fact {
        duration: number("kMDItemDurationSeconds").filter(|duration| *duration > 0.0),
        size: side("kMDItemPixelWidth")
            .zip(side("kMDItemPixelHeight"))
            .map(<[u32; 2]>::from),
        ..Fact::default()
    }
}

/// The line `estimated duration: 12.5 sec`.
fn heard(said: &str) -> Option<f64> {
    let mut lines = said.lines();
    let length = lines.find_map(|line| line.trim().strip_prefix("estimated duration:"))?;
    let length = length.trim().trim_end_matches("sec").trim().parse().ok()?;
    (length > 0.0).then_some(length)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn what_the_programs_say_is_read() {
        let film = "kMDItemDurationSeconds = 12.5\nkMDItemPixelHeight     = 240\n\
                    kMDItemPixelWidth      = 320\n";
        let fact = noted(film);
        assert_eq!((fact.duration, fact.size), (Some(12.5), Some([320, 240])));
        assert_eq!(noted("kMDItemDurationSeconds = (null)\n"), Fact::default());
        assert_eq!(
            heard("File: x\nestimated duration: 1.000000 sec\n"),
            Some(1.0)
        );
        assert_eq!(heard("AudioFileOpen failed"), None);
    }

    #[test]
    fn the_system_knows_how_long_a_sound_is() {
        let folder = Folder::new();
        let sound = folder.file("a.wav", crate::sys::sound());
        let fact = read(&sound, &Tools::system(), &Cancel::new());
        assert!((fact.duration.unwrap() - 0.5).abs() < 0.05, "{fact:?}");
    }
}
