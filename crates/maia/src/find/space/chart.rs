//! How full the disk was on each of the last thirty days.

use maia_base::{say, time};
use maia_find::disks::{Bar, Chart, SPAN, change_text, chart, day_text};
use maia_ui::{Look, line, style};
use rune::{El, Tx};

use super::SpaceUsed;
use crate::app::App;
use crate::dialog::News;
use crate::panels::Id;

const HIGH: f32 = 72.0;
/// Bars in it.
const DAYS: usize = SPAN as usize;

impl SpaceUsed {
    /// The chart, once the record goes back far enough to say something.
    pub(super) fn chart(&self, app: &App, id: Id) -> Option<El> {
        let today = time::local_day(time::now());
        let chart = chart(self.free.as_ref()?.days(), today)?;
        let look = &app.look;
        let c = &look.colors;
        let pointed = self.day.and_then(|place| bar(&chart, place));
        let told = match pointed {
            Some(bar) => format!(
                "{}: {} used",
                day_text(bar.day.day),
                say::size(bar.day.used)
            ),
            None => chart.change.map(change_text).unwrap_or_default(),
        };
        let quiet = |words: String| line(words, style::META, c.quiet);
        let head = rune::row()
            .w_full()
            .gap(12.0)
            .child(line("Used, last 30 days", style::LABEL, c.ink))
            .child(rune::spacer())
            .child(quiet(told).role("status"));
        let bars = (0..DAYS).map(|place| self.day_bar(look, id, bar(&chart, place), place));
        let plot = rune::row()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h(HIGH)
            .gap(2.0)
            .items_end()
            .children(bars);
        let scale = rune::col()
            .h(HIGH)
            .justify_between()
            .child(quiet(say::size(chart.ceiling)))
            .child(quiet(say::size(chart.floor)));
        let ends = rune::row()
            .w_full()
            .child(quiet(day_text(chart.first)))
            .child(rune::spacer())
            .child(quiet("Today".into()));
        Some(
            rune::col()
                .w_full()
                .gap(8.0)
                .role("group")
                .label(format!(
                    "Room used on this disk, last 30 days. {}",
                    chart.change.map(change_text).unwrap_or_default()
                ))
                .child(head)
                .child(
                    rune::row()
                        .w_full()
                        .gap(12.0)
                        .items_start()
                        .child(
                            rune::col()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .gap(4.0)
                                .child(plot)
                                .child(rune::el().w_full().h(1.0).fill(c.line))
                                .child(ends),
                        )
                        .child(scale),
                ),
        )
    }

    /// The bar of the day at `place`, which tells of it while the pointer is there.
    fn day_bar(&self, look: &Look, id: Id, known: Option<&Bar>, place: usize) -> El {
        let c = &look.colors;
        let is_strong = self.day.unwrap_or(DAYS - 1) == place;
        let color = if is_strong {
            c.accent
        } else {
            c.accent.mix(c.sheet, 0.55)
        };
        let bar = known.map(|bar| {
            rune::el()
                .w_full()
                .max_w(18.0)
                .h((bar.height * HIGH).max(3.0))
                .corners([3.0, 3.0, 0.0, 0.0])
                .fill(color)
        });
        // The whole height of a day can be pointed at, not only its bar.
        rune::col()
            .key(format!("{id}/day/{place}"))
            .grow(1.0)
            .min_w(0.0)
            .h(HIGH)
            .items_center()
            .justify_end()
            .children(bar)
            .on_hover_change(move |app: &mut App, over, _: &mut Tx| {
                app.in_page::<Self>(id, |page, _| {
                    if over {
                        page.day = Some(place);
                    } else if page.day == Some(place) {
                        page.day = None;
                    }
                    News::Some
                });
            })
    }
}

fn bar(chart: &Chart, place: usize) -> Option<&Bar> {
    chart.bars.iter().find(|bar| bar.place == place)
}
