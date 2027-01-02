//! Parts of something one under the other, to go to one of them.

use rune::{El, FocusGroupAxis, Icon, ScrollSpec};

use crate::look::Look;
use crate::mac;
use crate::motion::Went;
use crate::show::line;
use crate::style;

/// How wide a rail is with names and with signs only.
pub const RAIL: [f32; 2] = [168.0, 48.0];

/// What is between two parts.
const GAP: f32 = 2.0;

/// How high a part is, but for macOS.
fn high(look: &Look) -> f32 {
    if look.is_windows() {
        look.seen(36.0)
    } else {
        30.0
    }
}

/// How far below the first part of a rail the one at the place `at` is.
pub fn in_rail(look: &Look, at: usize) -> f32 {
    at as f32 * (high(look) + GAP)
}

/// One part in a rail.
pub struct Part {
    /// Its key.
    pub key: String,
    /// Its sign.
    pub icon: &'static Icon,
    /// What it is called.
    pub name: String,
    /// What stands behind the name: how much is in it.
    pub end: String,
    /// Whether it is the one that is shown.
    pub on: bool,
    /// Whether there is nothing in it now.
    pub faint: bool,
}

impl Part {
    /// The element; `wide` with its name. `went` knows which part is chosen and which was.
    pub fn el(self, look: &Look, went: &Went, wide: bool) -> El {
        let c = &look.colors;
        if look.is_mac() {
            return self.mac_el(look, wide);
        }
        let ink = match (self.on, self.faint) {
            (true, _) => c.ink,
            (false, true) => c.faint,
            (false, false) if look.is_windows() => c.ink,
            (false, false) => c.quiet,
        };
        let sign = rune::icon(self.icon, 15.0).color(if self.on { c.accent_text } else { ink });
        let high = high(look);
        let mark = look.bar_at(went, &self.key, high);
        let row = rune::row()
            .key(self.key)
            .w_full()
            .h(high)
            .px(if look.is_windows() { 10.0 } else { 8.0 })
            .gap(9.0)
            .items_center()
            .role("tab")
            .a11y_selected(self.on)
            .focus_selected(self.on)
            .radius(look.corner(style::CONTROL));
        let row = look
            .answers(row, self.on.then_some(look.chosen()))
            .children(mark)
            .child(sign);
        if !wide {
            return look.told(row.justify_center(), &self.name, &[]);
        }
        let name = if self.on { look.label() } else { style::TEXT };
        row.label(self.name.clone())
            .child(line(self.name, name, ink).grow(1.0).min_w(0.0))
            .child(line(self.end, style::SMALL, c.quiet).a11y_hidden())
    }
}

impl Part {
    /// The same as a row of a sidebar of macOS.
    fn mac_el(self, look: &Look, wide: bool) -> El {
        let there = look.resting();
        let (on, c) = (self.on, &there.colors);
        let ink = match (on, self.faint) {
            (true, _) => c.on_selected,
            (false, true) => c.faint,
            (false, false) => c.ink,
        };
        let sign = rune::icon(self.icon, 15.0).color(ink);
        let sign = rune::row().size(16.0, 16.0).center().child(sign);
        let row = rune::row()
            .key(self.key)
            .w_full()
            .h(mac::SIDE)
            .gap(9.0)
            .items_center()
            .role("tab")
            .a11y_selected(on)
            .focus_selected(on)
            .radius(look.within(mac::SELECTION, 0.0));
        let row = look.takes_keys(if on { row.fill(c.selected) } else { row });
        if !wide {
            return look.told(row.justify_center().child(sign), &self.name, &[]);
        }
        row.pl(11.0)
            .pr(10.0)
            .label(self.name.clone())
            .child(sign)
            .child(line(self.name, look.label(), ink).grow(1.0).min_w(0.0))
            .child(line(self.end, look.caption(), if on { ink } else { c.quiet }).a11y_hidden())
    }
}

/// The rail that `parts` are in, `wide` points wide. Tab goes to the one that is shown and then past the rail; the
/// arrows go from part to part.
pub fn rail(look: &Look, key: &str, label: &str, wide: f32, parts: Vec<El>) -> El {
    let parts = rune::col()
        .key(key.to_owned())
        .w(wide)
        .h_full()
        .padding(if look.is_mac() { mac::AROUND } else { 8.0 })
        .gap(if look.is_mac() { 0.0 } else { GAP })
        .role("tablist")
        .label(label)
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Vertical)
        .scroll(ScrollSpec::default())
        .children(parts);
    // In the manner of Windows the parts stand on the same ground as what they are of.
    // So they do in that of macOS, on glass.
    let edge = (!look.is_windows() && !look.is_mac())
        .then(|| rune::el().w(1.0).h_full().fill(look.colors.line));
    rune::row().h_full().child(parts).children(edge)
}
