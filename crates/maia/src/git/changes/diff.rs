//! The change of the file that is chosen, with what can be staged of it.

use maia_git::act::Discard;
use maia_git::work::List;
use maia_ui::{Button, IconButton, Look, empty, icons, line, spinner, style};
use rune::{El, ScrollSpec, Tx, WheelEvent};

use super::Changes;
use super::deeds::Deed;
use crate::app::App;
use crate::git::diff::{Draw, HIGH, note};
use crate::git::page::{changes_mut, changes_of};
use crate::git::reader::{BAR, counts, file_name, letter};
use crate::panels::Id;

impl Changes {
    /// The key of the viewport: each file has its own, which begins at its top.
    pub(super) fn change_key(&self, id: Id) -> String {
        let of = self.at.as_ref().map(|(list, path)| {
            let list = if *list == List::Staged { 's' } else { 'c' };
            format!("{list}/{}", path.display())
        });
        format!("git/{}/change/{}", id, of.unwrap_or_default())
    }

    /// The change with its bar, in `room`. `has_back` when it stands in place of the lists.
    pub fn change(&self, app: &App, id: Id, room: [f32; 2], has_back: bool) -> El {
        let look = &app.look;
        let place = rune::col().size(room[0], room[1]);
        if self.is_clean() || self.page.work().is_none() {
            return place;
        }
        if self.at.is_none() {
            let why = "Choose a file to see what changed in it.";
            return place.child(empty(look, &icons::FILE, "Nothing chosen", why, None));
        }
        let bar = self.change_bar(app, id, room[0], has_back);
        let below = [room[0], (room[1] - BAR - 1.0).max(0.0)];
        place
            .child(bar)
            .child(maia_ui::hairline(look))
            .child(self.change_below(app, id, below))
    }

    fn change_bar(&self, app: &App, id: Id, width: f32, has_back: bool) -> El {
        let look = &app.look;
        let bar = rune::row().w(width).h(BAR).px(12.0).gap(4.0).items_center();
        let back = has_back.then(|| {
            let key = format!("git/{id}/back");
            IconButton::new(look, key, &icons::ARROW_LEFT, "Back")
                .keys(vec!["Esc".into()])
                .on_press(move |app: &mut App| {
                    if let Some(changes) = changes_mut(app, id) {
                        changes.is_inside = false;
                    }
                })
                .el()
        });
        let bar = bar.children(back);
        let Some((list, file)) = self.chosen() else {
            return bar;
        };
        let Some(at) = self
            .page
            .work()
            .and_then(|work| work.list(list).iter().position(|it| it == file))
        else {
            return bar;
        };
        let has_room = width >= 480.0;
        let move_file = Button::new(
            look,
            format!("git/{id}/move"),
            match (list, has_room) {
                (List::Staged, true) => "Unstage File",
                (List::Unstaged, true) => "Stage File",
                (List::Staged, false) => "Unstage",
                (List::Unstaged, false) => "Stage",
            },
        )
        // What git would take for settled still has both sides in it.
        .off(self.work_diff().is_some_and(|it| !it.conflicts.is_empty()))
        .on_press(move |app: &mut App, _: &mut Tx| app.do_with_changes(id, Deed::Move(list, at)))
        .el();
        let can_discard = list == List::Unstaged && Discard::of(file).is_some();
        let discard = can_discard.then(|| {
            let key = format!("git/{id}/give-up");
            IconButton::new(
                look,
                key,
                &icons::UNDO_2,
                "Discard the Changes to This File",
            )
            .on_press(move |app: &mut App| app.do_with_changes(id, Deed::Discard(at)))
            .el()
        });
        let numbers = file
            .lines
            .filter(|_| has_room)
            .map(|lines| rune::row().gap(6.0).px(8.0).children(counts(look, lines)));
        bar.child(letter(look, file.change, &file.explained()))
            .child(file_name(look, file, has_room, (width - 300.0).max(72.0)).pl(6.0))
            .child(rune::el().grow(1.0))
            .children(numbers)
            .children(has_back.then(|| self.steps(look, id)).into_iter().flatten())
            .children((self.laid.is_some() && width >= 380.0).then(|| self.ways(app, id)))
            .children(discard)
            .child(move_file.ml(4.0))
    }

    /// The ways to the other files while their list is not in sight.
    fn steps(&self, look: &Look, id: Id) -> [El; 2] {
        let step = |by: isize, icon, words, key: &str| {
            IconButton::new(look, format!("git/{id}/step/{by}"), icon, words)
                .keys(vec![key.to_owned()])
                .off(self.neighbour(by).is_none())
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    if let Some(changes) = changes_mut(app, id) {
                        changes.step(id, by, tx);
                    }
                })
                .el()
        };
        [
            step(-1, &icons::CHEVRON_UP, "Previous File", "["),
            step(1, &icons::CHEVRON_DOWN, "Next File", "]"),
        ]
    }

    fn ways(&self, app: &App, id: Id) -> El {
        let look = &app.look;
        let side = format!("git/{id}/side");
        let side = IconButton::new(look, side, &icons::COLUMNS_2, "Side by Side")
            .on(self.is_side)
            .on_press(|app: &mut App| app.toggle_diff_side())
            .el();
        let wrap = format!("git/{id}/wrap");
        let wrap = IconButton::new(look, wrap, &icons::WRAP_TEXT, "Wrap Long Lines")
            .on(self.wraps)
            .on_press(move |app: &mut App| {
                if let Some(changes) = changes_mut(app, id) {
                    changes.wraps = !changes.wraps;
                    changes.across = 0.0;
                }
            })
            .el();
        rune::row().gap(4.0).child(side).child(wrap)
    }

    fn change_below(&self, app: &App, id: Id, room: [f32; 2]) -> El {
        let look = &app.look;
        let place = rune::col().size(room[0], room[1]);
        let trouble = self.shown().and_then(|open| open.trouble());
        if let Some(why) = trouble {
            let what = "This change can't be read";
            return place.child(empty(
                look,
                &icons::CIRCLE_ALERT,
                what,
                why.to_owned(),
                None,
            ));
        }
        let Some(shown) = self.work_diff() else {
            let wait = spinner(look, 18.0, look.colors.quiet).label("Loading");
            return place.center().child(wait);
        };
        if !shown.conflicts.is_empty() {
            return self.conflicts(app, id, &shown.conflicts, room);
        }
        if let Some(nothing) = shown.diff.nothing {
            return place.child(empty(look, &icons::FILE, nothing.to_string(), "", None));
        }
        let count = self.laid.as_ref().map_or(0, |laid| laid.rows.len());
        let rows = rune::col()
            .key("rows")
            .w_full()
            .growth(rune::GrowthSpec::default())
            .virtual_rows(
                count + usize::from(shown.diff.is_cut),
                HIGH,
                |_: &App, row| row.to_string().into(),
                move |app: &App, row| match changes_of(app, id) {
                    // The list names its rows itself, and a line has a name of its own.
                    Some(changes) => rune::row().w_full().child(changes.change_row(app, id, row)),
                    None => rune::el().h(HIGH),
                },
            );
        place
            .key(self.change_key(id))
            .scroll(ScrollSpec::default())
            .pb(16.0)
            .child(rows)
            .on_wheel(move |app: &mut App, wheel: WheelEvent, _: &mut Tx| {
                let wheel = app.wheel_way(wheel);
                let by = if wheel.mods.shift {
                    -wheel.dy
                } else {
                    -wheel.dx
                };
                let is_across = by.abs() > wheel.dy.abs() || wheel.mods.shift;
                is_across && changes_mut(app, id).is_some_and(|it| it.move_across(by, room[0]))
            })
    }

    fn move_across(&mut self, by: f32, width: f32) -> bool {
        let most = self
            .laid
            .as_ref()
            .map_or(0.0, |laid| Draw::beyond(laid, width));
        if self.wraps || most <= 0.0 {
            return false;
        }
        self.across = (self.across + by).clamp(0.0, most);
        true
    }

    fn change_row(&self, app: &App, id: Id, row: usize) -> El {
        let look = &app.look;
        let c = &look.colors;
        let (Some(shown), Some(laid)) = (self.work_diff(), &self.laid) else {
            return rune::el().h(HIGH);
        };
        if row >= laid.rows.len() {
            return note(
                look,
                "The rest is not shown. Stage the whole file to stage all of it",
            );
        }
        let list = self.at.as_ref().map(|(list, _)| *list);
        let picked = self.shown().and_then(|open| open.picked());
        let dress = |at: usize, cell: El| {
            let kind = shown.diff.lines().get(at).map(|line| line.kind);
            if kind.is_none_or(|kind| kind == maia_git::diff::LineKind::Same) {
                return cell;
            }
            let is_picked = picked.is_some_and(|picked| picked.lines.contains(&at));
            let bar = rune::el()
                .pin(Some(0.0), Some(0.0), None, Some(0.0))
                .w(3.0)
                .fill(c.accent);
            let cell = if is_picked { cell.child(bar) } else { cell };
            let cell = if self.is_inside && self.line == Some(at) {
                cell.border(1.0, c.cursor)
            } else {
                cell.hover_border(c.accent.alpha(0.35))
            };
            cell.key(format!("git/{id}/line/{at}"))
                .a11y_selected(is_picked)
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    let is_range = tx.mods().shift;
                    if let Some(changes) = changes_mut(app, id)
                        && let Some((list, path)) = changes.at.clone()
                    {
                        changes.line = Some(at);
                        changes.page.pick(list, &path, at, is_range);
                    }
                })
        };
        let end = |hunk: usize| {
            let verb = if list == Some(List::Staged) {
                "Unstage"
            } else {
                "Stage"
            };
            let many = picked
                .filter(|picked| picked.hunk == hunk)
                .map(|picked| picked.lines.len())
                .filter(|many| *many > 0);
            let name = match many {
                Some(1) => format!("{verb} 1 Line"),
                Some(many) => format!("{verb} {many} Lines"),
                None => format!("{verb} Hunk"),
            };
            let ink = if many.is_some() {
                c.on_accent
            } else {
                c.accent_text
            };
            let button = rune::row()
                .key(format!("git/{id}/hunk/{hunk}"))
                .h(24.0)
                .px(8.0)
                .items_center()
                .radius(look.corner(style::TINY))
                .role("button")
                .child(line(name.clone(), style::META, ink));
            let is_here = self.is_inside && self.hunk_at() == Some(hunk);
            let keys = is_here.then(|| "Enter".to_owned());
            let button = look.told(button, &name, keys.as_slice());
            let button = look
                .answers(button, many.is_some().then_some(c.accent))
                .on_press(move |app: &mut App| app.do_with_changes(id, Deed::MoveHunk(hunk)));
            Some(button)
        };
        Draw {
            look,
            diff: &shown.diff,
            laid,
            across: self.across,
            wraps: self.wraps,
            dress: &dress,
            end: &end,
        }
        .row(row)
    }
}
