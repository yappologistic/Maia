//! The bars at the edges of a list that show how far it is and move it.

use maia_ui::Look;
use rune::El;
use rune_kit::{ScrollBar, ScrollBarStyle};

/// The shortest a bar gets: long enough to take hold of among a hundred thousand rows.
const LEAST: f32 = 40.0;

/// Which ways a list moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ways {
    Down,
    Along,
    Both,
}

/// `list`, a viewport, with its bars. They show while it moves and while the pointer is at its
/// edge, or always where the desktop says so. They begin `under` the toolbar that lies over so much
/// of the list.
pub fn with_bars(look: &Look, list: El, ways: Ways, under: f32) -> El {
    let c = &look.colors;
    let style = ScrollBarStyle::neutral(c.dark)
        .thumb(c.faint.alpha(0.6))
        .thumb_hover(c.quiet)
        .min_thumb(LEAST);
    let style = match look.scroll_bar() {
        Some([rest, held]) => style.width(rest).hover_width(held).thumb(c.faint),
        None => style,
    };
    let style = if under > 0.0 {
        style.track_offset(under, 0.0)
    } else {
        style
    };
    match ways {
        Ways::Down => list.scroll_bar_styled(style),
        Ways::Along => list.scroll_bar_styled(style.horizontal()),
        Ways::Both => list.scroll_bars_xy_styled(style, style.horizontal()),
    }
}
