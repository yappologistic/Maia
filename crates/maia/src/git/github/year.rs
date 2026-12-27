//! The year in days, one column for each week.

use maia_base::say;
use maia_git::github::{Day, Profile};
use maia_ui::{Look, line, style};
use rune::{Color, El};

use crate::app::App;

const GAP: f32 = 3.0;
/// The sides a day may have. Where all weeks don't fit at the least, the last ones are shown.
const LEAST: f32 = 8.0;
const MOST: f32 = 12.0;

/// How strong the colour of each level is, over the ground of a day with nothing.
const STRONG: [f32; 5] = [0.0, 0.3, 0.52, 0.76, 1.0];

fn heat(look: &Look, level: u8) -> Color {
    let c = &look.colors;
    match STRONG.get(usize::from(level)).copied().unwrap_or(1.0) {
        0.0 => c.press,
        strong => c.sheet.mix(c.accent, strong),
    }
}

/// The months above the weeks: a name where the first day of one is in the week, unless the
/// one before it is too near.
fn months(weeks: &[&[Option<&Day>]], step: f32) -> Vec<(f32, &'static str)> {
    let mut found: Vec<(f32, &str)> = Vec::new();
    for (at, week) in weeks.iter().enumerate() {
        let name = week.iter().flatten().find_map(|day| day.begins());
        let x = at as f32 * step;
        if let Some(name) = name
            && found.last().is_none_or(|(last, _)| x - last > 28.0)
            && at + 2 < weeks.len()
        {
            found.push((x, name));
        }
    }
    found
}

/// What the colours mean.
fn scale(look: &Look) -> El {
    let quiet = look.colors.quiet;
    let days = (0..STRONG.len()).map(|level| {
        rune::el()
            .size(10.0, 10.0)
            .radius(2.0)
            .fill(heat(look, level as u8))
    });
    rune::row()
        .gap(GAP)
        .items_center()
        .a11y_hidden()
        .child(line("Less", style::SMALL, quiet).mr(3.0))
        .children(days)
        .child(line("More", style::SMALL, quiet).ml(3.0))
}

pub fn view(app: &App, profile: &Profile, width: f32) -> El {
    let look = &app.look;
    let c = &look.colors;
    let blank = std::iter::repeat_n(None, profile.first_weekday.min(6));
    let days: Vec<Option<&Day>> = blank.chain(profile.days.iter().map(Some)).collect();
    let weeks: Vec<&[Option<&Day>]> = days.chunks(7).collect();
    let side = ((width + GAP) / weeks.len().max(1) as f32 - GAP)
        .floor()
        .clamp(LEAST, MOST);
    let step = side + GAP;
    let fit = ((width + GAP) / step).floor() as usize;
    let weeks = weeks.get(weeks.len().saturating_sub(fit)..).unwrap_or(&[]);
    let names = months(weeks, step)
        .into_iter()
        .map(|(x, name)| line(name, style::SMALL, c.quiet).pin(Some(x), Some(0.0), None, None));
    let day = |day: Option<&Day>| {
        let cell = rune::el().size(side, side).radius(2.0);
        match day {
            Some(day) => cell.fill(heat(look, day.level)).help(day.label()),
            None => cell,
        }
    };
    let columns = weeks
        .iter()
        .map(|week| rune::col().gap(GAP).children(week.iter().copied().map(day)));
    let all = say::count(
        profile.contributions as usize,
        "contribution",
        "contributions",
    );
    let title = format!("{all} in the last year");
    let head = rune::row()
        .w_full()
        .h(28.0)
        .gap(12.0)
        .items_center()
        .child(
            line(title.clone(), style::SECTION, c.ink)
                .grow(1.0)
                .min_w(0.0),
        )
        .children((width > 360.0).then(|| scale(look)));
    let names = rune::el()
        .w_full()
        .h(16.0)
        .mt(4.0)
        .a11y_hidden()
        .children(names);
    let days = rune::row()
        .gap(GAP)
        .role("img")
        .label(title)
        .children(columns);
    rune::col()
        .w(width)
        .pt(8.0)
        .pb(8.0)
        .child(head)
        .child(names)
        .child(days)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_are_named_where_they_begin_and_never_on_each_other() {
        let day = |date: &str| Day {
            date: date.into(),
            count: 0,
            level: 0,
        };
        let days = [
            day("2026-01-01"),
            day("2026-01-08"),
            day("2026-02-01"),
            day("2026-05-01"),
            day("2026-05-08"),
            day("2026-05-15"),
        ];
        let cells: Vec<Option<&Day>> = days.iter().map(Some).collect();
        let weeks: Vec<&[Option<&Day>]> = cells.chunks(1).collect();
        let named = months(&weeks, 13.0);
        // February would lie over January, and May begins where there is room for it.
        assert_eq!(named, [(0.0, "Jan"), (39.0, "May")]);
    }
}
