//! Free Up Space: what on the disk comes back by itself or was thrown away, to be deleted.

use maia_base::say;
use maia_find::free_up::{FreeUp, Part, Row, Section, reach};
use maia_ui::{Button, Inks, Kind, Look, check, icons, line, live_text, spinner, style};
use rune::{Color, El, GrowthSpec, Key, KeyEvent, ScrollSpec, Tx};

use super::{LIST, SpaceUsed, on};
use crate::app::App;
use crate::dialog::News;
use crate::find::duplicates;
use crate::find::rows::{self, row, status, step};
use crate::panels::Id;

const SECTION: f32 = 52.0;
const PART: f32 = 34.0;
/// The list is no wider than this: a line of it is read across.
const WIDE: f32 = 820.0;

impl SpaceUsed {
    pub(super) fn free_view(&self, app: &App, id: Id, [wide, _]: [f32; 2]) -> El {
        let Some(free) = &self.free else {
            return rows::nothing(&app.look, "Looking for what can go…");
        };
        let edge = if wide < 480.0 { 12.0 } else { 24.0 };
        let count = free.rows().len();
        let list = rune::col()
            .key(format!("{LIST}/rows"))
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                SECTION,
                |_: &App, at| rows::row_key(LIST, at).into(),
                move |app: &App, at| one(app, id, at),
            )
            .virtual_row_heights(move |app: &App, at| {
                let free = app.page_ref::<Self>(id).and_then(|page| page.free.as_ref());
                match free.and_then(|free| free.rows().get(at).copied()) {
                    Some(Row::Part(..)) => PART,
                    _ => SECTION,
                }
            });
        let inside = rune::col()
            .w_full()
            .max_w(WIDE)
            .px(edge)
            .py(20.0)
            .gap(20.0)
            .children(self.chart(app, id))
            .children(self.bar(app, free))
            .child(list);
        rune::col()
            .key(LIST)
            .role("listbox")
            .label("What can go")
            .focusable(true)
            .no_focus_ring()
            .items_center()
            .scroll(ScrollSpec::default())
            .child(inside)
    }

    /// The disk as a bar, with the part that would be free in another shade.
    fn bar(&self, app: &App, free: &FreeUp) -> Option<El> {
        let (total, room) = self.space.disk()?;
        let used = total.saturating_sub(room);
        let chosen = free.chosen().min(used);
        let after = used - chosen;
        let look = &app.look;
        let c = &look.colors;
        #[expect(
            clippy::cast_precision_loss,
            reason = "it is drawn a few hundred points wide"
        )]
        let share = |bytes: u64| bytes as f32 / total.max(1) as f32;
        let words = if chosen > 0 {
            format!(
                "{} used → {} of {}",
                say::size(used),
                say::size(after),
                say::size(total)
            )
        } else {
            format!("{} used of {}", say::size(used), say::size(total))
        };
        let freed = (chosen > 0).then(|| {
            rune::el()
                .h_full()
                .min_w(3.0)
                .w_frac(share(chosen))
                .fill(c.accent.mix(c.sheet, 0.6))
        });
        let bar = rune::row()
            .w_full()
            .h(8.0)
            .gap(2.0)
            .clip_rounded(4.0)
            .fill(c.field)
            .child(rune::el().h_full().w_frac(share(after)).fill(c.accent))
            .children(freed);
        Some(
            rune::col()
                .w_full()
                .gap(8.0)
                .child(
                    rune::row()
                        .w_full()
                        .gap(12.0)
                        .child(line("This disk", style::LABEL, c.ink))
                        .child(rune::spacer())
                        .child(live_text(words, style::META, c.quiet)),
                )
                .child(bar),
        )
    }

    pub(super) fn free_foot(&self, app: &App, id: Id) -> Vec<El> {
        let look = &app.look;
        let Some(free) = &self.free else {
            return vec![status(look, "")];
        };
        let busy = (free.is_looking() || self.freeing.is_some())
            .then(|| spinner(look, 14.0, look.colors.quiet));
        let chosen = free.chosen();
        let label = if chosen > 0 {
            format!("Free {}", say::size(chosen))
        } else {
            "Free".into()
        };
        let go = Button::new(look, format!("{id}/space-free"), label)
            .kind(Kind::Main)
            .off(!free.is_ready())
            .on_press(on(id, |page, _, tx| page.ask(tx.clock())))
            .el();
        busy.into_iter()
            .chain([status(look, free.status()), go])
            .collect()
    }

    fn open(&mut self, row: Row, open: bool) -> News {
        if let Some(free) = &mut self.free {
            free.open(row, open);
        }
        News::Some
    }

    fn choose(&mut self, at: usize) -> News {
        self.ask = None;
        if let Some(free) = &mut self.free {
            free.select(at);
            if let Some(row) = free.rows().get(at).copied() {
                free.toggle(row);
            }
        }
        News::Some
    }

    /// Return and a press on a row: a section opens or closes, a part is chosen or not, and the
    /// last row looks for copies.
    fn press(&mut self, app: &mut App, at: usize) -> News {
        let Some(free) = &mut self.free else {
            return News::None;
        };
        free.select(at);
        match free.rows().get(at).copied() {
            Some(row @ Row::Section(section)) => {
                let open = free.sections().get(section).is_some_and(|it| it.open);
                self.open(row, !open)
            }
            Some(Row::Part(..)) => self.choose(at),
            Some(Row::Copies) => {
                let home = &app.engines.around.folders.home;
                let folder = reach(free.root(), home).to_path_buf();
                duplicates::open(app, folder);
                News::Some
            }
            None => News::None,
        }
    }

    pub(super) fn key_free(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        let Some(free) = &mut self.free else {
            return News::None;
        };
        let rows = free.rows();
        let mut at = free.cursor();
        if step(&mut at, rows.len(), event, true) {
            free.select(at);
            rows::reveal(tx, LIST, at);
            return News::Some;
        }
        let row = rows.get(at).copied();
        if rows::is_space(event, tx) {
            return self.choose(at);
        }
        if rows::is_return(event, tx) {
            return match &self.ask {
                Some(ask) if ask.is_unread(tx) => News::Some,
                Some(_) => self.go(app),
                None => self.press(app, at),
            };
        }
        match (&event.key, row) {
            (Key::Right, Some(row)) => self.open(row, true),
            (Key::Left, Some(row)) => self.open(row, false),
            // Pressed again it is a yes, as for Return.
            (Key::Delete, _) => match &self.ask {
                Some(ask) if ask.is_unread(tx) => News::Some,
                Some(_) => self.go(app),
                None => self.ask(tx.clock()),
            },
            _ => News::None,
        }
    }
}

fn one(app: &App, id: Id, at: usize) -> El {
    let free = app
        .page_ref::<SpaceUsed>(id)
        .and_then(|page| page.free.as_ref());
    let Some(free) = free else {
        return rune::el();
    };
    let here = at == free.cursor();
    let Inks {
        name: ink,
        more: faint,
        ..
    } = app.look.colors.inks(here);
    let line = Drawn {
        look: &app.look,
        id,
        at,
        here,
        ink,
        faint,
    };
    let drawn = match free.rows().get(at) {
        Some(Row::Section(section)) => free.sections().get(*section).map(|it| line.section(it)),
        Some(Row::Part(section, part)) => {
            let section = free.sections().get(*section);
            section
                .and_then(|section| section.parts.get(*part))
                .map(|part| line.part(part))
        }
        Some(Row::Copies) => {
            let home = &app.engines.around.folders.home;
            let place = app.place_words(reach(free.root(), home), "your home folder");
            Some(line.copies(&place))
        }
        None => None,
    };
    drawn.unwrap_or_else(rune::el)
}

/// A line of the list while it is drawn.
struct Drawn<'a> {
    look: &'a Look,
    id: Id,
    at: usize,
    here: bool,
    ink: Color,
    faint: Color,
}

impl Drawn<'_> {
    fn row(&self, high: f32) -> El {
        let at = self.at;
        row(self.look, high, self.here)
            .on_press(on(self.id, move |page, app, _| page.press(app, at)))
    }

    /// The box that says whether it goes.
    fn check(&self, label: &str, on_it: bool, some: bool) -> El {
        let at = self.at;
        rune::row()
            .key("box")
            .size(24.0, PART)
            .items_center()
            .role("checkbox")
            .label(format!("Delete {label}"))
            .checked(on_it)
            .focusable(true)
            .tab_index(-1)
            .no_focus_ring()
            .on_press(on(self.id, move |page, _, _| page.choose(at)))
            .child(check(self.look, on_it, some))
    }

    /// What it is over what is to be known of it.
    fn words(&self, title: &str, about: String) -> El {
        rune::col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(1.0)
            .child(line(title.to_owned(), style::LABEL, self.ink).truncate())
            .child(line(about, style::META, self.faint).truncate())
    }

    fn section(&self, section: &Section) -> El {
        let title = section.group.title();
        let chosen = section.parts.iter().filter(|part| part.chosen).count();
        let all = chosen == section.parts.len();
        let arrow = if section.open {
            &icons::CHEVRON_DOWN
        } else {
            &icons::CHEVRON_RIGHT
        };
        let many = section.parts.len() > 1;
        let arrow = rune::icon(arrow, 14.0)
            .color(self.faint)
            .opacity(if many { 1.0 } else { 0.0 });
        self.row(SECTION)
            .expanded(section.open)
            .child(self.check(title, all, chosen > 0 && !all))
            .child(self.words(title, section.text()))
            .child(line(say::size(section.size()), style::META, self.ink))
            .child(arrow)
    }

    fn part(&self, part: &Part) -> El {
        let size = match part.size {
            Some(size) => line(say::size(size), style::META, self.ink),
            None => spinner(self.look, 12.0, self.faint),
        };
        let name = part.name();
        self.row(PART)
            .pl(40.0)
            .child(self.check(&name, part.chosen, false))
            .child(
                line(name, style::TEXT, self.ink)
                    .truncate_middle()
                    .shrink()
                    .min_w(0.0),
            )
            .child(
                line(part.note(), style::META, self.faint)
                    .truncate()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            )
            .child(size)
            .child(rune::el().w(14.0))
    }

    fn copies(&self, place: &str) -> El {
        let icon = rune::icon(&icons::COPY, 16.0).color(self.faint);
        let about = format!("Copies with the same contents in {place}. You pick which go.");
        self.row(SECTION)
            .child(rune::row().w(24.0).child(icon))
            .child(self.words("Duplicate files", about))
            .child(line("Find…", style::META, self.ink))
            .child(rune::icon(&icons::ARROW_RIGHT, 14.0).color(self.faint))
    }
}
