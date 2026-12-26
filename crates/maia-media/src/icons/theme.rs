//! The icon themes that are installed, and finding a file in them, by freedesktop.org's Icon
//! Theme Specification.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use maia_base::files;
use maia_base::tool::Tools;

/// Themes looked in, with those they inherit from. No sound one has more.
const MOST_THEMES: usize = 12;
/// The largest description of a theme that is read. The largest known is some 100 KB.
const LARGEST_INDEX: u64 = 4 << 20;
/// Folders of one theme that are looked in. The largest known has some 700.
const MOST_FOLDERS: usize = 4000;

/// The folders that themes are installed in, the most important first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IconFolders(Vec<PathBuf>);

impl IconFolders {
    /// For the person's folder of data, their home folder, and the system's folders of data.
    pub fn new(data_home: &Path, home: &Path, data: &[PathBuf]) -> Self {
        let own = [data_home.join("icons"), home.join(".icons")];
        let system = data.iter().map(|folder| folder.join("icons"));
        Self(own.into_iter().chain(system).collect())
    }
}

/// The name of the theme that the desktop is set to, by its settings: GNOME's, then the files
/// of GTK and of KDE in the folder `config`. Blocks for as long as a program takes to answer.
pub fn configured_theme(tools: &Tools, config: &Path) -> Option<String> {
    let gnome = || {
        let answer = tools
            .tool("gsettings")
            .ok()?
            .args(["get", "org.gnome.desktop.interface", "icon-theme"])
            .timeout(Duration::from_secs(5))
            .most_output(64 << 10)
            .run()
            .ok()?;
        let said = String::from_utf8(answer.or_complaint().ok()?).ok()?;
        Some(said.trim().trim_matches('\'').to_owned())
    };
    let text = |name: &str| {
        let bytes = files::read_start(&config.join(name), 1 << 20)?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    };
    let gtk = |version: &str| {
        let text = text(&format!("{version}/settings.ini"))?;
        let entry = entries(&text).find(|(_, key, _)| *key == "gtk-icon-theme-name")?;
        Some(entry.2.trim_matches('"').to_owned())
    };
    let kde = || {
        let text = text("kdeglobals")?;
        let entry = entries(&text).find(|entry| (entry.0, entry.1) == ("Icons", "Theme"))?;
        Some(entry.2.to_owned())
    };
    let known = |name: &String| !name.is_empty();
    gnome()
        .filter(known)
        .or_else(|| gtk("gtk-4.0").filter(known))
        .or_else(|| gtk("gtk-3.0").filter(known))
        .or_else(|| kde().filter(known))
}

/// Every `key=value` line of a file of groups, with its group.
fn entries(text: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    let mut group = "";
    text.lines().filter_map(move |line| {
        let line = line.trim();
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            group = name;
            return None;
        }
        let (key, value) = line.split_once('=')?;
        Some((group, key.trim(), value.trim()))
    })
}

/// For which sizes the icons in a folder are meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sizes {
    /// For one.
    Fixed,
    /// For every one, within limits: these are drawings.
    Scalable { least: u32, most: u32 },
    /// For one and those near it.
    Near { by: u32 },
}

/// A folder of a theme that is there.
#[derive(Debug)]
struct Shelf {
    path: PathBuf,
    size: u32,
    sizes: Sizes,
    /// Pictures in one colour, for names that ask for them.
    symbolic: bool,
}

impl Shelf {
    /// How far its icons are from `side` pixels, the best first. Drawings come before small
    /// pictures: themes simplify those. Of drawings, the one made for the larger size has more
    /// in it.
    fn distance(&self, side: u32) -> (u32, u32) {
        let size = self.size;
        match self.sizes {
            Sizes::Fixed => (size.abs_diff(side), u32::MAX),
            Sizes::Scalable { least, most } => {
                let off = if side >= 16 {
                    0
                } else {
                    least.saturating_sub(side) + side.saturating_sub(most)
                };
                (off, u32::MAX - 1 - size.min(9999))
            }
            Sizes::Near { by } => {
                let (least, most) = (size.saturating_sub(by), size.saturating_add(by));
                let off = least.saturating_sub(side) + side.saturating_sub(most);
                (off, u32::MAX)
            }
        }
    }
}

/// The themes of one desktop, the set one first, then those it inherits from, then the common
/// ones that have most icons, and at last the one that every program puts its own icon into.
#[derive(Debug, Default)]
pub(super) struct Themes {
    chain: Vec<Vec<Shelf>>,
    /// What was looked at to find them, and when that was last changed.
    seen: Vec<(PathBuf, Option<SystemTime>)>,
}

/// Themes with nearly every icon, for what the set one lacks.
const COMMON: [&str; 3] = ["breeze", "Adwaita", "AdwaitaLegacy"];
const LAST: &str = "hicolor";

impl Themes {
    pub(super) fn read(folders: &IconFolders, set: Option<&str>) -> Self {
        let mut themes = Self::default();
        let mut queue: VecDeque<String> =
            set.into_iter().chain(COMMON).map(str::to_owned).collect();
        let mut known = HashSet::from([LAST.to_owned()]);
        while let Some(name) = queue.pop_front()
            && themes.chain.len() < MOST_THEMES
        {
            if !known.insert(name.clone()) {
                continue;
            }
            // What a theme inherits from comes right behind it.
            for parent in themes.add(folders, &name).into_iter().rev() {
                queue.push_front(parent);
            }
        }
        themes.add(folders, LAST);
        themes
    }

    /// Adds a theme and gives the names of those it inherits from.
    fn add(&mut self, folders: &IconFolders, name: &str) -> Vec<String> {
        // A name is that of a folder, not a way out of it.
        if name.contains('/') || name.starts_with('.') {
            return vec![];
        }
        let roots: Vec<PathBuf> = folders.0.iter().map(|folder| folder.join(name)).collect();
        self.seen
            .extend(roots.iter().map(|root| (root.clone(), changed(root))));
        let index = roots
            .iter()
            .find_map(|root| files::read_start(&root.join("index.theme"), LARGEST_INDEX));
        let text = String::from_utf8_lossy(&index.unwrap_or_default()).into_owned();
        let mut groups: HashMap<&str, HashMap<&str, &str>> = HashMap::new();
        for (group, key, value) in entries(&text) {
            groups.entry(group).or_default().entry(key).or_insert(value);
        }
        let list = |key: &str| -> Vec<&str> {
            let value = groups.get("Icon Theme").and_then(|group| group.get(key));
            let names = value.map_or("", |value| *value).split(',').map(str::trim);
            names.filter(|name| !name.is_empty()).collect()
        };
        let mut shelves = vec![];
        let inside = list("Directories")
            .into_iter()
            .chain(list("ScaledDirectories"));
        for inside in inside.take(MOST_FOLDERS) {
            let Some(group) = groups.get(inside).filter(|_| !inside.contains("..")) else {
                continue;
            };
            for root in &roots {
                let path = root.join(inside);
                // Most themes describe many folders that are not there. Without those, looking
                // for an icon is a matter of a few dozen files.
                let there = changed(&path);
                if let Some(shelf) = there.and_then(|_| shelf(path.clone(), inside, group)) {
                    shelves.push(shelf);
                    self.seen.push((path, there));
                }
            }
        }
        if !shelves.is_empty() {
            self.chain.push(shelves);
        }
        list("Inherits").into_iter().map(str::to_owned).collect()
    }

    /// Whether an icon was added, replaced or removed, or a theme came or went, since this was
    /// read.
    pub(super) fn have_changed(&self) -> bool {
        self.seen.iter().any(|(path, then)| changed(path) != *then)
    }

    /// The file for `name` that fits `side` pixels best, of the first theme that has one at all.
    pub(super) fn find(&self, name: &str, side: u32) -> Option<PathBuf> {
        if Path::new(name).is_absolute() {
            return Some(PathBuf::from(name));
        }
        if name.is_empty() || name.contains('/') {
            return None;
        }
        self.chain
            .iter()
            .find_map(|shelves| best(shelves, name, side))
    }
}

fn best(shelves: &[Shelf], name: &str, side: u32) -> Option<PathBuf> {
    let symbolic = name.ends_with("-symbolic");
    let mut order: Vec<(_, &Shelf)> = shelves
        .iter()
        .filter(|shelf| symbolic || !shelf.symbolic)
        .map(|shelf| (shelf.distance(side), shelf))
        .collect();
    // Stable: of two alike, the one the theme names first.
    order.sort_by_key(|(distance, _)| *distance);
    let files = [format!("{name}.svg"), format!("{name}.png")];
    // The nearest wins. Of several as near, a drawing before a picture.
    order.chunk_by(|(a, _), (b, _)| a == b).find_map(|alike| {
        files.iter().find_map(|file| {
            let paths = alike.iter().map(|(_, shelf)| shelf.path.join(file));
            paths.into_iter().find(|path| path.is_file())
        })
    })
}

fn shelf(path: PathBuf, inside: &str, group: &HashMap<&str, &str>) -> Option<Shelf> {
    let number = |key: &str| group.get(key).and_then(|value| value.parse::<u32>().ok());
    let scale = number("Scale").unwrap_or(1).clamp(1, 16);
    let size = number("Size").filter(|size| (1..=4096).contains(size))?;
    // Compared in pixels: an icon of 16 at a scale of 2 has 32 of them.
    let pixels = |key, usual| number(key).unwrap_or(usual).min(4096) * scale;
    let sizes = match group.get("Type").copied() {
        Some("Fixed") => Sizes::Fixed,
        Some("Scalable") => Sizes::Scalable {
            least: pixels("MinSize", size),
            most: pixels("MaxSize", size),
        },
        _ => Sizes::Near {
            by: pixels("Threshold", 2),
        },
    };
    Some(Shelf {
        path,
        size: size * scale,
        sizes,
        symbolic: inside.contains("symbolic"),
    })
}

/// When a folder was last changed: a file in it came, went or got another name.
fn changed(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}
