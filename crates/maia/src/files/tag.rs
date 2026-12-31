//! Tags and colour labels: giving them to files and taking them away.

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use maia_config::Command;
use maia_fs::tags::{self, Edit, LABELS};
use maia_ops::undo::{Change, Kind, Record};
use maia_ui::{Button, Dialog as Sheet, TextField, check, dot, icons, line, style};
use rune::{Cx, El, TextEdit, Tx};

use super::common::{name, what};
use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::list::label_color;
use crate::writes::Written;

const NEW: &str = "labels/new";
/// The longest tag: as much as a list can show, and far below what a disk keeps of all of them.
const LONGEST: usize = 100;

/// Tags being written to files.
pub struct Tagging {
    label: String,
    done: String,
    /// The change, when it is made to every file with the tag.
    everywhere: Option<Edit>,
    outcome: Written<tags::Outcome>,
}

/// Which tags some files have.
struct Labels {
    paths: Vec<PathBuf>,
    /// The tags each of them has; nothing until they are read.
    have: Option<Vec<Vec<String>>>,
    reading: Option<Receiver<Vec<Vec<String>>>>,
    new: TextEdit,
}

impl Labels {
    /// How many have `tag`.
    fn with(&self, tag: &str) -> usize {
        let has = |tags: &&Vec<String>| tags.iter().any(|it| it.eq_ignore_ascii_case(tag));
        self.have.iter().flatten().filter(has).count()
    }

    /// Every tag that is offered: the colours, those known, and those on the files.
    fn offered(&self, app: &App) -> Vec<String> {
        let mut words: Vec<String> = app.saved.tags.clone();
        words.extend(app.engines.tags.known());
        words.extend(self.have.iter().flatten().flatten().cloned());
        words.retain(|tag| tags::label(tag).is_none());
        words.sort_by_key(|tag| tag.to_lowercase());
        words.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        let labels = LABELS.iter().map(|label| (*label).to_owned());
        labels.chain(words).collect()
    }

    fn row(&self, app: &App, tag: &str) -> El {
        let look = &app.look;
        let c = &look.colors;
        let (with, all) = (self.with(tag), self.paths.len());
        let on = with == all && all > 0;
        let sign = match label_color(look, tag) {
            Some(color) => rune::row()
                .size(16.0, 16.0)
                .center()
                .child(dot(color, 10.0)),
            None => rune::icon(&icons::TAG, 16.0).color(c.quiet),
        };
        let some =
            (with > 0 && !on).then(|| line(format!("{with} of {all}"), style::META, c.quiet));
        let row = rune::row()
            .key(format!("labels/tag/{tag}"))
            .w_full()
            .h(style::HIGH)
            .px(8.0)
            .gap(10.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .role("checkbox")
            .label(tag)
            .checked(on)
            .child(check(look, on, with > 0 && !on))
            .child(sign)
            .child(
                line(tag, style::TEXT, c.ink)
                    .truncate()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            )
            .children(some);
        let tag = tag.to_owned();
        look.answers(row, None)
            .on_press(move |app: &mut App, _: &mut Tx| app.label(&tag, !on))
    }
}

impl Dialog for Labels {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let about = match self.paths.as_slice() {
            [one] => format!("On {}", name(one)),
            many => format!("On {}", maia_base::say::count(many.len(), "item", "items")),
        };
        let offered = self.offered(app);
        let rows = rune::col()
            .w_full()
            .children(offered.iter().map(|tag| self.row(app, tag)));
        let trouble = tag_trouble(&self.new.text);
        let field = TextField::new(look, NEW, &self.new, "New tag")
            .icon(&icons::PLUS)
            .wrong(trouble.is_some())
            .el(
                |app: &mut App| app.field_in(|it: &mut Self| &mut it.new),
                |_: &mut App, _: &mut Tx| {},
                |app: &mut App, _: &mut Tx| app.label_new(),
            );
        let why = trouble.map(|why| line(why, style::META, look.colors.danger));
        Sheet::new(look, "labels", "Tags")
            .icon(&icons::TAGS)
            .about(about)
            .width(360.0)
            .body(std::iter::once(rows).chain([field]).chain(why))
            .foot([Button::new(look, "labels/done", "Done")
                .kind(maia_ui::Kind::Main)
                .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                .el()])
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn poll(&mut self, _: &mut App, _: &mut Tx) -> News {
        let Some(read) = self.reading.as_ref().and_then(|it| it.try_recv().ok()) else {
            return News::None;
        };
        (self.have, self.reading) = (Some(read), None);
        News::Some
    }

    #[cfg(test)]
    fn is_busy(&self) -> bool {
        self.reading.is_some()
    }
}

/// What is wrong with `typed` as a tag, if anything.
pub fn tag_trouble(typed: &str) -> Option<&'static str> {
    if typed.contains(',') {
        // It would be two of them for every program.
        return Some("A tag cannot have a comma");
    }
    (typed.len() > LONGEST).then_some("That is too long for a tag")
}

impl App {
    /// Opens the list of tags for what is chosen.
    pub fn open_labels(&mut self) {
        let Some(paths) = self.chosen_on_disk("Choose what to tag first") else {
            return;
        };
        let labels = self.labels_of(paths);
        self.show(labels);
    }

    /// The same for `paths`, over the dialog that is open.
    pub(super) fn label_over(&mut self, paths: Vec<PathBuf>) {
        let labels = self.labels_of(paths);
        self.show_over(labels);
    }

    fn labels_of(&self, paths: Vec<PathBuf>) -> Labels {
        Labels {
            reading: Some(self.read_labels(&paths)),
            paths,
            have: None,
            new: TextEdit::default(),
        }
    }

    fn read_labels(&self, paths: &[PathBuf]) -> Receiver<Vec<Vec<String>>> {
        let paths = paths.to_vec();
        self.engines
            .long_errand(move || paths.iter().map(|path| tags::read(path)).collect())
    }

    /// Gives the files of the open list `tag`, or takes it from them.
    fn label(&mut self, tag: &str, on: bool) {
        let Some(open) = self.dialog_as::<Labels>() else {
            return;
        };
        let paths = open.paths.clone();
        // Shown at once; it is read again when it is written.
        for tags in open.have.iter_mut().flatten() {
            let edit = if on {
                Edit::Add(tag.to_owned())
            } else {
                Edit::Remove(tag.to_owned())
            };
            *tags = edit.apply(tags);
        }
        if on {
            self.tag(paths, tag);
        } else {
            self.untag(paths, tag);
        }
    }

    fn label_new(&mut self) {
        let Some(open) = self.dialog_as::<Labels>() else {
            return;
        };
        let tag = open.new.text.trim().to_owned();
        if tag.is_empty() || tag_trouble(&tag).is_some() {
            return;
        }
        open.new = TextEdit::default();
        self.label(&tag, true);
    }

    /// Gives `paths` the tag `tag`.
    pub fn tag(&mut self, paths: Vec<PathBuf>, tag: &str) {
        let known = &mut self.saved.tags;
        if tags::label(tag).is_none() && !known.iter().any(|it| it.eq_ignore_ascii_case(tag)) {
            known.push(tag.to_owned());
            self.keep_saved();
        }
        let what = what(&paths);
        self.write_tags(
            paths,
            Edit::Add(tag.to_owned()),
            false,
            [
                format!("Tag {what} “{tag}”"),
                format!("Tagging {what}"),
                format!("Tagged {what} “{tag}”"),
            ],
        );
    }

    /// Takes the tag `tag` from `paths`.
    pub fn untag(&mut self, paths: Vec<PathBuf>, tag: &str) {
        let what = what(&paths);
        self.write_tags(
            paths,
            Edit::Remove(tag.to_owned()),
            false,
            [
                format!("Take “{tag}” off {what}"),
                format!("Taking “{tag}” off {what}"),
                format!("Took “{tag}” off {what}"),
            ],
        );
    }

    /// `everywhere` is for all files with a tag: what else knows of it follows then. The words say
    /// that it is to be done, that it is done now, and that it was.
    pub fn write_tags(
        &mut self,
        paths: Vec<PathBuf>,
        edit: Edit,
        everywhere: bool,
        [label, doing, done]: [String; 3],
    ) {
        let tags = Arc::clone(&self.engines.tags);
        let known = everywhere.then(|| edit.clone());
        let outcome = self.engines.write(doing, move || tags.edit(&paths, &edit));
        self.files.tagging.push(Tagging {
            label,
            done,
            everywhere: known,
            outcome,
        });
    }

    /// Takes in tags that were written. True when there are any.
    pub fn poll_tagging(&mut self) -> bool {
        let mut over = Vec::new();
        for it in std::mem::take(&mut self.files.tagging) {
            match it.outcome.try_recv() {
                Ok(outcome) => over.push((it, outcome)),
                Err(TryRecvError::Empty) => self.files.tagging.push(it),
                Err(TryRecvError::Disconnected) => {}
            }
        }
        let changed = !over.is_empty();
        for (it, tags::Outcome { changes, failed }) in over {
            let is_changed = !changes.is_empty();
            // Before the notice, as it ends what was offered about an older change.
            if is_changed {
                let files = changes.into_iter();
                let files = files.map(|it| (it.path, it.before, it.after)).collect();
                self.changed(Record::New(Change {
                    label: it.label,
                    kind: Kind::Tagged(files),
                    left: Vec::new(),
                }));
            }
            if let Some((path, why)) = failed.first() {
                let more = failed.len() - 1;
                let more = (more > 0).then(|| format!(", and {more} more"));
                let words = format!("Couldn't tag {}: {why}", name(path));
                self.notices.complain(words + &more.unwrap_or_default());
            } else if is_changed {
                self.notices.done_with(it.done, "Undo", Command::Undo);
            } else {
                self.notices.say("That is so already");
            }
            if let Some(edit) = it.everywhere {
                if failed.is_empty() {
                    self.tag_known(&edit);
                }
                self.rules_changed();
            }
        }
        changed
    }
}
