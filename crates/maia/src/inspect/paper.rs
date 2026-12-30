//! Rows of text that are all as high, as many as there are: only those in sight are built.

use std::rc::Rc;

use maia_config::Settings;
use maia_ui::style;
use rune::{
    El, Family, GrowthSpec, Key, KeyEvent, ScrollPos, ScrollSpec, TextStyle, Tx,
    VirtualDocumentEndpoint,
};

use crate::app::App;
use crate::keys;

/// Rows that are built together. The framework keeps something for every part it lists, which is
/// too much for each line of a log with millions of them.
const BLOCK: usize = 32;
/// How small and how large text can be made.
const SIZES: [f32; 2] = [6.0, 48.0];
/// A line in points for each point of its letters, before the spacing of the settings.
const HIGH: f32 = 1.15;

/// The letters of text in previews.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Letters {
    /// Their font.
    pub font: TextStyle,
    /// The height of a row.
    pub high: f32,
    /// The width of each.
    pub wide: f32,
}

/// The font of code that is set, or else the one Maia comes with.
pub fn code_family(settings: &Settings) -> Family {
    match settings.inspector_font.trim() {
        "" => Family::Mono,
        name => Family::try_intern(name).unwrap_or(Family::Mono),
    }
}

impl Letters {
    /// As the settings and the person want them.
    pub fn of(app: &App) -> Self {
        let settings = &app.settings;
        let step = app.inspect.options.step() as f32;
        let size = (settings.inspector_font_size + step).clamp(SIZES[0], SIZES[1]);
        let high = (size * HIGH * settings.preview_line_spacing).round();
        let font = TextStyle::new(size, style::CODE.weight)
            .lh(high)
            .family(code_family(settings));
        // Many at once, as one alone is rounded.
        let wide = rune::text::measure("0000000000000000", &[], font, None).0 / 16.0;
        Self {
            font,
            high,
            wide: wide.max(1.0),
        }
    }

    /// The font at a share of its size, for what stands beside the lines.
    pub fn smaller(&self, share: f32) -> TextStyle {
        TextStyle {
            size: self.font.size * share,
            ..self.font
        }
    }

    /// How many letters fit in `points`.
    pub fn columns(&self, points: f32) -> usize {
        (points / self.wide).max(1.0) as usize
    }
}

/// What is drawn on a paper.
pub struct Paper {
    /// The key of what scrolls.
    pub key: String,
    /// What it is, for a screen reader.
    pub label: &'static str,
    /// The room it has.
    pub size: [f32; 2],
    /// How many rows there are.
    pub rows: usize,
    /// The height of one.
    pub high: f32,
    /// The width of the widest.
    pub wide: f32,
    /// Room above the first row and below the last.
    pub pad: f32,
    /// Another number when the rows are others altogether.
    pub version: u64,
    /// What stands above the rows and stays there, and its height.
    pub head: Option<(El, f32)>,
    /// Whether it opens at the end, and stays there while more comes.
    pub at_end: bool,
}

impl Paper {
    /// The paper, with each row as `row` draws it. `moved` hears where it is scrolled to.
    pub fn el(
        self,
        row: impl Fn(&App, usize) -> El + 'static,
        moved: impl Fn(&mut App, ScrollPos) + 'static,
    ) -> El {
        let (rows, high) = (self.rows, self.high);
        let wide = self.wide.max(self.size[0]);
        let row = Rc::new(row);
        let long = move |block: usize| (rows - (block * BLOCK).min(rows)).min(BLOCK) as f32 * high;
        let block = move |app: &App, block: usize| {
            let first = block * BLOCK;
            let one = |place: usize| {
                rune::row()
                    .key(format!("r{place}"))
                    .size(wide, high)
                    .child(row(app, place))
            };
            rune::col()
                .size(wide, long(block))
                .children((first..(first + BLOCK).min(rows)).map(one))
        };
        let all = rune::col()
            .w(wide)
            .growth(GrowthSpec::default())
            .virtual_rows(
                rows.div_ceil(BLOCK),
                high * BLOCK as f32,
                |_: &App, block| block.to_string().into(),
                block,
            )
            .virtual_rows_version(self.version)
            .virtual_rows_append_only()
            .virtual_row_heights(move |_: &App, block| long(block))
            .virtual_overscan(0.5, 0.25);
        let head = self.head.map(|(head, high)| {
            let head = head.key("head").size(wide, high);
            head.sticky_top(0.0)
        });
        let spec = ScrollSpec {
            stick_bottom: self.at_end,
        };
        let sheet = rune::col()
            .key(self.key)
            .size(self.size[0], self.size[1])
            .py(self.pad)
            .label(self.label)
            .scroll(spec)
            .on_scroll_offset_state(move |app: &mut App, at, tx| {
                moved(app, at);
                // The rows move by themselves.
                tx.live_only();
            })
            .children(head)
            .child(all);
        if wide > self.size[0] {
            sheet.scroll_xy()
        } else {
            sheet
        }
    }
}

/// The row and the byte in its text where a selection on a paper ends.
pub fn end_of(end: &VirtualDocumentEndpoint) -> Option<(usize, usize)> {
    let row = end.child_path().split('/').find_map(|part| {
        let number = part.strip_prefix('r')?;
        number.parse::<usize>().ok()
    });
    Some((row?, end.byte_offset()))
}

/// The keys that move what scrolls under `key`, `line` points at a time.
pub fn scroll_key(event: &KeyEvent, key: &str, at: ScrollPos, line: f32, tx: &mut Tx) -> bool {
    if !keys::plain(event.mods) {
        return false;
    }
    match &event.key {
        Key::Up => tx.scroll_to_y(key, at.offset[1] - line),
        Key::Down => tx.scroll_to_y(key, at.offset[1] + line),
        Key::Left => tx.scroll_to_x(key, at.offset[0] - line * 2.0),
        Key::Right => tx.scroll_to_x(key, at.offset[0] + line * 2.0),
        Key::PageUp => tx.scroll_page(key, -1),
        Key::PageDown => tx.scroll_page(key, 1),
        Key::Home => tx.scroll_to_instant(key, 0.0, 0.0),
        Key::End => tx.scroll_to_bottom_instant(key),
        _ => return false,
    }
    true
}
