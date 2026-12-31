//! The trash: putting things back, emptying it, and what is in it for too long.

#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashMap};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use maia_base::files::free_name;
use maia_base::meant::Meant;
use maia_base::names;
use maia_base::say;
use maia_base::words::{BIN, THE_BIN};
use maia_base::work::lock;
use maia_base::{bin, can, the_bin};
use maia_fs::facts::Trashed;
use maia_fs::gather::read_named;
use maia_fs::listing::Builder;
use maia_ops::{Item, NoTrash, Task, Trash};
use maia_ui::icons;
use rune::{Tx, WakeKey};

use super::common::{GONE_FOR_GOOD, name, what};
use crate::app::App;
use crate::ask::Ask;
use crate::jobs::Running;
use crate::panel::Panel;
use crate::tab::Moment;

/// Said when something went that was to be deleted.
const GONE: &str = concat!("That is not in ", the_bin!(), " any more");

const DAY: i64 = 24 * 60 * 60;

/// How long a new number of days stands before anything is deleted by it. Somebody on the way
/// from 9 to 90 passes numbers that are not meant.
const SETTLED: Duration = Duration::from_secs(30);
const SWEEP: WakeKey = WakeKey::new(23);

/// When old things in the trash were looked for.
#[derive(Default)]
pub struct Sweep {
    /// The days for which it was done last; nothing before the first time.
    done: Option<u32>,
    /// The days that are set now, and since when.
    now: Option<(u32, Instant)>,
}

impl Sweep {
    /// How long until things older than `days` go. `None` when that is done.
    fn wait(&mut self, days: u32, now: Instant) -> Option<Duration> {
        if self.done == Some(days) {
            self.now = None;
            return None;
        }
        let since = match self.now {
            Some((known, since)) if known == days => since,
            _ => now,
        };
        self.now = Some((days, since));
        let rest = SETTLED.saturating_sub(now.saturating_duration_since(since));
        // Nobody is changing anything as the window opens.
        Some(self.done.map_or(Duration::ZERO, |_| rest))
    }
}

/// Whether what the trash says of its things was read.
#[derive(Default)]
pub struct Known {
    /// The trash folders that a panel shows.
    shown: BTreeSet<PathBuf>,
    /// Something in it changed since it was read.
    is_old: bool,
}

impl App {
    /// Whether `path` is the trash and only the system shows what is in it.
    pub fn is_shown_by_system(&self, path: &Path) -> bool {
        !can::TRASH && path == self.engines.around.bin.front()
    }

    /// `to`, or the page of the whole trash when that is the folder of one disk's.
    pub fn past_the_bins(&self, mut to: Moment) -> Moment {
        if let Some(whole) = self.engines.around.bin.gathered_for(&to.path) {
            to.path = whole;
        }
        to
    }

    /// The name of `path` where it stands for the trash of every disk. That is no folder, and its path
    /// is a word of the system that tells a person nothing.
    pub fn bin_at(&self, path: &Path) -> Option<&'static str> {
        self.engines.around.bin.is_gathered(path).then_some(BIN)
    }

    /// What the thing at `path` was called before it was thrown away, where the trash gives things
    /// other names.
    pub fn name_before(&self, path: &Path) -> Option<String> {
        let bin = &self.engines.around.bin;
        if !bin.is_gathered(&bin.front()) {
            return None;
        }
        let known = lock(&self.engines.knowledge.trashed);
        known.get(path).map(|was| name(&was.original))
    }

    /// Something in `folder` has changed.
    pub fn trash_changed(&mut self, folder: &Path) {
        let bin = &self.engines.around.bin;
        let shown = &self.files.trash.shown;
        self.files.trash.is_old |= shown.contains(folder)
            || shown.contains(&bin.front()) && bin.gathered_for(folder).is_some();
    }

    /// Has it read where the things in the trash come from, while a panel shows them.
    pub(super) fn know_trash(&mut self) {
        let bin = &self.engines.around.bin;
        let tabs = self.panels.iter().map(Panel::tab);
        let shown: BTreeSet<PathBuf> = tabs
            .filter_map(|tab| bin.around(&tab.path).map(Path::to_path_buf))
            .collect();
        let known = &mut self.files.trash;
        known.is_old |= !shown.is_subset(&known.shown);
        known.shown = shown;
        if known.shown.is_empty() || !std::mem::take(&mut known.is_old) {
            return;
        }
        let (bin, shown) = (bin.clone(), known.shown.clone());
        self.later(
            move || {
                let items = shown.iter().flat_map(|folder| bin.list_around(folder));
                let told = items.map(|item| {
                    let was = Trashed {
                        original: item.original,
                        deleted: item.deleted,
                    };
                    (item.file, was)
                });
                told.collect()
            },
            |app, known, _| app.engines.knowledge.learn_trash(known),
        );
    }

    /// Asks whether what is at `paths` now is deleted for good.
    pub fn ask_delete(&mut self, paths: Vec<PathBuf>) {
        let bin = &self.engines.around.bin;
        if self.tab().is_gathered && paths.iter().all(|path| bin.holds(path)) {
            return self.ask_purge(paths);
        }
        let title = match paths.as_slice() {
            [] => return,
            [one] => format!("Delete “{}” for good?", self.name_of_path(one)),
            many => format!(
                "Delete {} for good?",
                say::count(many.len(), "item", "items")
            ),
        };
        let about = concat!("This cannot be undone. Nothing goes to ", the_bin!(), ".");
        let ask = Ask::new(&icons::TRASH_2, title, about).about(paths.clone());
        let ask = ask.danger();
        let things = paths.clone();
        self.later(
            move || Meant::all(things),
            |app, things, _| {
                app.show_next(ask.answer("Delete", move |app, _| {
                    let done = format!("Deleted {}", what(&paths));
                    app.pass_over(&paths);
                    app.start(Task::Delete(things.clone()), Some(done));
                }));
            },
        );
    }

    /// The same with things in the trash, as it shows them. What the trash knows of them goes too.
    fn ask_purge(&mut self, chosen: Vec<PathBuf>) {
        let trash = self.engines.around.bin.clone();
        self.later(
            move || {
                let chosen: BTreeSet<PathBuf> = chosen.into_iter().collect();
                let mut items = trash.list();
                items.retain(|item| chosen.contains(&item.file));
                items.into_iter().map(seen).collect::<Vec<_>>()
            },
            |app, items, _| {
                let title = match items.as_slice() {
                    [] => return app.notices.say(GONE),
                    [(one, _)] => format!("Delete “{}” for good?", name(&one.original)),
                    many => format!("Delete {} items for good?", say::number(many.len() as u64)),
                };
                let were: Vec<_> = items
                    .iter()
                    .map(|(item, _)| item.original.clone())
                    .collect();
                let done = format!("Deleted {}", what(&were));
                app.show_next(
                    Ask::new(&icons::TRASH_2, title, "This cannot be undone.")
                        .about(were)
                        .danger()
                        .answer("Delete", move |app, _| {
                            let files: Vec<_> =
                                items.iter().map(|(item, _)| item.file.clone()).collect();
                            app.pass_over(&files);
                            app.start(Task::Purge(items.clone()), Some(done.clone()));
                        }),
                );
            },
        );
    }

    /// Asks, after what is asked already, whether the task of `job` is done although what it
    /// replaces is gone for good, as is `told` with it.
    pub fn ask_unkept(&mut self, job: &Running, told: NoTrash) {
        let (task, done) = (Arc::clone(&job.job.task), job.done.clone());
        let title = format!("{}?", job.job.label.change());
        let ask = Ask::new(&icons::TRASH_2, title, format!("{GONE_FOR_GOOD}."));
        self.show_next(ask.danger().of_a_job().answer("Go On", move |app, _| {
            app.start_told(Task::clone(&task), done.clone(), told.clone());
        }));
    }

    /// Puts what is chosen in the trash back where it was. What has its place by now is asked
    /// about.
    pub(super) fn restore_chosen(&mut self) {
        let chosen = self.tab().targets();
        let trash = self.engines.around.bin.clone();
        self.later(
            move || {
                let mut items = trash.list();
                items.retain(|item| chosen.contains(&item.file));
                let is_free = |item: &Item| item.original.symlink_metadata().is_err();
                items.into_iter().partition::<Vec<Item>, _>(is_free)
            },
            |app, (free, taken), _| app.restore(free, taken),
        );
    }

    fn restore(&mut self, free: Vec<Item>, taken: Vec<Item>) {
        if free.is_empty() && taken.is_empty() {
            return self.notices.say(concat!(
                "Choose something in ",
                the_bin!(),
                " to restore first"
            ));
        }
        self.restore_now(free, false);
        if taken.is_empty() {
            return;
        }
        let title = match taken.as_slice() {
            [one] => format!("There is another “{}” in its place", name(&one.original)),
            many => format!("The places of {} items are taken", many.len()),
        };
        let paths = taken.iter().map(|item| item.original.clone()).collect();
        let (both, over) = (taken.clone(), taken);
        self.show_next(
            Ask::new(
                &icons::TRASH_2,
                title,
                concat!(
                    "Keep Both gives what comes back a free name. Replace puts what is there now ",
                    "into ",
                    the_bin!(),
                    "."
                ),
            )
            .about(paths)
            .answer("Replace", move |app, _| {
                app.restore_now(over.clone(), true);
            })
            .answer("Keep Both", move |app, _| {
                app.restore_now(beside(both.clone()), false);
            }),
        );
    }

    fn restore_now(&mut self, items: Vec<Item>, over: bool) {
        if items.is_empty() {
            return;
        }
        let paths: Vec<_> = items.iter().map(|item| &item.original).collect();
        let done = format!("Restored {}", what(&paths));
        let task = if over {
            Task::RestoreOver(items)
        } else {
            Task::Restore(items)
        };
        self.start(task, Some(done));
    }

    /// Asks whether all that is in the trash is deleted.
    pub(super) fn ask_empty_trash(&mut self) {
        let trash = self.engines.around.bin.clone();
        self.later(
            move || {
                trash.list().into_iter().map(seen).collect::<Vec<_>>()
            },
            |app, items, _| {
                if items.is_empty() {
                    return app.notices.say(concat!("Nothing is in ", the_bin!()));
                }
                let count = say::count(items.len(), "item", "items");
                let about =
                    format!("{count} will be deleted for good, in {THE_BIN} of every drive. This cannot be undone.");
                app.show_next(
                    Ask::new(&icons::TRASH_2, concat!("Empty ", the_bin!(), "?"), about)
                        .danger()
                        .answer(concat!("Empty ", bin!()), move |app, _| {
                            // Something may have come since, or have nothing that says what it is.
                            let done = Some(format!("Deleted {count} for good"));
                            app.start(Task::Purge(items.clone()), done);
                        }),
                );
            },
        );
    }

    /// Deletes what is in the trash for longer than the person wants. Looked at when the window
    /// opens and when that is changed.
    pub(super) fn sweep_trash(&mut self, tx: &mut Tx) {
        let days = self.settings.trash_days;
        match self.files.sweep.wait(days, Instant::now()) {
            None => return,
            Some(rest) if !rest.is_zero() => return tx.wake_after_key(SWEEP, rest),
            Some(_) => self.files.sweep.done = Some(days),
        }
        if days == 0 || !can::TRASH {
            return;
        }
        let trash = self.engines.around.bin.clone();
        let cutoff = maia_base::time::now() - i64::from(days) * DAY;
        self.write_then(
            concat!("Emptying ", the_bin!()).to_owned(),
            move || trash.empty_older(cutoff),
            move |app, gone, _| {
                if gone > 0 {
                    let gone = say::count(gone, "item", "items");
                    app.notices.say(format!(
                        "Deleted {gone} that were in {THE_BIN} for more than {days} days"
                    ));
                }
            },
        );
    }
}

/// `item`, and which file that is now.
fn seen(item: Item) -> (Item, Meant) {
    let file = Meant::now(item.file.clone());
    (item, file)
}

/// Reads what is in the trash of every disk, each thing called as it was.
pub fn all_trashed(trash: &Trash) -> crate::tab::gathered::Trashed {
    let bins = trash.folders();
    let mut builder = Builder::top();
    let mut failed = None;
    for bin in &bins {
        let mut known: HashMap<OsString, String> = HashMap::new();
        for item in trash.list_around(bin) {
            if let Some(file) = item.file.file_name() {
                known.insert(file.to_owned(), said(&item.original));
            }
        }
        let called = |name: &[u8]| known.get(&*names::os(name)).cloned();
        if let Err(error) = read_named(bin, called, &mut builder) {
            failed = Some(error);
        }
    }
    match failed {
        // An empty list would say that nothing is in there.
        Some(error) if builder.is_empty() => Err(error),
        _ => Ok((bins, builder.finish())),
    }
}

/// The name of `original` as text.
fn said(original: &Path) -> String {
    let name = original.file_name().unwrap_or(original.as_os_str());
    name.to_string_lossy().into_owned()
}

/// The same with names that are free, each of them another.
fn beside(mut items: Vec<Item>) -> Vec<Item> {
    let mut given = Vec::new();
    for item in &mut items {
        let Some((folder, name)) = item.original.parent().zip(item.original.file_name()) else {
            continue;
        };
        let mut free = free_name(folder, name);
        // Two of one name may have been thrown away one after the other.
        let mut number = 1;
        while given.contains(&free) {
            number += 1;
            let bytes = name.as_encoded_bytes();
            let (stem, rest) = bytes.split_at(names::number_at(bytes));
            let stem = String::from_utf8_lossy(stem);
            let rest = String::from_utf8_lossy(rest);
            free = free_name(folder, format!("{stem} ({number}){rest}").as_ref());
        }
        given.push(free.clone());
        item.original = free;
    }
    items
}
