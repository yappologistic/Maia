//! The files that are staged and those that are not.

use std::path::Path;

use maia_git::changed::ChangedFile;
use maia_git::work::List;
use maia_ui::{Button, IconButton, Kind, Look, check, empty, icons, line, spinner, style};
use rune::{El, ScrollSpec, Tx};

use super::deeds::Deed;
use super::{Changes, Line};
use crate::app::App;
use crate::git::page::{changes_mut, changes_of};
use crate::git::reader::{counts, file_name, in_words, letter, sign};
use crate::panels::Id;

const HIGH: f32 = 30.0;

/// The key of the viewport.
pub fn key(id: Id) -> String {
    format!("git/{id}/files")
}

/// Below this height the message scrolls with the files.
const LOW: f32 = 340.0;

fn scrolled(id: Id) -> El {
    rune::col()
        .key(key(id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .pb(8.0)
}

impl Changes {
    /// The message and the lists, in `room`.
    pub fn side(&self, app: &App, id: Id, room: [f32; 2], has_keys: bool) -> El {
        let look = &app.look;
        let place = rune::col().size(room[0], room[1]);
        if let Some(why) = self.page.trouble() {
            let what = "The changes can't be read";
            return place.child(empty(
                look,
                &icons::CIRCLE_ALERT,
                what,
                why.to_owned(),
                None,
            ));
        }
        if self.page.work().is_none() {
            let wait = spinner(look, 18.0, look.colors.quiet).label("Loading");
            return place.center().child(wait);
        }
        if self.is_clean() && !self.page.draft.is_amending() {
            let amend = Button::new(
                look,
                format!("git/{id}/amend-last"),
                "Amend the Last Commit",
            )
            .kind(Kind::Quiet)
            .on_press(move |app: &mut App, _: &mut Tx| {
                if let Some(changes) = changes_mut(app, id) {
                    changes.page.amend(true);
                }
            });
            let has_commit = self.page.work().is_some_and(|work| work.head.is_some());
            return place.child(empty(
                look,
                &icons::CIRCLE_CHECK,
                "No changes",
                "Every file is as it was in the last commit.",
                has_commit.then_some(amend),
            ));
        }
        let above = self.stopped(app, id).into_iter();
        // No commit can be made of files in conflict, so there is more room for these.
        let above = above.chain((!self.is_in_conflict()).then(|| self.message(app, id)));
        let files = scrolled(id);
        let rows = self.files(id, room[0], has_keys);
        if room[1] < LOW {
            // All of it moves, or no file would be in sight.
            return place.child(files.children(above).child(rows));
        }
        place.children(above).child(files.child(rows))
    }

    fn files(&self, id: Id, width: f32, has_keys: bool) -> El {
        rune::col()
            .key("rows")
            .w_full()
            .growth(rune::GrowthSpec::default())
            .virtual_rows(
                self.lines.len(),
                HIGH,
                |_: &App, row| row.to_string().into(),
                move |app: &App, row| match changes_of(app, id) {
                    Some(changes) => changes.row(app, id, row, width, has_keys),
                    None => rune::el().h(HIGH),
                },
            )
            .virtual_row_heights(|_: &App, _| HIGH)
            .role("listbox")
            .label("Changed files")
    }

    fn row(&self, app: &App, id: Id, row: usize, width: f32, has_keys: bool) -> El {
        match self.lines.get(row) {
            Some(Line::Head(list)) => self.head(app, id, *list),
            Some(Line::File(list, at)) => match self.file(*list, *at) {
                Some(file) => self.file_row(app, id, (*list, *at), file, width, has_keys),
                None => rune::el().h(HIGH),
            },
            None => rune::el().h(HIGH),
        }
    }

    fn head(&self, app: &App, id: Id, list: List) -> El {
        let look = &app.look;
        let c = &look.colors;
        let many = self.page.work().map_or(0, |work| work.list(list).len());
        let (name, all) = match list {
            List::Staged => ("Staged", "Unstage All"),
            List::Unstaged => ("Changes", "Stage All"),
        };
        let place = list as usize;
        let folded = self.folded.get(place).copied().unwrap_or_default();
        let icon = if folded {
            &icons::CHEVRON_RIGHT
        } else {
            &icons::CHEVRON_DOWN
        };
        let fold = rune::row()
            .key(format!("git/{id}/list/{place}"))
            .h(26.0)
            .px(10.0)
            .gap(6.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .role("button")
            .expanded(!folded)
            .label(format!("{name}, {many}"))
            .child(rune::icon(icon, 14.0).color(c.quiet))
            .child(line(name, style::HEAD, c.quiet))
            .child(line(many.to_string(), style::META, c.quiet));
        let fold = look.answers(fold, None).on_press(move |app: &mut App| {
            if let Some(changes) = changes_mut(app, id) {
                if let Some(folded) = changes.folded.get_mut(place) {
                    *folded = !*folded;
                }
                changes.lay();
            }
        });
        let all = rune::row()
            .key(format!("git/{id}/all/{place}"))
            .h(26.0)
            .px(12.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .role("button")
            .label(all)
            .child(line(all, style::META, c.accent_text));
        let all = look
            .answers(all, None)
            .on_press(move |app: &mut App| app.do_with_changes(id, Deed::MoveAll(list)));
        rune::row()
            .w_full()
            .h(HIGH)
            .px(8.0)
            .items_center()
            .child(fold)
            .child(rune::el().grow(1.0))
            .child(all)
    }

    fn file_row(
        &self,
        app: &App,
        id: Id,
        (list, at): (List, usize),
        file: &ChangedFile,
        width: f32,
        has_keys: bool,
    ) -> El {
        let look = &app.look;
        let c = &look.colors;
        let is_at = self
            .at
            .as_ref()
            .is_some_and(|(l, path)| *l == list && *path == file.path);
        let ground = match (is_at, has_keys) {
            (true, true) => Some(c.selected),
            (true, false) => Some(c.hover),
            _ => None,
        };
        let name = file.shown();
        let discard = (list == List::Unstaged).then(|| discard(look, id, at, &name));
        let kind = sign(Path::new(&file.path));
        let numbers = file.lines.map(|lines| counts(look, lines));
        let row = rune::row()
            .key(format!("git/{id}/changed/{}/{at}", list as usize))
            .w_full()
            .h(HIGH)
            .pl(4.0)
            .pr(12.0)
            .gap(6.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .hover_group()
            .role("option")
            .a11y_selected(is_at)
            .focusable(true)
            .tab_index(-1)
            .no_focus_ring()
            .label(in_words(file))
            .child(tick(look, id, (list, at), &name))
            .child(letter(look, file.change, &file.explained()))
            .child(rune::icon(kind.icon, 16.0).color(kind.color(look)))
            .child(file_name(look, file, true, width.max(360.0)))
            .child(rune::el().grow(1.0))
            .children(discard)
            .children(numbers.into_iter().flatten());
        let row = match ground {
            Some(ground) => row.fill(ground),
            None => row.hover_fill(c.hover),
        };
        let row = row
            .on_press(move |app: &mut App| app.work_file_pressed(id, list, at))
            .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| {
                app.work_file_menu(id, list, at, tx);
            });
        rune::row().w_full().px(8.0).child(row)
    }
}

/// Moves the file `name` to the other list.
fn tick(look: &Look, id: Id, (list, at): (List, usize), name: &str) -> El {
    let is_staged = list == List::Staged;
    let verb = if is_staged { "Unstage" } else { "Stage" };
    let tick = rune::row()
        .key(format!("git/{id}/tick/{}/{at}", list as usize))
        .size(26.0, 26.0)
        .center()
        .radius(look.corner(style::CONTROL))
        .role("checkbox")
        .checked(is_staged)
        .child(check(look, is_staged, false));
    let tick = look.told(tick, &format!("{verb} {name}"), &["Space".into()]);
    look.answers(tick, None)
        .on_press(move |app: &mut App| app.do_with_changes(id, Deed::Move(list, at)))
}

/// Gives up what is changed in the file `name`. Seen where the pointer is.
fn discard(look: &Look, id: Id, at: usize, name: &str) -> El {
    IconButton::new(
        look,
        format!("git/{id}/discard/{at}"),
        &icons::UNDO_2,
        format!("Discard the Changes to {name}"),
    )
    .keys(vec!["Del".into()])
    .size(24.0)
    .on_press(move |app: &mut App| app.do_with_changes(id, Deed::Discard(at)))
    .el()
    .group_opacity(0.0, 1.0)
}

impl App {
    fn work_file_pressed(&mut self, id: Id, list: List, at: usize) {
        let is_wide = crate::git::page::is_wide(self, id);
        let Some(changes) = changes_mut(self, id) else {
            return;
        };
        if let Some(file) = changes.file(list, at) {
            let path = file.path.clone();
            changes.open(Some((list, path)));
            changes.is_inside = !is_wide;
        }
    }
}
