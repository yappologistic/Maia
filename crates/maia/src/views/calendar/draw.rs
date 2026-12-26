//! How the calendar is drawn.

use maia_base::{say, time};
use maia_media::calendar::{Date, Month};
use maia_ui::{Button, IconButton, Look, hairline, icons, line, spinner, style};
use rune::{Align, Color, El, Transition, Tx};

use super::{Days, STRIP, on};
use crate::app::App;
use crate::dialog::News;
use crate::panels::Id;

const HEADER: f32 = 52.0;
/// The line with the names of the days, and the room below the days.
const NAMES: f32 = 24.0;
const EDGE: f32 = 16.0;
/// Between days.
const APART: f32 = 6.0;
/// In less than this a month has half of either.
const SLIM: f32 = 300.0;
/// The least a day can be high before the month scrolls.
const LEAST: f32 = 30.0;
/// A panel lower than this has no strip.
const LOW: f32 = 380.0;
const WEEK: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

impl Days {
    pub(super) fn draw(&self, app: &App, id: Id, room: [f32; 2]) -> El {
        let look = &app.look;
        let page = rune::col()
            .key(format!("{id}/calendar"))
            .size(room[0], room[1])
            .child(self.header(app, id, room[0]))
            .child(hairline(look));
        let Some(month) = self.calendar.month() else {
            let ring = spinner(look, 20.0, look.colors.faint);
            return page.child(rune::col().grow(1.0).w_full().center().child(ring));
        };
        let strip = room[1] >= LOW;
        let below = if strip { STRIP + 25.0 } else { 0.0 };
        let high = (room[1] - HEADER - 1.0 - below).max(0.0);
        page.child(self.month(app, id, month, [room[0], high]))
            .children(strip.then(|| hairline(look)))
            .children(strip.then(|| self.strip(app, id, room[0])))
    }

    fn header(&self, app: &App, id: Id, wide: f32) -> El {
        let look = &app.look;
        let c = &look.colors;
        let turn = |key: &str, icon, words, by: i64, keys: &str| {
            IconButton::new(look, format!("{id}/{key}"), icon, words)
                .keys(vec![keys.into()])
                .on_press(on(id, move |page, _, _| {
                    page.calendar.turn(by);
                    News::Some
                }))
                .el()
        };
        let title = self.calendar.month().map(|month| month.to_string());
        let count = self.calendar.in_month();
        let mut said = say::count(count, "picture", "pictures");
        if self.calendar.is_reading() {
            said.push_str(", reading dates…");
        }
        let picked = self.picked.len();
        let many = say::count(picked, "Picture", "Pictures");
        let view = (picked > 0 && wide >= 480.0).then(|| {
            Button::new(look, format!("{id}/calendar-view"), format!("View {many}"))
                .on_press(on(id, |page, app, tx| Self::view(app, page.first(), tx)))
                .el()
        });
        let close = IconButton::new(look, format!("{id}/calendar-close"), &icons::X, "Close")
            .keys(vec!["Esc".into()])
            .on_press(on(id, |_, _, _| News::Close))
            .el();
        rune::row()
            .w_full()
            .h(HEADER)
            .px(10.0)
            .gap(4.0)
            .items_center()
            .child(turn(
                "month-back",
                &icons::CHEVRON_LEFT,
                "Previous Month",
                -1,
                "PageUp",
            ))
            .child(turn(
                "month-on",
                &icons::CHEVRON_RIGHT,
                "Next Month",
                1,
                "PageDown",
            ))
            .child(
                line(title.unwrap_or_default(), style::TITLE, c.ink)
                    .role("heading")
                    .ml(4.0),
            )
            .children((wide >= 380.0).then(|| {
                line(said, style::META, c.quiet)
                    .ml(8.0)
                    .mt(3.0)
                    .truncate()
                    .shrink()
                    .min_w(0.0)
            }))
            .child(rune::el().grow(1.0))
            .children(view)
            .child(close)
    }

    /// The days of `month`, Monday first.
    fn month(&self, app: &App, id: Id, month: Month, room: [f32; 2]) -> El {
        let c = &app.look.colors;
        let first = month.first();
        let lead = i64::from(first.weekday());
        let days = i64::from(month.days());
        let weeks = (lead + days).div_euclid(7) + i64::from((lead + days) % 7 != 0);
        // Where there is little room, the days need it more than what is between them.
        let (edge, apart) = if room[0] < SLIM {
            (EDGE * 0.5, APART * 0.5)
        } else {
            (EDGE, APART)
        };
        let wide = ((room[0] - edge * 2.0 - apart * 6.0) / 7.0).max(1.0);
        let space = room[1] - NAMES - edge - 4.0 - apart * (weeks as f32 - 1.0);
        let high = (space / weeks as f32).max(LEAST);
        let names = rune::row()
            .h(NAMES)
            .gap(apart)
            .items_center()
            .a11y_hidden()
            .children(WEEK.map(|name| {
                let name = if wide < 34.0 {
                    name.get(..1).unwrap_or(name)
                } else {
                    name
                };
                line(name, style::SMALL, c.quiet)
                    .align(Align::Center)
                    .w(wide)
            }));
        let week = |week: i64| {
            let cells = (0..7).map(|at| {
                let day = week * 7 + at - lead;
                if (0..days).contains(&day) {
                    self.day(app, id, first.moved(day), [wide, high])
                } else {
                    rune::el().size(wide, high)
                }
            });
            rune::row().gap(apart).children(cells)
        };
        let body = rune::col()
            .key("month")
            .w_full()
            .px(edge)
            .pt(4.0)
            .pb(edge)
            .child(names)
            .child(
                rune::col()
                    .gap(apart)
                    .role("grid")
                    .label(month.to_string())
                    .children((0..weeks).map(week)),
            );
        rune::col()
            .key("days")
            .size(room[0], room[1])
            .on_layout(move |app: &mut App, _| {
                app.in_page::<Self>(id, |page, _| {
                    page.cell = wide.max(high);
                    News::None
                });
            })
            .scroll(rune::ScrollSpec::default())
            .child(body)
    }

    fn day(&self, app: &App, id: Id, date: Date, [wide, high]: [f32; 2]) -> El {
        let look = &app.look;
        let c = &look.colors;
        let (_, _, number) = date.parts();
        let shots = self.calendar.on(date);
        let shot = shots.first().map(|place| *place as usize);
        let shot = shot.and_then(|place| self.calendar.shots().get(place));
        let picked = self.calendar.is_picked(date);
        let is_here = self.calendar.has_moved() && self.calendar.cursor() == Some(date);
        let today = date.day() == time::local_day(time::now());
        let corner = look.corner(style::CONTROL);
        let label = format!(
            "{number} {}, {}",
            date.month(),
            say::count(shots.len(), "picture", "pictures")
        );
        let cell = rune::el()
            .key(format!("day/{}", date.day()))
            .size(wide, high)
            .radius(corner)
            .label(label)
            .transition(Transition::none());
        let Some(shot) = shot else {
            let ink = if today { c.accent_text } else { c.faint };
            return cell.role("gridcell").fill(c.stripe).child(
                line(number.to_string(), style::SMALL, ink).pin(Some(8.0), Some(6.0), None, None),
            );
        };
        let cover = app.cover(&shot.path, shot.modified, [wide, high], corner);
        // On a picture, whatever its colours are, words stand on a dark plate.
        let plate = |words: String| {
            rune::row()
                .h(18.0)
                .px(if wide < 40.0 { 2.0 } else { 6.0 })
                .items_center()
                .radius(look.corner(style::TINY))
                .fill(Color::BLACK.alpha(0.55))
                .child(line(words, style::SMALL, Color::WHITE))
        };
        let ground = if cover.is_some() { c.stripe } else { c.press };
        let many = (shots.len() > 1 && wide >= 60.0)
            .then(|| plate(say::number(shots.len() as u64)).pin(None, Some(5.0), Some(5.0), None));
        let mark = (picked || is_here).then(|| {
            // A line of the sheet's colour keeps the frame apart from the picture.
            rune::el()
                .pin(Some(-3.0), Some(-3.0), Some(-3.0), Some(-3.0))
                .radius(corner + 3.0)
                .border(2.0, if picked { c.accent } else { c.cursor })
                .inert()
        });
        cell.role("button")
            .a11y_selected(picked)
            .fill(ground)
            .focusable(true)
            .tab_index(-1)
            .no_focus_ring()
            .cursor(rune::Cursor::Pointer)
            .children(cover)
            .child(plate(number.to_string()).pin(Some(5.0), Some(5.0), None, None))
            .children(many)
            .children(mark)
            .on_press(move |app: &mut App, tx: &mut Tx| {
                let run = tx.mods().shift;
                on(id, move |page, app, _| page.pick(app, date, run))(app, tx);
            })
            .on_double_press(on(id, |page, app, tx| Self::view(app, page.first(), tx)))
    }

    /// The pictures of the days that are picked.
    fn strip(&self, app: &App, id: Id, wide: f32) -> El {
        let look = &app.look;
        let row = rune::row().w_full().h(STRIP + 24.0).items_center();
        if self.picked.is_empty() {
            let words = "Click a day to choose its pictures, with Shift all days up to it.";
            return row
                .px(EDGE)
                .justify_center()
                .child(line(words, style::META, look.colors.quiet).truncate());
        }
        let count = self.picked.len();
        let step = STRIP + APART;
        let pictures = rune::row()
            .key("pictures")
            .h(STRIP)
            .virtual_cols(
                count,
                step,
                |_: &App, at| format!("p{at}").into(),
                move |app: &App, at| {
                    app.page_ref::<Self>(id)
                        .and_then(|page| page.picture(app, id, at))
                        .unwrap_or_else(|| rune::el().size(step, STRIP))
                },
            )
            .virtual_rows_version((self.picks, app.learned))
            .virtual_row_heights(move |_: &App, _| step)
            .on_visible_rows(move |app: &mut App, seen| {
                app.in_page::<Self>(id, |page, app| {
                    page.strip = seen;
                    page.ask(app);
                    News::None
                });
                false
            });
        row.child(
            rune::row()
                .key("strip")
                .size(wide, STRIP + 24.0)
                .items_center()
                .px(EDGE)
                .scroll_x()
                .child(pictures),
        )
    }

    fn picture(&self, app: &App, id: Id, at: usize) -> Option<El> {
        let look: &Look = &app.look;
        let shot = self.shot(at)?;
        let corner = look.corner(style::TINY);
        let name = shot.path.file_name().unwrap_or_default().to_string_lossy();
        let cover = app.cover(&shot.path, shot.modified, [STRIP, STRIP], corner);
        let picture = rune::el()
            .key("picture")
            .size(STRIP, STRIP)
            .radius(corner)
            .fill(look.colors.press)
            .role("button")
            .label(name.clone())
            .help(name)
            .cursor(rune::Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 1.0, look.colors.accent)
            .press_on_return()
            .children(cover)
            .on_press(on(id, move |page, app, tx| {
                let path = page.shot(at).map(|shot| shot.path.to_path_buf());
                Self::view(app, path, tx)
            }));
        Some(rune::row().size(STRIP + APART, STRIP).child(picture))
    }
}
