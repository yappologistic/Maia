//! A folder as a zip, written by bsdtar while it is sent.

use std::ffi::OsString;
use std::fs;
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdout, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::UNIX_EPOCH;

use maia_base::tool::{Running, Tool};

use super::{Item, Offer};
use crate::sys::program::{make_private, mode_of, packer};

/// bsdtar at work. Reading gives the zip; dropping it ends the work.
pub(super) struct Packing {
    running: Running,
    zip: ChildStdout,
    /// The cleaned copies it reads, which go when it is done.
    _copies: Option<Copies>,
}

impl Read for Packing {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.zip.read(buffer)
    }
}

impl Packing {
    /// Begins to pack the folder of `item`. With `clean`, its pictures go in without their
    /// place; when one cannot be cleaned, nothing is packed.
    pub(super) fn start(
        offer: &Offer,
        item: &Item,
        clean: bool,
        is_over: &dyn Fn() -> bool,
    ) -> io::Result<Self> {
        let copies = clean
            .then(|| Copies::make(offer, item, is_over))
            .transpose()?;
        // Names in a zip are UTF-8, and bsdtar takes them for what the language says they are.
        let tool = Tool::program(&packer(&offer.tools)?)?.env("LC_ALL", "C.UTF-8");
        let tool = tool.args(["-cf", "-", "--format", "zip"]);
        let tool = if let Some(copies) = &copies {
            let mut list = OsString::from("@");
            list.push(copies.list());
            tool.arg(list)
        } else {
            let folder = item.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
            let name = item.path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
            // One that starts with @ would be an archive to copy from.
            let name = if name.as_encoded_bytes().first() == Some(&b'@') {
                Path::new(".").join(name).into_os_string()
            } else {
                name.to_owned()
            };
            tool.arg("-C").arg(folder).arg("--").arg(name)
        };
        let mut running = tool.start(Stdio::null(), Stdio::piped(), Stdio::null())?;
        let zip = running
            .child
            .stdout
            .take()
            .ok_or(io::ErrorKind::BrokenPipe)?;
        Ok(Self {
            running,
            zip,
            _copies: copies,
        })
    }

    /// Whether bsdtar says that all went in. Asked once everything was read.
    pub(super) fn is_whole(&mut self) -> bool {
        self.running
            .child
            .wait()
            .is_ok_and(|status| status.success())
    }
}

/// A folder as a list for bsdtar in which each picture's content comes from a cleaned copy.
struct Copies(PathBuf);

impl Drop for Copies {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Copies {
    fn list(&self) -> PathBuf {
        self.0.join("list")
    }

    /// Fails when a picture cannot be cleaned, or the sharing ended.
    fn make(offer: &Offer, item: &Item, is_over: &dyn Fn() -> bool) -> io::Result<Self> {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("phone-{}-{count}", std::process::id());
        // On the disk: the pictures of a journey are gigabytes.
        fs::create_dir_all(&offer.temporary)?;
        let folder = offer.temporary.join(name);
        make_private(&folder)?;
        let copies = Self(folder);
        let mut list = BufWriter::new(fs::File::create_new(copies.list())?);
        list.write_all(b"#mtree\n")?;
        let top = item.path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let mut key = b"./".to_vec();
        push_escaped(&mut key, top.as_encoded_bytes());
        // What is still to go in, with its name in the zip; the last comes first.
        let mut waiting = vec![(item.path.clone(), key)];
        let mut pictures = 0;
        while let Some((path, key)) = waiting.pop() {
            if is_over() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            // What is gone by now is left out, as bsdtar would.
            let Ok(about) = fs::symlink_metadata(&path) else {
                continue;
            };
            let mode = mode_of(&about);
            let changed = about.modified().ok();
            // One of before 1970 gets that year.
            let time = changed.and_then(|changed| changed.duration_since(UNIX_EPOCH).ok());
            let time = time.unwrap_or_default();
            let time = format!("{}.{:09}", time.as_secs(), time.subsec_nanos());
            let mut line = key.clone();
            line.extend_from_slice(format!(" mode={mode:o} time={time}").as_bytes());
            if about.is_dir() {
                line.extend_from_slice(b" type=dir");
                let entries = fs::read_dir(&path).into_iter().flatten().flatten();
                let mut names: Vec<OsString> = entries.map(|entry| entry.file_name()).collect();
                names.sort_unstable_by(|a, b| b.cmp(a));
                waiting.extend(names.into_iter().map(|name| {
                    let mut inner = key.clone();
                    inner.push(b'/');
                    push_escaped(&mut inner, name.as_encoded_bytes());
                    (path.join(name), inner)
                }));
            } else if about.is_symlink() {
                line.extend_from_slice(b" type=link link=");
                let target = fs::read_link(&path)?;
                push_escaped(&mut line, target.as_os_str().as_encoded_bytes());
            } else if about.is_file() {
                line.extend_from_slice(b" type=file contents=");
                if offer.cleaner.applies(&path) {
                    let copy = copies.0.join(pictures.to_string());
                    pictures += 1;
                    let clean = offer.cleaner.clean(&path).map_err(io::Error::other)?;
                    fs::write(&copy, clean)?;
                    push_escaped(&mut line, copy.as_os_str().as_encoded_bytes());
                } else {
                    push_escaped(&mut line, path.as_os_str().as_encoded_bytes());
                }
            } else {
                continue;
            }
            line.push(b'\n');
            list.write_all(&line)?;
        }
        list.flush()?;
        Ok(copies)
    }
}

/// Adds a name the way such a list has it: what is not a visible letter of ASCII, or means
/// something there, as a backslash and three octal digits.
fn push_escaped(out: &mut Vec<u8>, name: &[u8]) {
    for &byte in name {
        if byte.is_ascii_graphic() && !matches!(byte, b'\\' | b'#' | b'=') {
            out.push(byte);
        } else {
            out.extend_from_slice(format!("\\{byte:03o}").as_bytes());
        }
    }
}
