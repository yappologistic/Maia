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
    pub vertical: bool,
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
    /// The tabs of each panel: those of the ones at the top are in the bar.
    pub strips: Vec<(Id, Rect)>,
    /// The room that all panels share.
    pub files: Rect,
    /// The panels, each with its inspector.
    pub panels: Vec<(Id, Rect)>,
    /// The lines between panels.
    pub dividers: Vec<Divider>,
    /// The terminal under the panels, when it is open.
    pub terminal: Option<Rect>,
}

/// Room for the tabs of a panel that is not at the top.
const STRIP: f32 = 36.0;

/// The least a terminal leaves to the files.
const FILES: f32 = 150.0;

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
        }
        frame.files = area;
        frame.lay(tree, area, &mut Vec::new());
        frame
    }

    fn lay(&mut self, tree: &Tree, area: Rect, way: &mut Vec<bool>) {
        let split = match tree {
            Tree::Leaf(id) => {
                let is_top = area.y <= style::BAR;
                let high = if is_top {
                    style::BAR
                } else {
                    STRIP.min(area.h)
                };
                let y = if is_top { 0.0 } else { area.y };
                let top = if is_top { area.y } else { area.y + high };
                let h = area.y + area.h - top;
                self.strips.push((*id, Rect { y, h: high, ..area }));
                return self.panels.push((*id, Rect { y: top, h, ..area }));
            }
            Tree::Split(split) => split,
        };
        let long = if split.vertical { area.h } else { area.w };
        let start = if split.vertical { area.y } else { area.x };
        let one = ((long - style::GAP).max(0.0) * split.ratio).round();
        let two = (long - style::GAP - one).max(0.0);
        let part = |from: f32, long: f32| {
            if split.vertical {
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
        self.dividers.push(Divider {
            way: way.clone(),
            rect: part(start + one, style::GAP),
            vertical: split.vertical,
            span: [start, long],
        });
        for (second, from, long) in [(false, start, one), (true, start + one + style::GAP, two)] {
            way.push(second);
            self.lay(
                if second { &split.second } else { &split.first },
                part(from, long),
                way,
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
        assert!(frame.dividers[1].vertical);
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
