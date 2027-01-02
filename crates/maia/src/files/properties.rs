//! Properties: what is known of one item or of several, a checksum, and who may do what with
//! them.

mod facts;
mod rights;
mod sum;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use maia_base::time::Room;
use maia_base::{can, say};
use maia_ui::{
    Button, Dialog as Sheet, IconButton, Kind, Look, drive_sign, hairline, icons, line, style,
    words,
};
use rune::{Cx, El, Tx, WakeKey};

use super::common::{name, sign};
use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::places::computer::room_meter;
use facts::Facts;
use rights::Rights;
use sum::Sum;

const AGAIN: WakeKey = WakeKey::new(24);
/// How often what is shown is read again: another program may change it.
const EVERY: Duration = Duration::from_secs(2);
/// Read again for as many items at most. More take a while.
const LIVELY: usize = 200;
/// The width of the names of facts.
const SIDE: f32 = 80.0;
/// The side of the picture or the sign of the one item.
const SIGN: f32 = 44.0;

/// The dialog.
struct Properties {
    paths: Vec<PathBuf>,
    facts: Option<Facts>,
    reading: Option<Receiver<Facts>>,
    /// When they were read last.
    read: Instant,
    /// They are being changed: they are read again when that is done, however many they are.
    changing: bool,
    rights: Rights,
    sum: Sum,
}

impl Properties {
    fn one(&self) -> Option<&Path> {
        match self.paths.as_slice() {
            [one] => Some(one),
            _ => None,
        }
    }

    /// The picture of the one item, or its sign as it is in a list; for several, that this is
    /// about what is known of them.
    fn sign(&self, app: &App) -> Option<El> {
        let (look, path) = (&app.look, self.one()?);
        let item = self.facts.as_ref().and_then(|facts| facts.items.first());
        let picture = item.and_then(|item| app.picture_of(path, item.modified, SIGN));
        let is_folder = item.is_some_and(|item| item.folder);
        let of_finder = || app.finder_sign(path, is_folder, SIGN);
        if let Some(sign) = picture.or_else(|| item.and_then(|_| of_finder())) {
            return Some(sign);
        }
        if let Some(volume) = app.volume_at(path) {
            return Some(drive_sign(look, SIGN, volume.icon()));
        }
        if is_folder {
            return Some(app.folder_at(path, SIGN));
        }
        // Paper is narrower than its square, and its edge belongs above that of the words.
        Some(sign(look, path, false, SIGN).mx(-7.0))
    }

    /// Takes in what was read, and asks for the picture of the one item.
    fn take(&mut self, app: &mut App, facts: Facts) {
        if let (Some(path), Some(item)) = (self.one(), facts.items.first())
            && item.file
        {
            app.want_over(vec![(path.to_path_buf(), item.modified)], SIGN);
        }
        self.facts = Some(facts);
    }

    /// What it is, under its name.
    fn about(&self) -> String {
        let Some(facts) = &self.facts else {
            return String::new();
        };
        if self.one().is_some() {
            return if facts.items.is_empty() {
                "It is no longer there".into()
            } else {
                facts.kind.clone()
            };
        }
        let folders = facts.items.iter().filter(|item| item.folder).count();
        let files = facts.items.len() - folders;
        let parts = [
            (files > 0).then(|| say::count(files, "file", "files")),
            (folders > 0).then(|| say::count(folders, "folder", "folders")),
        ];
        parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
    }

    /// How much is in all of them, as far as that is added up, and whether it is all of it.
    fn size(app: &App, facts: &Facts) -> (maia_fs::stats::Total, bool) {
        let (mut sum, mut whole) = (maia_fs::stats::Total::default(), true);
        for item in &facts.items {
            if !item.folder {
                sum.size += item.size;
                continue;
            }
            match app.engines.totals.known().ask(&item.path) {
                Some(total) => sum += total,
                None => whole = false,
            }
        }
        (sum, whole)
    }

    fn size_row(&self, app: &App, facts: &Facts) -> El {
        let look = &app.look;
        let c = &look.colors;
        let (total, whole) = Self::size(app, facts);
        let folders = facts.items.iter().any(|item| item.folder);
        // One folder has a second line, which is there from the start: nothing below it moves.
        let has_more = folders && self.one().is_some();
        if !whole && total.size == 0 {
            let adding = line("Adding up", style::TEXT, c.quiet);
            let more = has_more.then(|| line(" ", style::TEXT, c.quiet));
            return fact(look, "Size", rune::col().child(adding).children(more));
        }
        let mut words_of = say::size(total.size);
        if total.size >= 1_000 {
            words_of = format!("{words_of} ({} bytes)", say::number(total.size));
        }
        if !whole {
            words_of.push_str(" so far");
        }
        let inside = (has_more && whole).then(|| {
            let number = |n: u64, one: &str, many: &str| {
                format!("{} {}", say::number(n), if n == 1 { one } else { many })
            };
            let files = number(total.files, "file", "files");
            let folders = number(total.folders, "folder", "folders");
            let mut words = format!("{files}, {folders}");
            if total.away > 0 {
                let here = say::size(total.size - total.away.min(total.size));
                words = format!("{words}, {here} of it on this disk");
            }
            line(words, style::TEXT, c.quiet)
        });
        let both = rune::col()
            .child(line(words_of, style::TEXT, c.ink))
            .children(inside);
        fact(look, "Size", both)
    }

    fn place_row(&self, app: &App) -> Option<El> {
        let look = &app.look;
        let folder = self.paths.first()?.parent()?.to_path_buf();
        // What was found may come from many folders.
        if !self.paths.iter().all(|path| path.parent() == Some(&folder)) {
            let many = line("Several folders", style::TEXT, look.colors.ink);
            return Some(fact(look, "Folder", many));
        }
        let shown = words(app.short(&folder), style::TEXT, look.colors.ink)
            .selectable(true)
            .shrink();
        let copy = IconButton::new(look, "properties/copy", &icons::COPY, "Copy Path")
            .size(24.0)
            .on_press(move |app: &mut App, tx: &mut Tx| {
                app.copy_path(&folder, false, tx);
            })
            .el();
        let row = rune::row().gap(4.0).items_center().child(shown).child(copy);
        Some(fact(look, "Folder", row))
    }

    fn room_row(look: &Look, facts: &Facts) -> Option<El> {
        let c = &look.colors;
        let room @ [total, free] = facts.room?;
        let bar = room_meter(look, room, c.accent)?;
        let words = format!("{} free of {}", say::size(free), say::size(total));
        let row = rune::row()
            .gap(10.0)
            .items_center()
            .child(line(words, style::TEXT, c.ink))
            .child(rune::row().w(96.0).child(bar));
        Some(fact(look, "Drive", row))
    }

    fn tags_row(&self, look: &Look, facts: &Facts) -> El {
        let c = &look.colors;
        let named = if self.one().is_none() {
            None
        } else if facts.tags.is_empty() {
            Some(line("None", style::TEXT, c.quiet))
        } else {
            Some(words(facts.tags.join(", "), style::TEXT, c.ink).shrink())
        };
        let edit = Button::new(look, "properties/tags", "Edit…")
            .on_press(|app: &mut App, _: &mut Tx| app.labels_over())
            .el();
        let row = rune::row()
            .gap(10.0)
            .items_center()
            .children(named)
            .child(edit);
        fact(look, "Tags", row)
    }

    fn opens_row(&self, app: &App) -> Option<El> {
        let look = &app.look;
        let one = self.one()?;
        let facts = self.facts.as_ref()?;
        if facts.items.first().is_none_or(|item| item.folder) {
            return None;
        }
        let known = facts.opens.clone();
        let is_known = known.is_some();
        let ink = if is_known {
            look.colors.ink
        } else {
            look.colors.quiet
        };
        let change = can::SET_PROGRAMS.then(|| {
            let path = one.to_path_buf();
            Button::new(look, "properties/opens", "Change…")
                .on_press(move |app: &mut App, _: &mut Tx| {
                    app.programs_over(path.clone());
                })
                .el()
        });
        let row = rune::row()
            .gap(10.0)
            .items_center()
            .child(
                line(
                    known.unwrap_or_else(|| "Nothing yet".into()),
                    style::TEXT,
                    ink,
                )
                .shrink(),
            )
            .children(change);
        Some(fact(look, "Opens with", row))
    }

    fn dates(app: &App, facts: &Facts) -> Vec<El> {
        let look = &app.look;
        let of = |label: &str, at: Option<i64>| {
            let at = at?;
            let written = app.dated(at, Room::Wide);
            Some(fact(
                look,
                label,
                line(written, style::TEXT, look.colors.ink),
            ))
        };
        let [created, modified, accessed] = facts.dates;
        [
            of("Created", created),
            of("Modified", modified),
            of("Opened", accessed),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn parts(&self, app: &App, facts: &Facts) -> Vec<El> {
        let look = &app.look;
        let group = |rows: Vec<El>| rune::col().w_full().children(rows);
        let mut first: Vec<El> = self.place_row(app).into_iter().collect();
        first.push(self.size_row(app, facts));
        first.extend(Self::room_row(look, facts));
        first.extend(facts.link.as_ref().map(|to| {
            let to = words(to.clone(), style::TEXT, look.colors.ink).selectable(true);
            fact(look, "Leads to", to)
        }));
        first.extend(self.opens_row(app));
        first.push(self.tags_row(look, facts));
        let mut parts = vec![group(first)];
        let dates = Self::dates(app, facts);
        if !dates.is_empty() {
            parts.extend([hairline(look), group(dates)]);
        }
        let is_file = facts.items.first().is_some_and(|item| item.file);
        if is_file && self.one().is_some() {
            parts.extend([hairline(look), self.sum.view(app)]);
        }
        if can::PERMISSIONS {
            parts.extend([hairline(look), self.rights.view(app, &facts.items)]);
        }
        parts
    }
}

/// A fact and what it is called.
fn fact(look: &Look, label: &str, value: El) -> El {
    rune::row()
        .w_full()
        .gap(12.0)
        .items_start()
        .child(
            rune::row()
                .size(SIDE, style::HIGH)
                .items_center()
                .child(line(label, style::TEXT, look.colors.quiet)),
        )
        .child(
            rune::row()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .min_h(style::HIGH)
                .items_center()
                .child(value),
        )
}

impl Dialog for Properties {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let title = match self.one() {
            Some(one) => name(one),
            None => say::count(self.paths.len(), "item", "items"),
        };
        let there = self.facts.as_ref().filter(|facts| !facts.items.is_empty());
        let body = there.map_or_else(Vec::new, |facts| self.parts(app, facts));
        let changed = self.rights.is_changed() && there.is_some();
        let close = Button::new(
            look,
            "properties/no",
            if changed { "Cancel" } else { "Close" },
        )
        .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
        .el();
        let yes = changed.then(|| {
            Button::new(look, "properties/yes", "Change Permissions")
                .kind(Kind::Main)
                .on_press(|app: &mut App, _: &mut Tx| app.change_rights())
                .el()
        });
        let system = (can::SYSTEM_PROPERTIES && there.is_some()).then(|| {
            let paths = self.paths.clone();
            Button::new(look, "properties/system", "Windows Properties…")
                .on_press(move |app: &mut App, _: &mut Tx| app.system_properties_of(paths.clone()))
                .el()
        });
        let sheet = Sheet::new(look, "properties", title);
        let sheet = match self.sign(app) {
            Some(sign) => sheet.sign(sign),
            None => sheet.icon(&icons::INFO),
        };
        let sheet = sheet
            .about(self.about())
            .width(480.0)
            .body(body)
            .foot(system.into_iter().chain([close]).chain(yes));
        sheet.el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        let mut news = self.sum.poll();
        if self.changing && self.reading.is_none() && app.jobs.running.is_empty() {
            self.changing = false;
            self.reading = Some(facts::read(app, &self.paths));
        }
        if self.reading.is_none() && self.paths.len() <= LIVELY {
            match EVERY.checked_sub(self.read.elapsed()) {
                Some(rest) if !rest.is_zero() => tx.wake_after_key(AGAIN, rest),
                _ => self.reading = Some(facts::read(app, &self.paths)),
            }
        }
        if let Some(facts) = self.reading.as_ref().and_then(|it| it.try_recv().ok()) {
            (self.reading, self.read) = (None, Instant::now());
            tx.wake_after_key(AGAIN, EVERY);
            if self.facts.as_ref() != Some(&facts) {
                self.take(app, facts);
                news = true;
                tx.instant();
            }
        }
        if news { News::Some } else { News::None }
    }

    #[cfg(test)]
    fn is_busy(&self) -> bool {
        self.facts.is_none() || self.sum.is_busy()
    }
}

impl App {
    /// Shows the properties of what is chosen, or of the folder itself.
    pub(super) fn show_properties(&mut self) {
        let mut paths = self.tab().targets();
        if self.tab().archive.is_some() {
            return self.notices.say("Extract it from the archive first");
        }
        if paths.is_empty() {
            paths.push(self.tab().path.clone());
        }
        self.properties_of(paths);
    }

    /// Shows the properties of `paths`.
    pub fn properties_of(&mut self, paths: Vec<PathBuf>) {
        if paths
            .iter()
            .any(|path| crate::place::unmounted(path).is_some())
        {
            return self.notices.say("Mount the drive first");
        }
        if paths.iter().any(|path| crate::place::is_drawn(path)) {
            return self.notices.say("Choose something to see its properties");
        }
        let reading = Some(facts::read(self, &paths));
        self.show(Properties {
            paths,
            facts: None,
            reading,
            read: Instant::now(),
            changing: false,
            rights: Rights::default(),
            sum: Sum::default(),
        });
    }

    fn labels_over(&mut self) {
        if let Some(paths) = self.dialog_as::<Properties>().map(|it| it.paths.clone()) {
            self.label_over(paths);
        }
    }

    fn change_rights(&mut self) {
        self.in_dialog(|it: &mut Properties, app| {
            it.rights.apply(app, it.paths.clone());
            it.changing = true;
            News::Some
        });
    }
}
