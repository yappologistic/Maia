//! The folders of two panels beside each other: what only one of them has, what is newer in it,
//! and bringing one up to date with the other.

mod sync;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::SystemTime;

use maia_base::work::Cancel;
use maia_fs::listing::{Item, Listing};
use maia_fs::view::View;
use maia_ops::compare::{self, Entry, Mark};
use rune::El;

use crate::app::App;
use crate::panels::Id;
use crate::tab::Tab;

/// The marks of a folder, by name.
type Marks = HashMap<Box<[u8]>, Mark>;

/// The marks of both, and the names of folders that both have.
type Found = ([Marks; 2], Vec<Box<[u8]>>);

/// One of the two folders.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Side {
    panel: Id,
    tab: u64,
    path: PathBuf,
    /// The list as it was compared.
    version: u64,
}

/// Two panels being compared.
pub struct Sides {
    pair: [Side; 2],
    marks: [Marks; 2],
    comparing: Option<Receiver<Found>>,
    /// Names of folders that differ inside, as they are found.
    looking: Option<Receiver<Box<[u8]>>>,
    /// Stops looking when this goes.
    cancel: Cancel,
    /// What to do when all of it is known.
    then: Then,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    Nothing,
    /// Tell how many there are.
    Say,
    /// Choose the ones in the panel that was asked.
    Choose,
}

impl Drop for Sides {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// Whether a list is that of one folder on the disk.
fn is_folder(tab: &Tab) -> bool {
    tab.is_real() && !tab.flat && tab.smart.is_none()
}

/// What is compared of an item.
struct One {
    name: Box<[u8]>,
    folder: bool,
    size: u64,
    modified: Option<SystemTime>,
}

impl One {
    fn of(item: Item<'_>) -> Self {
        Self {
            name: item.name().into(),
            folder: item.is_folder(),
            size: item.size(),
            modified: crate::inspect::pictures::time_of(item.modified()),
        }
    }

    fn entry(&self) -> Entry<'_> {
        Entry {
            name: &self.name,
            folder: self.folder,
            size: self.size,
            modified: self.modified,
        }
    }
}

/// The marks of what two lists show.
fn compared(lists: &[(Listing, Arc<View>); 2]) -> Found {
    let entries = |(listing, view): &(Listing, Arc<View>)| {
        let items = view.items.iter().filter_map(|id| listing.item(*id));
        // What is open in a tree belongs to another folder.
        let items = items.filter(|item| item.depth() == 0);
        items.map(One::of).collect::<Vec<_>>()
    };
    let owned = lists.each_ref().map(entries);
    let borrowed = owned
        .each_ref()
        .map(|all| all.iter().map(One::entry).collect::<Vec<_>>());
    let [ours, theirs] = &borrowed;
    let named = |entries: &[Entry<'_>], marks: Vec<Option<Mark>>| -> Marks {
        let pairs = entries.iter().zip(marks);
        pairs
            .filter_map(|(entry, mark)| Some((Box::from(entry.name), mark?)))
            .collect()
    };
    let marks = [
        named(ours, compare::marks(ours, theirs)),
        named(theirs, compare::marks(theirs, ours)),
    ];
    let [mine, _] = &marks;
    let both = ours
        .iter()
        .filter(|it| it.folder && !mine.contains_key(it.name));
    let both = both.map(|it| Box::from(it.name)).collect();
    (marks, both)
}

fn path_of(folder: &Path, name: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    folder.join(std::ffi::OsStr::from_bytes(name))
}

impl App {
    /// The panel in front and the one it was in front of, when both show a folder.
    fn both_sides(&mut self) -> Option<[Side; 2]> {
        let Some(other) = self.panels.other() else {
            self.notices.say("Comparing needs two panels");
            return None;
        };
        let side = |id: Id| {
            let tab = self.tab_of(id).filter(|tab| is_folder(tab))?;
            Some(Side {
                panel: id,
                tab: tab.id,
                path: tab.path.clone(),
                version: tab.version,
            })
        };
        match (side(self.panels.active()), side(other)) {
            (Some(here), Some(there)) if here.path == there.path => {
                self.notices.say("Both panels show the same folder");
                None
            }
            (Some(here), Some(there)) => Some([here, there]),
            _ => {
                self.notices.say("Comparing works on two folders");
                None
            }
        }
    }

    /// Compares the two panels, or stops showing how they differ.
    pub(super) fn compare_panels(&mut self) {
        if self.files.sides.take().is_some() {
            return;
        }
        if let Some(sides) = self.both_sides() {
            self.compare_sides(sides, Then::Say);
        }
    }

    /// Chooses what is different in this panel.
    pub(super) fn select_differences(&mut self) {
        let Some(sides) = self.both_sides() else {
            return;
        };
        let held = self.files.sides.as_mut();
        let held = held.filter(|it| it.pair == sides && it.comparing.is_none());
        if let Some(held) = held {
            if held.looking.is_some() {
                held.then = Then::Choose;
            } else {
                self.choose_differences();
            }
            return;
        }
        self.compare_sides(sides, Then::Choose);
    }

    /// Shows what bringing the other panel up to date would do.
    pub(super) fn sync_panels(&mut self) {
        if let Some([here, there]) = self.both_sides() {
            sync::open(self, here.path, there.path);
        }
    }

    /// Whether the panels are being compared.
    pub fn compares_panels(&self) -> bool {
        self.files.sides.is_some()
    }

    fn compare_sides(&mut self, sides: [Side; 2], then: Then) {
        let list = |side: &Side| {
            let tab = self.tab_of(side.panel)?;
            Some((tab.listing.clone(), Arc::clone(&tab.view)))
        };
        let (Some(here), Some(there)) = (list(&sides[0]), list(&sides[1])) else {
            return;
        };
        let comparing = self.engines.long_errand(move || compared(&[here, there]));
        // The marks stay until the new ones are there.
        let marks = self
            .files
            .sides
            .as_mut()
            .map(|old| std::mem::take(&mut old.marks));
        self.files.sides = Some(Sides {
            pair: sides,
            marks: marks.unwrap_or_default(),
            comparing: Some(comparing),
            looking: None,
            cancel: Cancel::new(),
            then,
        });
    }

    fn choose_differences(&mut self) {
        let Some(sides) = &self.files.sides else {
            return;
        };
        let [here, _] = &sides.pair;
        let ([marks, _], id) = (&sides.marks, here.panel);
        let count = marks.len();
        let Some(tab) = self.panels.get_mut(id).map(crate::panel::Panel::tab_mut) else {
            return;
        };
        let view = Arc::clone(&tab.view);
        tab.choice.clear();
        for (at, id) in view.items.iter().enumerate() {
            let differs = tab
                .item(*id)
                .is_some_and(|item| item.depth() == 0 && marks.contains_key(item.name()));
            if differs {
                tab.choice.add(&view, at..at + 1);
            }
        }
        if count == 0 {
            self.notices.say("Nothing is different here");
        }
    }

    /// Goes on comparing. True when there is something new to see.
    pub(super) fn poll_sides(&mut self) -> bool {
        let Some(sides) = &self.files.sides else {
            return false;
        };
        let mut read_again = false;
        for side in &sides.pair {
            let tab = self.tab_of(side.panel);
            let Some(tab) = tab.filter(|it| it.id == side.tab && it.path == side.path) else {
                // One went elsewhere: there are no two sides any more.
                self.files.sides = None;
                return true;
            };
            if tab.is_busy() || !is_folder(tab) {
                return false;
            }
            read_again |= tab.version != side.version;
        }
        if read_again {
            return self.compare_again();
        }
        let is_new = self.take_marks() | self.take_deep();
        let done = self.files.sides.as_mut().filter(|it| {
            it.comparing.is_none() && it.looking.is_none() && it.then != Then::Nothing
        });
        let Some(done) = done else { return is_new };
        let then = std::mem::replace(&mut done.then, Then::Nothing);
        let [here, there] = done.marks.each_ref().map(HashMap::len);
        match then {
            Then::Choose => self.choose_differences(),
            _ if here + there == 0 => self.notices.say("There is no difference"),
            _ => self
                .notices
                .say(format!("{here} different here, {there} in the other panel")),
        }
        true
    }

    fn compare_again(&mut self) -> bool {
        let Some(old) = &self.files.sides else {
            return false;
        };
        let (mut sides, then) = (old.pair.clone(), old.then);
        for side in &mut sides {
            if let Some(tab) = self.tab_of(side.panel) {
                side.version = tab.version;
            }
        }
        self.compare_sides(sides, then);
        true
    }

    /// Takes in the marks, and has folders that are on both sides looked through.
    fn take_marks(&mut self) -> bool {
        let Some(sides) = &mut self.files.sides else {
            return false;
        };
        let Some(Ok((marks, both))) = sides.comparing.as_ref().map(Receiver::try_recv) else {
            return false;
        };
        (sides.marks, sides.comparing) = (marks, None);
        if both.is_empty() {
            return true;
        }
        let [here, there] = &sides.pair;
        let pairs: Vec<(PathBuf, PathBuf)> = both
            .iter()
            .map(|name| (path_of(&here.path, name), path_of(&there.path, name)))
            .collect();
        let (tell, looking) = std::sync::mpsc::channel();
        let (cancel, wake) = (sides.cancel.clone(), self.engines.bell.wake());
        sides.looking = Some(looking);
        // It ends when it was told to, and tells of each at once.
        drop(self.engines.long_errand(move || {
            compare::look_inside(&pairs, &cancel, |at| {
                if let Some(name) = both.get(at)
                    && tell.send(name.clone()).is_ok()
                {
                    wake.wake();
                }
            });
        }));
        true
    }

    /// Takes in folders that differ inside.
    fn take_deep(&mut self) -> bool {
        use std::sync::mpsc::TryRecvError;
        let Some(sides) = &mut self.files.sides else {
            return false;
        };
        let Some(looking) = &sides.looking else {
            return false;
        };
        let mut is_new = false;
        loop {
            match looking.try_recv() {
                Ok(name) => {
                    is_new = true;
                    for marks in &mut sides.marks {
                        marks.insert(name.clone(), Mark::Inside);
                    }
                }
                Err(TryRecvError::Empty) => return is_new,
                Err(TryRecvError::Disconnected) => {
                    sides.looking = None;
                    return true;
                }
            }
        }
    }

    /// Whether comparing is over.
    #[cfg(test)]
    pub fn compared(&self) -> bool {
        let sides = self.files.sides.as_ref();
        sides.is_none_or(|it| it.comparing.is_none() && it.looking.is_none())
    }

    fn mark_of(&self, tab: &Tab, item: &Item<'_>) -> Option<Mark> {
        let sides = self.files.sides.as_ref()?;
        let at = sides.pair.iter().position(|side| side.tab == tab.id)?;
        let marks = sides.marks.get(at)?;
        (item.depth() == 0).then(|| marks.get(item.name()).copied())?
    }
}

/// `el`, which shows `item`, with a bar along its edge that tells how it differs from the other
/// panel: in the accent when only this side has it, green when it is newer here, amber when its
/// size or what is in it is different.
pub fn marked(app: &App, tab: &Tab, item: &Item<'_>, el: El) -> El {
    let Some(mark) = app.mark_of(tab, item) else {
        return el;
    };
    let c = &app.look.colors;
    let (color, says) = match mark {
        Mark::Only => (c.accent, "only here"),
        Mark::Newer => (c.good, "newer here"),
        Mark::Size => (c.warn, "of another size here"),
        Mark::Inside => (c.warn, "with other things inside"),
    };
    let bar = rune::el()
        .pin(Some(1.0), Some(4.0), None, Some(4.0))
        .w(3.0)
        .radius(1.5)
        .fill(color)
        .role("img")
        .label(says);
    el.child(bar)
}
