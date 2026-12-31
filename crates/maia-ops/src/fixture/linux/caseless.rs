//! A disk in memory that takes "a" and "A" for one name, as a stick with FAT does. Few computers
//! can make a real one for a test, but every kernel lets a program be a disk.

use std::collections::HashMap;
use std::ffi::{CString, OsStr};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::SystemTime;

use maia_base::work::start;
use rustix::io::Errno;
use rustix::mount::{MountFlags, mount};

use crate::fixture::{BROKEN_OFF, NO_HOLE, REFUSED, TELLS_CASE};
use crate::place::folded;

const FOLDER: u32 = 0o040_000;

/// `None` where this may not be mounted.
pub(super) fn mount_at(at: &Path) -> Option<()> {
    let fuse = File::options()
        .read(true)
        .write(true)
        .open("/dev/fuse")
        .ok()?;
    let how = format!(
        "fd={},rootmode=40755,user_id=0,group_id=0",
        fuse.as_raw_fd()
    );
    let how = CString::new(how).unwrap();
    mount("caseless", at, "fuse", MountFlags::empty(), Some(&*how)).ok()?;
    start("caseless", move || serve(&fuse)).unwrap();
    Some(())
}

struct Node {
    mode: u32,
    bytes: Vec<u8>,
    inside: Vec<(Vec<u8>, u64)>,
    /// Whether "a" and "A" are two names in it, as Windows lets a folder have it.
    tells_case: bool,
    written: (u64, u32),
    changed: (u64, u32),
}

fn now() -> (u64, u32) {
    let since = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap();
    (since.as_secs(), since.subsec_nanos())
}

fn number(bytes: &[u8], at: usize, length: usize) -> u64 {
    let mut number = [0; 8];
    number[..length].copy_from_slice(&bytes[at..at + length]);
    u64::from_le_bytes(number)
}

fn serve(mut fuse: &File) {
    let mut disk = Nodes {
        all: HashMap::new(),
        next: 1,
    };
    disk.make(FOLDER | 0o755);
    let mut question = vec![0; 1 << 20];
    loop {
        let length = match fuse.read(&mut question) {
            Ok(length) => length,
            Err(error) if error.raw_os_error() == Some(Errno::INTR.raw_os_error()) => continue,
            // Unmounted.
            Err(_) => return,
        };
        let asked = &question[..length];
        let what = number(asked, 4, 4);
        let answer = disk.answer(what, number(asked, 16, 8), &asked[40..]);
        // Nobody waits to hear that something was forgotten.
        if matches!(what, 2 | 36 | 42) {
            continue;
        }
        let (error, body) = match answer {
            Ok(body) => (0, body),
            Err(error) => (-error.raw_os_error(), Vec::new()),
        };
        let mut out = Vec::new();
        out.extend_from_slice(&(16 + body.len() as u32).to_le_bytes());
        out.extend_from_slice(&error.to_le_bytes());
        out.extend_from_slice(&asked[8..16]);
        out.extend_from_slice(&body);
        let _ = fuse.write(&out);
    }
}

struct Nodes {
    all: HashMap<u64, Node>,
    next: u64,
}

impl Nodes {
    fn make(&mut self, mode: u32) -> u64 {
        let id = self.next;
        self.next += 1;
        let node = Node {
            mode,
            bytes: Vec::new(),
            inside: Vec::new(),
            tells_case: false,
            written: now(),
            changed: now(),
        };
        self.all.insert(id, node);
        id
    }

    fn node(&mut self, id: u64) -> &mut Node {
        self.all.get_mut(&id).unwrap()
    }

    /// Where in the folder `name` is, by any spelling.
    fn find(&mut self, folder: u64, name: &[u8]) -> Option<usize> {
        let wanted = folded(OsStr::from_bytes(name));
        let Node {
            inside, tells_case, ..
        } = self.node(folder);
        inside.iter().position(|(known, _)| {
            known == name || !*tells_case && folded(OsStr::from_bytes(known)) == wanted
        })
    }

    fn touch(&mut self, id: u64) {
        let node = self.node(id);
        (node.written, node.changed) = (now(), now());
    }

    fn attributes(&mut self, id: u64) -> Vec<u8> {
        let node = self.node(id);
        let size = node.bytes.len() as u64;
        let (written, changed) = (node.written, node.changed);
        let is_hole = node.bytes.starts_with(NO_HOLE.as_bytes());
        let wide = [
            id,
            size,
            if is_hole { 0 } else { size.div_ceil(512) },
            written.0,
            written.0,
            changed.0,
        ];
        let links = 1;
        let narrow = [
            written.1, written.1, changed.1, node.mode, links, 0, 0, 0, 4096, 0,
        ];
        let wide = wide.iter().flat_map(|n| n.to_le_bytes());
        wide.chain(narrow.iter().flat_map(|n| n.to_le_bytes()))
            .collect()
    }

    /// A name that was found: nothing of it may be remembered.
    fn entry(&mut self, id: u64) -> Vec<u8> {
        let mut out = id.to_le_bytes().to_vec();
        out.resize(40, 0);
        out.extend(self.attributes(id));
        out
    }

    fn add(&mut self, folder: u64, name: &[u8], mode: u32) -> Result<u64, Errno> {
        if self.find(folder, name).is_some() {
            return Err(Errno::EXIST);
        }
        let id = self.make(mode);
        self.node(id).tells_case = name == TELLS_CASE.as_bytes();
        self.node(folder).inside.push((name.to_vec(), id));
        self.touch(folder);
        Ok(id)
    }

    fn rename(&mut self, from: u64, to: u64, flags: u64, names: &[u8]) -> Result<Vec<u8>, Errno> {
        let mut names = names.split(|&byte| byte == 0);
        let (old, new) = (names.next().unwrap(), names.next().unwrap());
        let source = self.find(from, old).ok_or(Errno::NOENT)?;
        let target = self.find(to, new);
        let id = self.node(from).inside[source].1;
        match (flags, target) {
            (1, Some(_)) => return Err(Errno::EXIST),
            (2, None) => return Err(Errno::NOENT),
            (2, Some(target)) => {
                // The names stay where they are, spelled as they were.
                let other = std::mem::replace(&mut self.node(to).inside[target].1, id);
                self.node(from).inside[source].1 = other;
                // Another name changes a file, but not what is in it.
                self.node(other).changed = now();
            }
            (_, target) => {
                if let Some(target) = target.filter(|&at| self.all[&to].inside[at].1 != id) {
                    self.node(to).inside.remove(target);
                }
                let source = self.find(from, old).unwrap();
                self.node(from).inside.remove(source);
                self.node(to).inside.push((new.to_vec(), id));
            }
        }
        for changed in [from, to, id] {
            self.node(changed).changed = now();
        }
        Ok(Vec::new())
    }

    fn answer(&mut self, what: u64, id: u64, body: &[u8]) -> Result<Vec<u8>, Errno> {
        let name = |at: usize| body[at..].split(|&byte| byte == 0).next().unwrap();
        // Nothing is kept of what is open: a number that is not looked at, and no wishes.
        let open = vec![0; 16];
        Ok(match what {
            1 => {
                let at = self.find(id, name(0)).ok_or(Errno::NOENT)?;
                let found = self.node(id).inside[at].1;
                self.entry(found)
            }
            3 => self.told(id),
            4 => {
                let valid = number(body, 0, 4);
                let size = number(body, 16, 8) as usize;
                let written = (number(body, 40, 8), number(body, 60, 4) as u32);
                let mode = number(body, 68, 4) as u32;
                let node = self.node(id);
                if valid & 1 != 0 {
                    node.mode = node.mode & 0o170_000 | mode & 0o7777;
                }
                if valid & 8 != 0 {
                    node.bytes.resize(size, 0);
                    node.written = now();
                }
                if valid & 32 != 0 {
                    node.written = if valid & 256 != 0 { now() } else { written };
                }
                node.changed = now();
                self.told(id)
            }
            8 | 9 => {
                let mode = number(body, 0, 4) as u32;
                let (mode, at) = if what == 9 {
                    (mode | FOLDER, 8)
                } else {
                    (mode, 16)
                };
                let made = self.add(id, name(at), mode)?;
                self.entry(made)
            }
            // FAT has no links.
            6 | 13 => return Err(Errno::PERM),
            10 | 11 => {
                let at = self.find(id, name(0)).ok_or(Errno::NOENT)?;
                let gone = self.node(id).inside[at].1;
                if !self.node(gone).inside.is_empty() {
                    return Err(Errno::NOTEMPTY);
                }
                self.node(id).inside.remove(at);
                self.touch(id);
                Vec::new()
            }
            12 => self.rename(id, number(body, 0, 8), 0, &body[8..])?,
            45 => self.rename(id, number(body, 0, 8), number(body, 8, 4), &body[16..])?,
            14 | 27 => open,
            15 => {
                let (at, size) = (number(body, 8, 8) as usize, number(body, 16, 4) as usize);
                let bytes = &self.node(id).bytes;
                let there = if bytes.starts_with(BROKEN_OFF.as_bytes()) {
                    bytes.len().min(4096)
                } else {
                    bytes.len()
                };
                let end = there.min(at + size);
                bytes[at.min(end)..end].to_vec()
            }
            16 => {
                let (at, data) = (number(body, 8, 8) as usize, &body[40..]);
                let size = number(body, 16, 4) as usize;
                let node = self.node(id);
                node.bytes.resize(node.bytes.len().max(at + size), 0);
                node.bytes[at..at + size].copy_from_slice(&data[..size]);
                self.touch(id);
                (size as u64).to_le_bytes().to_vec()
            }
            17 => {
                let wide = [1_u64 << 20, 1 << 20, 1 << 20, 1 << 20, 1 << 20];
                let mut out: Vec<u8> = wide.iter().flat_map(|n| n.to_le_bytes()).collect();
                out.extend([4096_u32, 255, 4096].iter().flat_map(|n| n.to_le_bytes()));
                out.resize(80, 0);
                out
            }
            20 if self.node(id).bytes == REFUSED.as_bytes() => return Err(Errno::NOSPC),
            18 | 20 | 25 | 29 | 30 | 34 | 50 => Vec::new(),
            26 => {
                let limits = [7_u32, 31, 1 << 17, 1 << 5, 0, 1 << 17, 1];
                let mut out: Vec<u8> = limits.iter().flat_map(|n| n.to_le_bytes()).collect();
                out.resize(64, 0);
                out
            }
            28 => self.names(
                id,
                number(body, 8, 8) as usize,
                number(body, 16, 4) as usize,
            ),
            35 => {
                let exclusive = number(body, 0, 4) & 0o200 != 0;
                let made = match self.find(id, name(16)) {
                    Some(_) if exclusive => return Err(Errno::EXIST),
                    Some(at) => self.node(id).inside[at].1,
                    None => self.add(id, name(16), number(body, 4, 4) as u32)?,
                };
                [self.entry(made), open].concat()
            }
            // Where there is something: nowhere.
            46 if self.node(id).bytes.starts_with(NO_HOLE.as_bytes()) => return Err(Errno::NXIO),
            _ => return Err(Errno::NOSYS),
        })
    }

    fn told(&mut self, id: u64) -> Vec<u8> {
        [vec![0; 16], self.attributes(id)].concat()
    }

    fn names(&mut self, id: u64, from: usize, room: usize) -> Vec<u8> {
        let inside = self.node(id).inside.clone();
        let mut out = Vec::new();
        for (at, (name, id)) in inside.iter().enumerate().skip(from) {
            let length = (24 + name.len()).next_multiple_of(8);
            if out.len() + length > room {
                break;
            }
            let end = out.len() + length;
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&(at as u64 + 1).to_le_bytes());
            out.extend_from_slice(&(name.len() as u32).to_le_bytes());
            out.extend_from_slice(&(self.node(*id).mode >> 12).to_le_bytes());
            out.extend_from_slice(name);
            out.resize(end, 0);
        }
        out
    }
}
