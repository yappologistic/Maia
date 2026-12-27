//! The trash: putting things back, emptying it, and what is in it for too long.

#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use maia_base::files::free_name;
use maia_base::meant::Meant;
use maia_base::say;
use maia_base::words::THE_BIN;
use maia_base::{bin, can, the_bin};
use maia_fs::facts::Trashed;
use maia_ops::{Item, NoTrash, Task};
use maia_ui::icons;
use rune::{Tx, WakeKey};

use super::common::{GONE_FOR_GOOD, name, what};
use crate::app::App;
use crate::ask::Ask;
use crate::jobs::Running;
use crate::panel::Panel;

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

    /// Something in `folder` has changed.
    pub fn trash_changed(&mut self, folder: &Path) {
        self.files.trash.is_old |= self.files.trash.shown.contains(folder);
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

    /// Asks whether the task of `job` is done although what it replaces is gone for good, as is
    /// `told` with it.
    pub fn ask_unkept(&mut self, job: &Running, told: NoTrash) {
        let (task, done) = (Arc::clone(&job.job.task), job.done.clone());
        let title = format!("{}?", job.job.label.change());
        let ask = Ask::new(&icons::TRASH_2, title, format!("{GONE_FOR_GOOD}."));
        self.show(ask.danger().answer("Go On", move |app, _| {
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
                let seen = |item: Item| {
                    let file = Meant::now(item.file.clone());
                    (item, file)
                };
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
                            let done = Some(concat!("Nothing is in ", the_bin!()).to_owned());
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
            let (stem, rest) = bytes.split_at(maia_base::names::number_at(bytes));
            let stem = String::from_utf8_lossy(stem);
            let rest = String::from_utf8_lossy(rest);
            free = free_name(folder, format!("{stem} ({number}){rest}").as_ref());
        }
        given.push(free.clone());
        item.original = free;
    }
    items
}
