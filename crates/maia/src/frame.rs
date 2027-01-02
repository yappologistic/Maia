//! Where the parts of the window lie, worked out from its size. Drawing, dragging and keys all
//! read it from here.

use maia_ui::style;

use crate::panels::{Id, Tree};
use crate::terminal;

/// A rectangle: left, top, width and height, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    /// The left edge.
    pub x: f32,
    /// The upper edge.
    pub y: f32,
    /// How wide it is.
    pub w: f32,
    /// How high it is.
    pub h: f32,
}

/// The line between two parts of the window, which can be dragged.
#[derive(Clone, Debug, PartialEq)]
pub struct Divider {
    /// The way to its split; see [`Tree::at`].
    pub way: Vec<bool>,
    /// What there is of it to take hold of.
    pub rect: Rect,
    /// Whether it lies between an upper and a lower part.
    pub stacked: bool,
    /// How far apart the two are. The line is in the middle of `rect`, which may be wider.
    pub gap: f32,
    /// Where the split begins, and how long it is, along the way the line moves.
    pub span: [f32; 2],
}

/// The parts of the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    /// The bar at the top.
    pub bar: Rect,
    /// The sidebar, when it is open.
    pub side: Option<Rect>,
    /// The tabs of each panel: those of the ones at the top are in the bar. In the style of macOS
    /// they are within the panel, below its toolbar, and only where it has several.
    pub strips: Vec<(Id, Rect)>,
    /// The room that all panels share.
    pub files: Rect,
    /// The panels, each with its inspector.
    pub panels: Vec<(Id, Rect)>,
    /// The lines between panels.
    pub dividers: Vec<Divider>,
    /// The terminal under the panels, when it is open.
    pub terminal: Option<Rect>,
    /// What there is over it to change its height by.
    pub edge: Option<Rect>,
}

/// Room for the tabs of a panel that is not at the top.
const STRIP: f32 = 36.0;

/// The least a terminal leaves to the files.
const FILES: f32 = 150.0;

/// The measures of the frame in the style of macOS, as Finder of macOS 26 has them.
pub mod mac {
    /// The toolbar of a panel, which is at its top and within it.
    pub const BAR: f32 = 52.0;
    /// The tabs below that, with the room after them.
    pub const TABS: f32 = 36.0;
    /// Between the sidebar and the edges of the window.
    pub const INSET: f32 = 8.0;
    /// The line between two parts, and what there is of it to take hold of.
    pub const LINE: f32 = 1.0;
    pub const GRIP: f32 = 5.0;
}

/// How two parts beside each other are kept apart.
#[derive(Clone, Copy, Debug)]
struct Cut {
    gap: f32,
    grip: f32,
}

impl Frame {
    /// A window of `size` whose sidebar is `side` wide, with panels as `tree` says and under them
    /// a terminal that is `under` high.
    pub fn new(size: (f32, f32), side: Option<f32>, under: Option<f32>, tree: &Tree) -> Self {
        let (wide, high) = size;
        let below = (high - style::BAR - style::GAP).max(0.0);
        // A window drawn very narrow keeps room for one list.
        let side = side
            .map(|side| side.min((wide - 240.0).max(0.0)))
            .filter(|side| *side > 100.0);
        let left = side.unwrap_or(style::GAP);
        let mut frame = Self {
            bar: Rect {
                x: 0.0,
                y: 0.0,
                w: wide,
                h: style::BAR,
            },
            side: side.map(|w| Rect {
                x: 0.0,
                y: style::BAR,
                w,
                h: high - style::BAR,
            }),
            ..Self::default()
        };
        let mut area = Rect {
            x: left,
            y: style::BAR,
            w: (wide - left - style::GAP).max(0.0),
            h: below,
        };
        if let Some(under) = under {
            // The files keep a part of the window however high the terminal was made.
            let most = (below - style::GAP - FILES).min(below * 0.8);
            let h = under.min(most).max(terminal::LEAST).min(below).round();
            area.h = (below - h - style::GAP).max(0.0);
            frame.terminal = Some(Rect {
                y: style::BAR + below - h,
                h,
                ..area
            });
            frame.edge = Some(Rect {
                y: style::BAR + below - h - style::GAP,
                h: style::GAP,
                ..area
            });
        }
        frame.files = area;
        let cut = Cut {
            gap: style::GAP,
            grip: style::GAP,
        };
        let mut leaf = |frame: &mut Self, id: Id, area: Rect| {
            let is_top = area.y <= style::BAR;
            let high = if is_top {
                style::BAR
            } else {
                STRIP.min(area.h)
            };
            let y = if is_top { 0.0 } else { area.y };
            let top = if is_top { area.y } else { area.y + high };
            let h = area.y + area.h - top;
            frame.strips.push((id, Rect { y, h: high, ..area }));
            frame.panels.push((id, Rect { y: top, h, ..area }));
        };
        frame.lay(tree, area, cut, &mut Vec::new(), &mut leaf);
        frame
    }

    /// The same in the style of macOS: the sidebar floats in the window, and all else reaches to
    /// its edges. Each panel has its toolbar at its top, and below it its tabs where `has_tabs`
    /// says so.
    pub fn of_macos(
        size: (f32, f32),
        side: Option<f32>,
        under: Option<f32>,
        tree: &Tree,
        has_tabs: impl Fn(Id) -> bool,
    ) -> Self {
        let (wide, high) = size;
        let side = side
            .map(|side| side.min((wide - 240.0).max(0.0)))
            .filter(|side| *side > 100.0);
        let left = side.unwrap_or(0.0);
        let mut frame = Self {
            bar: Rect {
                x: 0.0,
                y: 0.0,
                w: wide,
                h: mac::BAR.min(high),
            },
            side: side.map(|side| Rect {
                x: mac::INSET,
                y: mac::INSET,
                w: side - mac::INSET,
                h: (high - 2.0 * mac::INSET).max(0.0),
            }),
            ..Self::default()
        };
        let mut area = Rect {
            x: left,
            y: 0.0,
            w: wide - left,
            h: high,
        };
        if let Some(under) = under {
            let below = (high - mac::BAR).max(0.0);
            let most = (below - mac::LINE - FILES).min(below * 0.8);
            let h = under.min(most).max(terminal::LEAST).min(below).round();
            area.h = (high - h - mac::LINE).max(0.0);
            frame.terminal = Some(Rect {
                y: high - h,
                h,
                ..area
            });
            frame.edge = Some(Rect {
                y: area.h + (mac::LINE - mac::GRIP) / 2.0,
                h: mac::GRIP,
                ..area
            });
        }
        frame.files = area;
        let cut = Cut {
            gap: mac::LINE,
            grip: mac::GRIP,
        };
        let mut leaf = |frame: &mut Self, id: Id, area: Rect| {
            let bar = mac::BAR.min(area.h);
            let strip = has_tabs(id).then(|| Rect {
                y: area.y + bar,
                h: mac::TABS.min(area.h - bar),
                ..area
            });
            frame.strips.extend(strip.map(|strip| (id, strip)));
            frame.panels.push((id, area));
        };
        frame.lay(tree, area, cut, &mut Vec::new(), &mut leaf);
        frame
    }

    /// The same with all of it `by` points further down.
    #[must_use]
    pub fn lowered(mut self, by: f32) -> Self {
        let strips = self.strips.iter_mut().map(|(_, rect)| rect);
        let panels = self.panels.iter_mut().map(|(_, rect)| rect);
        let lines = self.dividers.iter_mut().map(|line| &mut line.rect);
        let others = [&mut self.bar, &mut self.files].into_iter();
        let some = [&mut self.side, &mut self.terminal, &mut self.edge];
        let some = some.into_iter().flatten();
        for rect in strips.chain(panels).chain(lines).chain(others).chain(some) {
            rect.y += by;
        }
        for line in self.dividers.iter_mut().filter(|line| line.stacked) {
            line.span[0] += by;
        }
        self
    }

    /// Lays the panels of `tree` out in `area`; `leaf` places one of them.
    fn lay(
        &mut self,
        tree: &Tree,
        area: Rect,
        cut: Cut,
        way: &mut Vec<bool>,
        leaf: &mut impl FnMut(&mut Self, Id, Rect),
    ) {
        let split = match tree {
            Tree::Leaf(id) => return leaf(self, *id, area),
            Tree::Split(split) => split,
        };
        let Cut { gap, grip } = cut;
        let long = if split.stacked { area.h } else { area.w };
        let start = if split.stacked { area.y } else { area.x };
        let one = ((long - gap).max(0.0) * split.ratio).round();
        let two = (long - gap - one).max(0.0);
        let part = |from: f32, long: f32| {
            if split.stacked {
                Rect {
                    y: from,
                    h: long,
                    ..area
                }
            } else {
                Rect {
                    x: from,
                    w: long,
                    ..area
                }
            }
        };
        // What is taken hold of is wider than the line, and ends where the two parts do.
        let grip = grip.min(long);
        let held =
            (start + one + (gap - grip) / 2.0).clamp(start, (start + long - grip).max(start));
        self.dividers.push(Divider {
            way: way.clone(),
            rect: part(held, grip),
            stacked: split.stacked,
            gap,
            span: [start, long],
        });
        for (second, from, long) in [(false, start, one), (true, start + one + gap, two)] {
            way.push(second);
            self.lay(
                if second { &split.second } else { &split.first },
                part(from, long),
                cut,
                way,
                leaf,
            );
            way.pop();
        }
    }

    /// Where the panel `id` is.
    #[cfg(test)]
    fn panel(&self, id: Id) -> Option<Rect> {
        self.panels
            .iter()
            .find(|(known, _)| *known == id)
            .map(|(_, rect)| *rect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::Edge;

    /// 1 at the left, 2 at the right above 3.
    fn three() -> Tree {
        let mut tree = Tree::Leaf(1);
        tree.split(1, 2, Edge::Right);
        tree.split(2, 3, Edge::Bottom);
        tree
    }

    #[test]
    fn panels_fill_the_window_with_a_gap_between_them() {
        let frame = Frame::new((1000.0, 700.0), Some(200.0), None, &three());
        let [one, two, three] = [1, 2, 3].map(|id| frame.panel(id).unwrap());
        assert_eq!(one.x, 200.0);
        assert_eq!(two.x, one.x + one.w + style::GAP);
        assert_eq!(two.x + two.w, 1000.0 - style::GAP);
        assert_eq!(three.y, two.y + two.h + style::GAP + STRIP);
        assert_eq!(three.y + three.h, 700.0 - style::GAP);
        assert_eq!(one.h, two.h + three.h + style::GAP + STRIP);
        let tops: Vec<f32> = frame.strips.iter().map(|(_, rect)| rect.y).collect();
        assert_eq!(tops, [0.0, 0.0, three.y - STRIP], "tabs above their panels");
        assert_eq!(frame.dividers.len(), 2);
        assert_eq!(frame.dividers[1].way, [true]);
        assert!(frame.dividers[1].stacked);
    }

    /// The line between two parts that have no room is where they are: what is at the end less what
    /// it is wide need not be at the start, in numbers with a comma.
    #[test]
    fn parts_without_room_have_a_line_too() {
        let shares = [0.836, 0.388, 0.787_000_06, 0.353, 0.5];
        let mut tree = Tree::Leaf(0);
        let mut way = Vec::new();
        for (share, new) in shares.into_iter().zip(1..) {
            tree.split(new - 1, new, Edge::Right);
            tree.at(&way).unwrap().set_ratio(share);
            way.push(true);
        }
        let frame = Frame::new((1_205.103_3, 300.0), Some(187.119_95), None, &tree);
        let last = &frame.dividers[4].rect;
        assert!(last.x > 1_190.0 && last.w < style::GAP, "{last:?}");
    }

    /// What a window in the style of macOS is made of, of any size and in any order.
    #[test]
    fn in_the_style_of_macos_no_part_lies_on_another_or_leaves_the_window() {
        /// Numbers are rounded to whole points, and shares are not.
        const NEAR: f32 = 0.01;
        maia_testkit::cases(20_000, |dice| {
            let mut points = |least: usize, most: usize| (least + dice.below(most - least)) as f32;
            let size = (points(240, 3000), points(160, 2000));
            let (side, under) = (points(80, 700), points(20, 2200));
            // What macOS lays over the top of a window that fills the screen.
            let covered = points(0, 80);
            let side = (!dice.once_in(3)).then_some(side);
            let under = dice.once_in(2).then_some(under);
            let mut tree = Tree::Leaf(0);
            for new in 1..=dice.below(5) as Id {
                let beside = dice.below(new as usize) as Id;
                let edges = [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom];
                assert!(tree.split(beside, new, *dice.one_of(&edges)));
            }
            for way in [vec![], vec![false], vec![true], vec![true, true]] {
                let ratio = 0.15 + 0.7 * (dice.below(101) as f32 / 100.0);
                if let Some(split) = tree.at(&way) {
                    split.set_ratio(ratio);
                }
            }
            let tabbed = dice.any();
            let has_tabs = |id: Id| tabbed >> id & 1 == 1;
            let frame = Frame::of_macos(size, side, under, &tree, has_tabs).lowered(covered);

            let panels = frame.panels.iter().map(|(_, rect)| *rect);
            let parts: Vec<Rect> = panels.chain(frame.side).chain(frame.terminal).collect();
            let within = |inner: &Rect, outer: &Rect| {
                inner.w >= 0.0
                    && inner.h >= 0.0
                    && inner.x >= outer.x - NEAR
                    && inner.y >= outer.y - NEAR
                    && inner.x + inner.w <= outer.x + outer.w + NEAR
                    && inner.y + inner.h <= outer.y + outer.h + NEAR
            };
            let window = Rect {
                w: size.0,
                h: size.1,
                y: covered,
                ..Rect::default()
            };
            for (at, one) in parts.iter().enumerate() {
                assert!(within(one, &window), "{one:?} leaves {size:?}");
                for other in &parts[at + 1..] {
                    let across = (one.x + one.w).min(other.x + other.w) - one.x.max(other.x);
                    let down = (one.y + one.h).min(other.y + other.h) - one.y.max(other.y);
                    assert!(
                        across <= NEAR || down <= NEAR,
                        "{one:?} lies on {other:?} in {size:?}"
                    );
                }
            }
            assert_eq!(frame.panels.len(), tree.leaves().len());
            for (id, rect) in &frame.panels {
                let strip = frame.strips.iter().find(|(known, _)| known == id);
                assert_eq!(strip.is_some(), has_tabs(*id));
                let fits = strip.is_none_or(|(_, strip)| within(strip, rect));
                assert!(fits, "{strip:?} leaves {rect:?}");
            }
            for line in &frame.dividers {
                assert!(within(&line.rect, &window), "{line:?} leaves {size:?}");
            }
            // Nothing of the window is left over but the lines and what is around the sidebar.
            let area = |rect: Rect| f64::from(rect.w) * f64::from(rect.h);
            let filled: f64 = parts.iter().copied().map(area).sum();
            let lines = frame
                .dividers
                .iter()
                .map(|line| line.rect.w.max(line.rect.h));
            let lines = f64::from(lines.sum::<f32>()) + f64::from(size.0);
            let around = frame.side.map_or(0.0, |side| {
                let column = Rect {
                    w: side.w + mac::INSET,
                    ..window
                };
                area(column) - area(side)
            });
            let left_over = area(window) - filled - around;
            assert!(left_over <= lines + 1.0, "{left_over} points are empty");
        });
    }

    #[test]
    fn the_style_of_macos_has_the_measures_of_finder() {
        // The window of the pictures: 920 by 500, with a sidebar and tabs.
        let frame = Frame::of_macos((920.0, 500.0), Some(168.0), None, &Tree::Leaf(1), |_| true);
        let rect = |x, y, w, h| Rect { x, y, w, h };
        assert_eq!(frame.side, Some(rect(8.0, 8.0, 160.0, 484.0)));
        assert_eq!(frame.panel(1), Some(rect(168.0, 0.0, 752.0, 500.0)));
        assert_eq!(frame.strips, [(1, rect(168.0, 52.0, 752.0, 36.0))]);
    }

    #[test]
    fn a_window_too_narrow_for_a_sidebar_has_none() {
        let frame = Frame::new((300.0, 200.0), Some(220.0), None, &Tree::Leaf(1));
        assert_eq!(frame.side, None);
        assert_eq!(frame.panel(1).unwrap().x, style::GAP);
    }

    #[test]
    fn a_terminal_leaves_room_for_the_files() {
        let with = |high: f32, under: f32| {
            let frame = Frame::new((1000.0, high), None, Some(under), &Tree::Leaf(1));
            (frame.panel(1).unwrap(), frame.terminal.unwrap())
        };
        let (files, terminal) = with(700.0, 240.0);
        assert_eq!(terminal.h, 240.0);
        assert_eq!(files.y + files.h + style::GAP, terminal.y);
        assert_eq!(terminal.y + terminal.h, 700.0 - style::GAP);
        let (files, _) = with(700.0, 5000.0);
        assert!(files.h > 100.0, "{files:?}");
        let (_, terminal) = with(320.0, 10.0);
        assert_eq!(terminal.h, terminal::LEAST);
    }
}
