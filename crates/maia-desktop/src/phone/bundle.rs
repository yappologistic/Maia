//! A folder as a zip, written while it is sent.

use std::ffi::OsString;
use std::fs::{self, Metadata};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use maia_base::files::open_plain;

use super::zip::{Entry, Kind, Zip};
use super::{Item, Offer};
use crate::sys::program::{make_private, mode_of};

/// What is in a folder that is sent.
pub(super) struct Bundle {
    parts: Vec<Part>,
    /// The cleaned copies among them, which go when it is done.
    _copies: Option<Copies>,
}

struct Part {
    /// Its path in the zip.
    name: Vec<u8>,
    /// Where its content is: a cleaned copy for a picture.
    from: PathBuf,
    kind: Kind,
    mode: u32,
    changed: SystemTime,
    size: u64,
}

/// A folder of cleaned copies.
struct Copies(PathBuf);

impl Drop for Copies {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Copies {
    fn new(offer: &Offer) -> io::Result<Self> {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("phone-{}-{count}", std::process::id());
        // On the disk: the pictures of a journey are gigabytes.
        fs::create_dir_all(&offer.temporary)?;
        let folder = offer.temporary.join(name);
        make_private(&folder)?;
        Ok(Self(folder))
    }
}

/// Reads until the sharing ends.
struct Shared<'a, R> {
    from: R,
    is_over: &'a dyn Fn() -> bool,
}

impl<R: Read> Read for Shared<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if (self.is_over)() {
            return Err(over());
        }
        self.from.read(buffer)
    }
}

fn over() -> io::Error {
    // "Interrupted" would be tried again.
    io::ErrorKind::ConnectionAborted.into()
}

/// What it is in a zip; `None` for a pipe and the like, which has no content to send.
fn kind_of(about: &Metadata) -> Option<Kind> {
    if about.is_dir() {
        Some(Kind::Folder)
    } else if about.is_symlink() {
        Some(Kind::Link)
    } else {
        about.is_file().then_some(Kind::File)
    }
}

/// The names in `folder`, the last one first.
fn names_in(folder: &Path) -> Vec<OsString> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut names: Vec<_> = entries.map(|entry| entry.file_name()).collect();
    names.sort_unstable_by(|a, b| b.cmp(a));
    names
}

impl Bundle {
    /// Looks at all that is in the folder of `item`. With `clean`, its pictures go in without
    /// their place; it fails when one cannot be cleaned, or the sharing ended.
    pub(super) fn gather(
        offer: &Offer,
        item: &Item,
        clean: bool,
        is_over: &dyn Fn() -> bool,
    ) -> io::Result<Self> {
        let copies = clean.then(|| Copies::new(offer)).transpose()?;
        let mut parts: Vec<Part> = Vec::new();
        let top = item.path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        // What is still to go in, with its name in the zip; the last comes first.
        let mut waiting = vec![(item.path.clone(), top.as_encoded_bytes().to_vec())];
        while let Some((path, mut name)) = waiting.pop() {
            if is_over() {
                return Err(over());
            }
            // The folder itself may be a link to one. What is gone by now is left out.
            let about = if parts.is_empty() {
                fs::metadata(&path)
            } else {
                fs::symlink_metadata(&path)
            };
            let Ok(about) = about else { continue };
            let Some(kind) = kind_of(&about) else {
                continue;
            };
            if kind == Kind::Folder {
                name.push(b'/');
                waiting.extend(names_in(&path).into_iter().map(|inner| {
                    let within = [&name, inner.as_encoded_bytes()].concat();
                    (path.join(inner), within)
                }));
            }
            let (mut from, mut size) = (path, about.len());
            let copies = copies.as_ref().filter(|_| kind == Kind::File);
            if let Some(copies) = copies.filter(|_| offer.cleaner.applies(&from)) {
                let bytes = offer.cleaner.clean(&from).map_err(io::Error::other)?;
                from = copies.0.join(parts.len().to_string());
                size = bytes.len() as u64;
                fs::write(&from, bytes)?;
            }
            parts.push(Part {
                name,
                from,
                kind,
                mode: mode_of(&about),
                changed: about.modified().unwrap_or(UNIX_EPOCH),
                size,
            });
        }
        if parts.is_empty() {
            return Err(io::ErrorKind::NotFound.into());
        }
        Ok(Self {
            parts,
            _copies: copies,
        })
    }

    /// Writes the zip. Says whether all could be read; fails when the phone went away, a file
    /// broke off or the sharing ended.
    pub(super) fn write(
        &self,
        to: &mut impl Write,
        is_over: &dyn Fn() -> bool,
    ) -> io::Result<bool> {
        let mut zip = Zip::new(BufWriter::with_capacity(128 << 10, to));
        let mut is_whole = true;
        for part in &self.parts {
            let entry = Entry {
                name: &part.name,
                kind: part.kind,
                mode: part.mode,
                changed: part.changed,
                size: part.size,
            };
            match part.kind {
                Kind::Folder => zip.add(&entry, &mut io::empty())?,
                Kind::Link => match fs::read_link(&part.from) {
                    Ok(target) => zip.add(&entry, &mut target.as_os_str().as_encoded_bytes())?,
                    Err(_) => is_whole = false,
                },
                Kind::File => match open_plain(&part.from) {
                    // One that grows meanwhile is sent as long as it was.
                    Some(file) => {
                        let from = file.take(part.size);
                        zip.add(&entry, &mut Shared { from, is_over })?;
                    }
                    None => is_whole = false,
                },
            }
        }
        zip.finish()?;
        Ok(is_whole)
    }
}
