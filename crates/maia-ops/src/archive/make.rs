//! Making archives.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::Sockets;
use maia_base::names::{from_bytes, number_at};
use maia_base::work::lock;

use super::lock::Locked;
use super::names::{ends, ends_in};
use super::programs::bsdtar;
use super::{Names, Secret, gather, literal, seven, streams, unpack, work_with};
use crate::job::Work;
use crate::job::program::Program;
use crate::landing;
use crate::place::{Place, folded, valid};
use crate::stage::Stage;

/// What a new archive can be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// Opens everywhere.
    Zip,
    /// Keeps permissions, links and owners.
    TarGz,
    /// Smaller, and slower to make.
    TarXz,
    /// Smallest.
    Seven,
}

impl Format {
    /// Every one, in the order they are offered.
    pub const ALL: [Self; 4] = [Self::Zip, Self::TarGz, Self::TarXz, Self::Seven];

    /// ".tar.gz", for the name of the archive.
    pub fn ending(self) -> &'static str {
        match self {
            Self::Zip => ".zip",
            Self::TarGz => ".tar.gz",
            Self::TarXz => ".tar.xz",
            Self::Seven => ".7z",
        }
    }

    /// "Zip", as it is offered.
    pub fn label(self) -> &'static str {
        match self {
            Self::Zip => "Zip",
            Self::TarGz => "Tar.gz",
            Self::TarXz => "Tar.xz",
            Self::Seven => "7-Zip",
        }
    }

    /// The one that a name asks for with its ending.
    pub fn of(name: impl AsRef<OsStr>) -> Option<Self> {
        let asked = |format: &Self| ends(name.as_ref(), format.ending().as_bytes());
        Self::ALL.into_iter().find(asked)
    }

    /// Whether it can have a password.
    pub fn takes_password(self) -> bool {
        matches!(self, Self::Zip | Self::Seven)
    }
}

/// How hard to press.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(missing_docs, reason = "each is the word itself")]
pub enum Level {
    Fast,
    #[default]
    Normal,
    Smallest,
}

impl Level {
    /// Every one, in the order they are offered.
    pub const ALL: [Self; 3] = [Self::Fast, Self::Normal, Self::Smallest];

    /// The word for it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Fast => "Fast",
            Self::Normal => "Normal",
            Self::Smallest => "Smallest",
        }
    }

    /// The programs' own number: zstd counts to 19 and starts at 3, the others count to 9.
    fn number(self, zstd: bool) -> u8 {
        match (self, zstd) {
            (Self::Fast, _) => 1,
            (Self::Normal, true) => 3,
            (Self::Normal, false) => 6,
            (Self::Smallest, true) => 19,
            (Self::Smallest, false) => 9,
        }
    }
}

/// What bsdtar is told to make an archive of the kind its name asks for.
pub(super) struct Making {
    format: &'static str,
    /// The flag for the compression around it, and what that is called among the options.
    filter: Option<(&'static str, &'static str)>,
}

impl Making {
    pub(super) fn of(name: &OsStr) -> Self {
        let any = |endings: &[&[u8]]| ends_in(name, endings);
        let format = if any(&[b".zip", b".cbz"]) {
            "zip"
        } else if any(&[b".7z"]) {
            "7zip"
        } else {
            "pax"
        };
        let filter = if any(&[b".gz", b".tgz"]) {
            Some(("-z", "gzip"))
        } else if any(&[b".xz", b".txz"]) {
            Some(("-J", "xz"))
        } else if any(&[b".bz2", b".tbz2", b".tbz"]) {
            Some(("-j", "bzip2"))
        } else if any(&[b".zst", b".tzst"]) {
            Some(("--zstd", "zstd"))
        } else {
            None
        };
        Self { format, filter }
    }

    /// What it is told when it gets what goes in as a stream, whose names are in every script.
    pub(super) fn args_for_streams(&self, level: Level) -> Vec<OsString> {
        let names = (self.format == "zip").then_some("zip:hdrcharset=UTF-8");
        self.args(level, names)
    }

    fn args(&self, level: Level, more: Option<&str>) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec!["--format".into(), self.format.into()];
        args.extend(self.filter.map(|(flag, _)| flag.into()));
        let presses = match (self.format, self.filter) {
            (_, Some((_, filter))) => Some(filter),
            ("zip" | "7zip", _) => Some(self.format),
            _ => None,
        };
        let mut options = Vec::new();
        if let Some(presses) = presses {
            let number = level.number(presses == "zstd");
            options.push(format!("{presses}:compression-level={number}"));
        }
        options.extend(more.map(str::to_owned));
        if !options.is_empty() {
            args.extend(["--options".into(), options.join(",").into()]);
        }
        args
    }
}

/// What the folder is named after that an archive is made in: not after the archive, as a program
/// has to be told of it, and that may be long or in letters it does not know.
pub(super) const STAGED: &str = "archive";

/// What goes into an archive and how.
#[derive(Clone, Copy, Debug)]
pub(super) struct Packing<'a> {
    /// The folder with what goes in.
    pub(super) folder: &'a Path,
    /// The names in it that do.
    pub(super) names: &'a [OsString],
    /// An archive whose contents come along, but for these.
    pub(super) along: Option<(&'a Path, &'a [PathBuf])>,
    pub(super) level: Level,
    pub(super) locked: Locked,
    pub(super) password: Option<&'a Secret>,
    /// How many bytes this is to be read.
    pub(super) bytes: u64,
}

/// Packs into the new file `archive`, of the kind that its name says. Reading what goes in counts
/// as bytes done.
pub(super) fn pack(work: &Work<'_>, archive: &Path, packing: &Packing<'_>) -> io::Result<()> {
    let state = work.state;
    let from = state.bytes.get().done;
    let name = archive.file_name().unwrap_or_default();
    let program = |tool| Program::new(state, tool).reads(from, packing.bytes);
    let by_stream = work.archives.by_stream;
    let locked = packing.locked;
    let is_for_seven = by_stream || matches!(locked, Locked::Seven { .. });
    if let Some(password) = packing
        .password
        .filter(|_| locked != Locked::No && is_for_seven)
    {
        let level = format!("-mx={}", packing.level.number(false));
        let tool = seven(work.tools)?
            .within(packing.folder)
            .args(["a", "-bso0", "-bsp0", "-y", "-snl", "-spd", level.as_str()])
            .arg(match locked {
                Locked::Seven { .. } => "-t7z",
                _ => "-tzip",
            })
            .args(locked.args())
            .arg("--")
            .arg(archive)
            .args(packing.names);
        return work_with(program(tool), state, Some((password, 4)));
    }
    if by_stream {
        return streams::pack(work, archive, packing);
    }
    let names = Names::new(packing.names, 0);
    let temporary = std::env::temp_dir();
    let tool = bsdtar(work.tools)?
        .arg("-cvf")
        .arg(archive)
        .args(Making::of(name).args(packing.level, locked.option()))
        .arg("-C")
        .arg(packing.folder)
        .args(["--null", "-T"])
        // It reads the archive that it adds to, which may be a stranger's. A 7z it puts together
        // in the folder for temporary files.
        .confined([archive.parent().unwrap_or(archive), &temporary], Sockets::None);
    let tool = names.hand_to(tool)?;
    let tool = if let Some((along, but)) = packing.along {
        // From the top of the archive only, and one on each line: that is all it reads.
        let anchored = but.iter().map(|path| {
            let mut pattern = OsString::from("^");
            pattern.push(literal(path));
            pattern
        });
        let without = Names::new(anchored, b'\n');
        let mut arg = OsString::from("@");
        arg.push(along);
        without.hand_to(tool.arg("-X"))?.arg(arg)
    } else {
        tool
    };
    let password = packing.password.filter(|_| locked != Locked::No);
    work_with(program(tool), state, password.map(|password| (password, 1)))
}

/// Compresses `sources` into the new archive `to`, for a job.
pub(crate) fn compress(
    work: &Work<'_>,
    sources: &[PathBuf],
    to: &Path,
    level: Level,
    password: Option<&Secret>,
) {
    work.state.current_path(to);
    match compress_all(work, sources, to, level, password) {
        Ok(made) => {
            if let Some(password) = password {
                work.archives.set_password(&made.path(), password.clone());
            }
            let made = (to.to_path_buf(), made.path());
            lock(&work.state.ledger).pairs.push(made);
            let all = work.state.items.get().total;
            work.state.items.set_done(all);
        }
        Err(error) => unpack::trouble(work, to, &error),
    }
}

fn compress_all(
    work: &Work<'_>,
    sources: &[PathBuf],
    to: &Path,
    level: Level,
    password: Option<&Secret>,
) -> io::Result<Place> {
    let to = Place::new(to)?;
    let name = valid(to.name())?;
    let locked = match (password, Format::of(name)) {
        (None, _) => Locked::No,
        (Some(_), Some(Format::Seven)) => Locked::Seven { names: true },
        (Some(_), Some(Format::Zip)) => Locked::ZipAes,
        // Better none than one that only seems to be locked.
        (Some(_), _) => return Err(io::Error::other("Only zip and 7z take a password")),
    };
    let bytes = gather::bytes_of(work, sources);
    work.state.bytes.set_total(bytes);
    let stage = Stage::new(&to, STAGED.as_ref())?;
    let first = sources.first().and_then(|source| source.parent());
    let folder = first.ok_or(io::ErrorKind::InvalidInput)?;
    let inside = sources
        .iter()
        .any(|source| to.folder_path().starts_with(source));
    let together = sources.iter().all(|source| source.parent() == Some(folder));
    let gathered = stage.path().join("gathered");
    let from_there = together && !inside;
    let (folder, names) = if from_there {
        let names = sources.iter().filter_map(|source| source.file_name());
        (folder, names.map(OsStr::to_owned).collect())
    } else {
        fs::create_dir(&gathered)?;
        let names = apart(sources, stage.is_caseless());
        for (source, name) in sources.iter().zip(&names) {
            gather::lay(work, source, &gathered.join(name)).map_err(|failure| failure.said())?;
        }
        (gathered.as_path(), names)
    };
    let archive = stage.place(name);
    let packing = Packing {
        folder,
        names: &names,
        along: None,
        level,
        locked,
        password,
        bytes,
    };
    pack(work, &archive.path(), &packing)?;
    work.state.check()?;
    if from_there {
        let tar = Making::of(name).format == "pax" && !work.archives.by_stream;
        gather::note_left_out(work, sources, tar);
    }
    work.state.settling();
    // Only somebody who may write to a file can have all of it reach the disk everywhere.
    let made = fs::File::options().write(true).open(archive.path())?;
    made.sync_data()?;
    drop(made);
    landing::beside(&archive, &to, name)
}

/// A name for each source, no two alike: things from several folders may have the same. On a
/// `caseless` disk small and capital letters are.
fn apart(sources: &[PathBuf], caseless: bool) -> Vec<OsString> {
    let known = |name: &OsStr| {
        if caseless {
            folded(name).into()
        } else {
            name.to_owned()
        }
    };
    let mut taken = HashSet::new();
    let names = sources.iter().map(|source| {
        let name = source.file_name().unwrap_or_default();
        let name = free(name, |name| taken.contains(&known(name)));
        taken.insert(known(&name));
        name
    });
    names.collect()
}

/// `name`, or the next with a number that is not `taken`.
pub(crate) fn free(name: &OsStr, taken: impl Fn(&OsStr) -> bool) -> OsString {
    let bytes = name.as_encoded_bytes();
    let (stem, ending) = bytes.split_at(number_at(bytes));
    let mut free = name.to_owned();
    let mut number = 0_u64;
    while taken(&free) {
        number += 1;
        let number = format!(" ({number})");
        free = from_bytes([stem, number.as_bytes(), ending].concat());
    }
    free
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn things_of_one_name_are_kept_apart() {
        let sources = ["/a/x.txt", "/b/x.txt", "/c/x (1).txt", "/d/x.txt", "/a/y"];
        let names = apart(&sources.map(PathBuf::from), false);
        assert_eq!(
            names,
            ["x.txt", "x (1).txt", "x (1) (1).txt", "x (2).txt", "y"]
        );
        let sources = ["/a/x", "/b/X", "/b/y"].map(PathBuf::from);
        assert_eq!(apart(&sources, false), ["x", "X", "y"]);
        assert_eq!(apart(&sources, true), ["x", "X (1)", "y"]);
    }

    #[test]
    fn a_name_says_what_is_made() {
        let args = |name: &str, level, locked: Locked| {
            let args = Making::of(OsStr::new(name)).args(level, locked.option());
            args.join(OsStr::new(" ")).into_string().unwrap()
        };
        let (no, normal) = (Locked::No, Level::Normal);
        assert_eq!(args("a.tar", normal, no), "--format pax");
        let zst = "--format pax --zstd --options zstd:compression-level=19";
        assert_eq!(args("a.TZST", Level::Smallest, no), zst);
        let gz = "--format pax -z --options gzip:compression-level=1";
        assert_eq!(args("a.tar.gz", Level::Fast, no), gz);
        let zip = "--format zip --options zip:compression-level=6,zip:encryption=aes256";
        assert_eq!(args("a.zip", normal, Locked::ZipAes), zip);
        let stream = Making::of(OsStr::new("a.zip")).args_for_streams(normal);
        assert_eq!(
            stream.last().unwrap(),
            "zip:compression-level=6,zip:hdrcharset=UTF-8"
        );
        assert_eq!(Format::of("x.TAR.XZ"), Some(Format::TarXz));
        assert_eq!((Format::of("x.rar"), Format::of(".zip")), (None, None));
    }
}
