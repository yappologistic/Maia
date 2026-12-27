//! Doing it, for a job.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use maia_base::Sockets;
use maia_base::paths;
use maia_base::tool::Tools;
use maia_base::work::lock;

use super::media::{self, Encoders};
use super::{Conversion, Kind, Target, pdf, renamed};
use crate::job::Work;
use crate::job::program::Program;
use crate::landing;
use crate::magick::{self, Picture, Reading};
use crate::picture::create;
use crate::place::{Place, valid};
use crate::side_by_side::{at_once, each};
use crate::stage::Stage;

/// The quality of JPEG and WebP pictures, of 100.
const QUALITY: &str = "90";

pub(crate) fn run(work: &Work<'_>, conversion: &Conversion) {
    let Conversion { sources, to, .. } = conversion;
    if to.is_one_of_all() {
        let name = conversion.whole_name();
        let first = sources.first().cloned().unwrap_or_default();
        let wanted = first.with_file_name(&name);
        work.state.current_path(&wanted);
        match one_of_all(work, sources, *to, &wanted, &name) {
            Ok(made) => {
                lock(&work.state.ledger).pairs.push((first, made.path()));
                work.state.items.set_done(work.state.items.get().total);
            }
            Err(error) => work.state.problem(&wanted, &error),
        }
        return;
    }
    let cancel = work.state.cancel_signal();
    let encoders = match to.from() {
        Kind::Sound | Kind::Video => Encoders::of(work.tools, cancel).unwrap_or_default(),
        Kind::Picture | Kind::Pdf => Encoders::default(),
    };
    // A video has all processors to itself.
    let at_once = match to {
        Target::Mp4 | Target::Webm => 1,
        _ => at_once(sources.len()),
    };
    let one = |source: &PathBuf| {
        let made = convert(work, source, *to, &encoders, at_once == 1);
        made.map(|made| (source.clone(), made.path()))
    };
    let pairs = each(work, sources, at_once, PathBuf::as_path, one);
    lock(&work.state.ledger).pairs.extend(pairs);
}

/// Converts one file into another beside it.
fn convert(
    work: &Work<'_>,
    source: &Path,
    to: Target,
    encoders: &Encoders,
    alone: bool,
) -> io::Result<Place> {
    let from = Place::new(source)?;
    if to == Target::Pages {
        return split(work, source, &from);
    }
    let name = renamed(source, to);
    let stage = Stage::new(&from, &name)?;
    let part = stage.place("new");
    if to.from() == Kind::Picture {
        picture(
            work,
            &stage,
            source,
            picture_args(to),
            (format(to), &part),
            !alone,
        )?;
    } else {
        if alone {
            work.state.within(Some(0.0));
        }
        media::convert(work, encoders, source, to, &part.path(), alone)?;
    }
    if part.look()?.size == 0 {
        return Err(io::Error::other("nothing came out"));
    }
    landing::beside(&part, &from, &name)
}

fn format(to: Target) -> &'static str {
    match to {
        Target::Png => "PNG",
        Target::Webp => "WEBP",
        _ => "JPEG",
    }
}

fn picture_args(to: Target) -> &'static [&'static str] {
    match to {
        // More would make it twice as large for nothing anyone sees.
        Target::Png => &["-depth", "8"],
        Target::Webp => &["-quality", QUALITY],
        // It can't be seen through: what was becomes white, not black.
        _ => &[
            "-background",
            "white",
            "-alpha",
            "remove",
            "-alpha",
            "off",
            "-quality",
            QUALITY,
        ],
    }
}

/// The upright picture at `source`, through ImageMagick, and through `libheif`'s own program
/// first when ImageMagick can't read a HEIC.
fn picture(
    work: &Work<'_>,
    stage: &Stage,
    source: &Path,
    args: &[&str],
    (format, part): (&str, &Place),
    beside_others: bool,
) -> io::Result<()> {
    let args = [&["-auto-orient"], args].concat();
    let reading = Reading {
        beside_others,
        ..Reading::default()
    };
    let write = |picture: Picture| {
        let to = (format, create(part)?);
        magick::write(work.tools, work.state, picture, reading, &args, to)
    };
    let picture = Picture::open(source)?;
    let is_heif = picture.is_heif();
    match write(picture) {
        Err(error) if is_heif && error.kind() != io::ErrorKind::Interrupted => {
            // No two at work in one folder have the same.
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let next = NEXT.fetch_add(1, Ordering::Relaxed);
            let decoded = stage.place(format!("{next}.png"));
            if !decode(work, source, &decoded)? {
                return Err(error);
            }
            part.unlink()?;
            write(Picture::open(&decoded.path())?)?;
            decoded.unlink()
        }
        other => other,
    }
}

/// Whether `libheif`'s own program is there and could make a PNG of the picture at `source`.
fn decode(work: &Work<'_>, source: &Path, to: &Place) -> io::Result<bool> {
    let tool = |tools: &Tools| {
        let name = ["heif-dec", "heif-convert"]
            .into_iter()
            .find(|name| tools.have(name));
        name.and_then(|name| tools.tool(name).ok())
    };
    let Some(tool) = tool(work.tools) else {
        return Ok(false);
    };
    let tool = tool.confined([to.folder_path()], Sockets::None);
    let tool = tool.arg(paths::whole(source)?).arg(to.path());
    let ended = Program::new(work.state, tool).run(|_| false)?;
    Ok(ended.ok && to.taken())
}

fn one_of_all(
    work: &Work<'_>,
    sources: &[PathBuf],
    to: Target,
    wanted: &Path,
    name: &OsStr,
) -> io::Result<Place> {
    valid(name)?;
    let place = Place::new(wanted)?;
    let stage = Stage::new(&place, name)?;
    let part = stage.place("new");
    if to == Target::MergedPdf {
        merge(work, sources, &part)?;
    } else {
        // Three plain colours: others would need to be explained in the PDF.
        let args = ["-background", "white", "-alpha", "remove", "-alpha", "off"];
        let args = [
            &args[..],
            &[
                "-colorspace",
                "sRGB",
                "-type",
                "TrueColor",
                "-quality",
                QUALITY,
            ],
        ];
        let args = args.concat();
        let at_once = at_once(sources.len());
        let sources: Vec<(usize, &PathBuf)> = sources.iter().enumerate().collect();
        let page = |&(page, source): &(usize, &PathBuf)| {
            let part = stage.place(format!("{page}.jpg"));
            picture(work, &stage, source, &args, ("JPEG", &part), at_once > 1)?;
            Ok(part.path())
        };
        let pages = each(work, &sources, at_once, |(_, source)| source, page);
        work.state.check()?;
        if pages.len() < sources.len() {
            // Not one with pages missing that nobody would miss at first.
            return Err(io::Error::other(
                "it was not made, as not all pictures could be read",
            ));
        }
        pdf::write(&pages, BufWriter::new(create(&part)?))?;
    }
    work.state.check()?;
    landing::beside(&part, &place, name)
}

fn merge(work: &Work<'_>, sources: &[PathBuf], part: &Place) -> io::Result<()> {
    let sources: Vec<PathBuf> = sources
        .iter()
        .map(|source| paths::whole(source))
        .collect::<Result<_, _>>()?;
    let tool = work.tools.tool("pdfunite")?;
    let tool = tool.confined([part.folder_path()], Sockets::None);
    let tool = tool.args(&sources).arg(part.path());
    let ended = Program::new(work.state, tool).run(|_| false)?;
    if !ended.ok || !part.taken() {
        return Err(poppler(&ended.complaint, "they could not be merged"));
    }
    Ok(())
}

/// Makes a folder "name pages" with a PDF for each page of the one at `source`.
fn split(work: &Work<'_>, source: &Path, from: &Place) -> io::Result<Place> {
    let stem = source.file_stem().unwrap_or_default();
    let mut name = stem.to_owned();
    name.push(" pages");
    let stage = Stage::new(from, &name)?;
    let folder = stage.place("pages");
    fs::create_dir(folder.path())?;
    let pages = folder.enter()?;
    let tool = work.tools.tool("pdfseparate")?;
    // Named in the folder itself: a % in its path would be read as a place for the number.
    let tool = tool
        .within(&folder.path())
        .confined([folder.path()], Sockets::None)
        .arg(paths::whole(source)?);
    let ended = Program::new(work.state, tool.arg("%d")).run(|_| false)?;
    if !ended.ok {
        return Err(poppler(&ended.complaint, "it could not be split"));
    }
    let mut count = 0_u64;
    loop {
        let page = pages.beside((count + 1).to_string());
        if !page.taken() {
            break;
        }
        count += 1;
        let mut name = OsString::from(stem);
        name.push(format!(" {count}.pdf"));
        page.move_to(&pages.beside(name))?;
    }
    // Some systems keep a folder where it is while it is open.
    drop(pages);
    if count == 0 {
        return Err(io::Error::other("it has no pages"));
    }
    landing::beside(&folder, from, &name)
}

/// "Syntax Error: Couldn't find trailer dictionary": the first is the cause.
fn poppler(said: &str, otherwise: &str) -> io::Error {
    let first = said.lines().map(str::trim).find(|line| !line.is_empty());
    let first = first.unwrap_or(otherwise);
    let reason = first
        .split_once("rror: ")
        .map_or(first, |(_, reason)| reason);
    io::Error::other(reason.to_owned())
}
