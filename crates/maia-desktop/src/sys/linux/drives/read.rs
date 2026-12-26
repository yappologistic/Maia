//! What lsblk says, understood.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use maia_base::files::read_start;

use super::{Means, is_system};
use crate::drives::{Disk, Drive, Encryption};

/// More devices than this are not looked at. A computer with many snaps has a hundred.
const MOST_ROWS: usize = 2000;

/// What is asked for. Lists that lsblk of earlier years understands follow.
const COLUMNS: [&str; 3] = [
    "PATH,KNAME,PKNAME,LABEL,FSTYPE,SIZE,RM,RO,HOTPLUG,TYPE,MAJ:MIN,TRAN,MODEL,SERIAL,UUID,MOUNTPOINTS",
    "PATH,KNAME,PKNAME,LABEL,FSTYPE,SIZE,RM,RO,HOTPLUG,TYPE,MAJ:MIN,TRAN,MODEL,SERIAL,UUID,MOUNTPOINT",
    "NAME,KNAME,PKNAME,LABEL,FSTYPE,SIZE,RM,RO,HOTPLUG,TYPE,MAJ:MIN,TRAN,MODEL,SERIAL,UUID,MOUNTPOINT",
];

impl Means {
    /// The drives there are now. Takes some milliseconds, or up to five seconds when a disk
    /// does not answer; empty when lsblk is not installed.
    pub(crate) fn list(&self) -> Vec<Drive> {
        let ask = |columns: &&str| {
            // Without PATH, whole paths are asked for instead of names.
            let paths = if columns.starts_with("NAME") {
                "-Ppb"
            } else {
                "-Pb"
            };
            let tool = self.tools.tool("lsblk").ok()?.args([paths, "-o", columns]);
            let answer = tool.timeout(Duration::from_secs(5)).run().ok()?;
            answer.ok().then(|| answer.text())
        };
        let text = COLUMNS.iter().find_map(ask).unwrap_or_default();
        let mounts = read_start(&self.mountinfo, 4 << 20).unwrap_or_default();
        let mounts = Mount::parse(&String::from_utf8_lossy(&mounts));
        parse(&text, &mounts, &|disk, attribute| {
            let bytes = read_start(&self.sys.join(disk).join(attribute), 256).unwrap_or_default();
            String::from_utf8_lossy(&bytes).trim().to_owned()
        })
    }
}

/// A line of `/proc/self/mountinfo`.
pub(super) struct Mount {
    number: String,
    point: PathBuf,
    filesystem: String,
    source: String,
}

impl Mount {
    pub(super) fn parse(text: &str) -> Vec<Self> {
        let line = |line: &str| {
            let (before, after) = line.split_once(" - ")?;
            let mut before = before.split(' ').skip(2);
            let number = before.next()?.to_owned();
            let point = before.nth(1)?;
            let mut after = after.split(' ');
            Some(Self {
                number,
                point: octal(point),
                filesystem: after.next()?.to_owned(),
                source: octal(after.next()?).to_string_lossy().into_owned(),
            })
        };
        text.lines().filter_map(line).collect()
    }
}

/// A path with its `\040` turned back to spaces and the like.
pub(crate) fn octal(text: &str) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.as_bytes();
    while let Some((&first, rest)) = bytes.split_first() {
        let digits = rest.get(..3).filter(|digits| {
            first == b'\\' && digits.iter().all(|digit| (b'0'..b'8').contains(digit))
        });
        if let Some(digits) = digits {
            let value = digits
                .iter()
                .fold(0, |all, digit| all << 3 | u32::from(digit - b'0'));
            out.push(value as u8);
            bytes = rest.get(3..).unwrap_or_default();
        } else {
            out.push(first);
            bytes = rest;
        }
    }
    std::ffi::OsString::from_vec(out).into()
}

/// A device as lsblk lists it. One that is part of two others is listed twice.
#[derive(Default)]
struct Row {
    path: String,
    /// The kernel's name for it, `dm-0`.
    name: String,
    /// The same of what it is part of.
    parent: String,
    kind: String,
    values: BTreeMap<String, String>,
    mounts: Vec<PathBuf>,
}

impl Row {
    fn read(line: &str) -> Option<Self> {
        let mut values = pairs(line);
        let mut take = |name| values.remove(name).unwrap_or_default();
        let last = |path: &str| path.rsplit('/').next().unwrap_or_default().to_owned();
        let mounts = [take("MOUNTPOINTS"), take("MOUNTPOINT")];
        let mut row = Self {
            path: [take("PATH"), take("NAME")]
                .into_iter()
                .find(|path| !path.is_empty())?,
            name: last(&take("KNAME")),
            parent: last(&take("PKNAME")),
            kind: take("TYPE"),
            mounts: mounts
                .iter()
                .flat_map(|points| points.split('\n'))
                .filter(|point| !point.is_empty())
                .map(PathBuf::from)
                .collect(),
            values,
        };
        if row.name.is_empty() {
            row.name = last(&row.path);
        }
        Some(row)
    }

    fn get(&self, name: &str) -> &str {
        self.values
            .get(name)
            .map(String::as_str)
            .unwrap_or_default()
    }

    fn size(&self) -> u64 {
        self.get("SIZE").parse().unwrap_or(0)
    }

    fn is_set(&self, name: &str) -> bool {
        self.get(name) == "1"
    }

    /// Whether other devices can have a part of the same filesystem.
    fn is_shared(&self) -> bool {
        matches!(self.get("FSTYPE"), "btrfs" | "bcachefs") && !self.get("UUID").is_empty()
    }
}

/// The rows, and which of them belong to which.
struct Tree {
    rows: Vec<Row>,
    by_name: BTreeMap<String, Vec<usize>>,
}

impl Tree {
    fn new(rows: Vec<Row>) -> Self {
        let mut by_name: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (at, row) in rows.iter().enumerate() {
            by_name.entry(row.name.clone()).or_default().push(at);
        }
        Self { rows, by_name }
    }

    fn named(&self, name: &str) -> impl Iterator<Item = &Row> {
        let places = self.by_name.get(name).into_iter().flatten();
        places.filter_map(|&at| self.rows.get(at))
    }

    /// The names of the disks that `row` lies on, the one it is listed under first. A mirror
    /// lies on two.
    fn disks(&self, row: &Row) -> Vec<String> {
        let mut disks = Vec::new();
        let mut seen = BTreeSet::new();
        let mut waiting = vec![(row.name.clone(), row.parent.clone())];
        waiting.extend(
            self.named(&row.name)
                .map(|row| (row.name.clone(), row.parent.clone())),
        );
        waiting.reverse();
        while let Some((name, parent)) = waiting.pop() {
            if parent.is_empty() {
                if !disks.contains(&name) {
                    disks.push(name);
                }
            } else if seen.insert((name, parent.clone())) {
                let above = self
                    .named(&parent)
                    .map(|row| (parent.clone(), row.parent.clone()));
                let before = waiting.len();
                waiting.extend(above);
                if waiting.len() == before {
                    // Listed without what it is on: that is a disk.
                    waiting.push((parent, String::new()));
                }
            }
        }
        disks
    }
}

/// The drives in what `lsblk -Pb` printed. `attribute` reads one of a disk's files in
/// `/sys/block`.
pub(super) fn parse(
    text: &str,
    mounts: &[Mount],
    attribute: &dyn Fn(&str, &str) -> String,
) -> Vec<Drive> {
    let mut rows: Vec<Row> = text.lines().take(MOST_ROWS).filter_map(Row::read).collect();
    for row in &mut rows {
        let here = mounts
            .iter()
            .filter(|mount| mount.number == row.get("MAJ:MIN") || mount.source == row.path)
            .filter(|mount| !row.mounts.contains(&mount.point));
        let more: Vec<PathBuf> = here.map(|mount| mount.point.clone()).collect();
        row.mounts.extend(more);
    }
    let tree = Tree::new(rows);
    let uses = Uses::of(&tree, mounts);
    let mut seen = BTreeSet::new();
    // Volumes of LVM and RAIDs hold files too.
    let volumes = tree.rows.iter().filter(|row| {
        is_plain(row) && !row.kind.is_empty() || row.kind == "lvm" || row.kind.starts_with("raid")
    });
    volumes
        .filter(|row| seen.insert(&row.path))
        .map(|row| drive(&tree, row, &uses, attribute))
        .collect()
}

/// Whether it is a disk or a part of one, not something made of several.
fn is_plain(row: &Row) -> bool {
    matches!(
        row.kind.as_str(),
        "part" | "disk" | "crypt" | "loop" | "rom" | ""
    )
}

/// The disks that are more than a place for files.
struct Uses {
    /// Those the system runs from.
    system: BTreeSet<String>,
    /// Those that something made of several is on.
    held: BTreeSet<String>,
}

impl Uses {
    fn of(tree: &Tree, mounts: &[Mount]) -> Self {
        // lsblk does not know which pools are mounted.
        let mut pools = mounts
            .iter()
            .filter(|mount| mount.filesystem == "zfs")
            .peekable();
        let is_pool_used = pools.peek().is_some();
        let is_pool_system = pools.any(|mount| is_system(&mount.point));
        let is_on_system = |row: &Row| {
            row.mounts.iter().any(|mount| is_system(mount))
                || (is_pool_system && row.get("FSTYPE") == "zfs_member")
        };
        let shared: BTreeSet<&str> = tree
            .rows
            .iter()
            .filter(|row| row.is_shared() && is_on_system(row))
            .map(|row| row.get("UUID"))
            .collect();
        let (mut system, mut held) = (BTreeSet::new(), BTreeSet::new());
        for row in &tree.rows {
            let disks = tree.disks(row);
            if is_on_system(row) || (row.is_shared() && shared.contains(row.get("UUID"))) {
                system.extend(disks.iter().cloned());
            }
            if !is_plain(row)
                || disks.len() > 1
                || (is_pool_used && row.get("FSTYPE") == "zfs_member")
            {
                held.extend(disks);
            }
        }
        Self { system, held }
    }
}

/// What the list says of the volume in `row`.
fn drive(tree: &Tree, row: &Row, uses: &Uses, attribute: &dyn Fn(&str, &str) -> String) -> Drive {
    let disks = tree.disks(row);
    let name = disks.first().cloned().unwrap_or_default();
    let on = tree.named(&name).next();
    let disk = disk(on, &name, uses.held.contains(&name), attribute);
    let comes_off = |row: &Row| row.is_set("RM") || row.is_set("HOTPLUG");
    let is_locked = || !tree.rows.iter().any(|inside| inside.parent == row.name);
    Drive {
        device: row.path.clone(),
        disk,
        label: row.get("LABEL").to_owned(),
        filesystem: row.get("FSTYPE").to_owned(),
        size: row.size(),
        mounts: row.mounts.clone(),
        removable: (comes_off(row) || on.is_some_and(comes_off))
            && !disks.iter().any(|disk| uses.system.contains(disk)),
        encryption: if row.kind == "crypt" {
            let on = tree.named(&row.parent).next();
            Encryption::Inside(
                on.map_or_else(|| format!("/dev/{}", row.parent), |on| on.path.clone()),
            )
        } else if row.get("FSTYPE") == "crypto_LUKS" && is_locked() {
            Encryption::Locked
        } else {
            Encryption::None
        },
    }
}

/// The disk called `name`; `row` is what lsblk says of it.
fn disk(
    row: Option<&Row>,
    name: &str,
    held: bool,
    attribute: &dyn Fn(&str, &str) -> String,
) -> Disk {
    let get = |value| {
        row.map(|row| row.get(value).trim().to_owned())
            .unwrap_or_default()
    };
    // A slot for cards does not say that they come out; a chip on the board looks the same
    // but for its type.
    let is_card = || name.starts_with("mmcblk") && attribute(name, "device/type") == "SD";
    Disk {
        device: row.map_or_else(|| format!("/dev/{name}"), |row| row.path.clone()),
        size: row.map_or(0, Row::size),
        model: get("MODEL"),
        serial: get("SERIAL"),
        number: get("MAJ:MIN"),
        sequence: attribute(name, "diskseq"),
        external: row.is_some_and(|row| {
            row.is_set("RM") || matches!(row.get("TRAN"), "usb" | "ieee1394") || is_card()
        }),
        write_protected: row.is_some_and(|row| row.is_set("RO")),
        held,
    }
}

/// The `NAME="value"` of a line. Bytes that are not letters are written `\x0a` in it.
fn pairs(line: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut rest = line.trim_start();
    while let Some((name, after)) = rest.split_once("=\"") {
        let Some((value, next)) = after.split_once('"') else {
            break;
        };
        out.insert(name.trim().to_owned(), hexadecimal(value));
        rest = next;
    }
    out
}

fn hexadecimal(text: &str) -> String {
    let mut parts = text.split("\\x");
    let mut out = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        let value = part
            .get(..2)
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        if let Some(value) = value {
            out.push(value);
            out.extend_from_slice(part.get(2..).unwrap_or_default().as_bytes());
        } else {
            out.extend_from_slice(b"\\x");
            out.extend_from_slice(part.as_bytes());
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Whether `path` is that of a device, and nothing that a program takes for something else.
pub(super) fn is_device(path: &str) -> bool {
    Path::new(path).is_absolute() && path.starts_with("/dev/") && !path.contains("/../")
}
