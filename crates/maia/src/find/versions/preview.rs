//! What is in a version: its text, its picture, or that it is neither.

use std::path::Path;

use maia_base::files::read_start;
use maia_media::picture;
use maia_ui::{icons, line, style};
use rune::{El, Pixels, ScrollSpec, SurfaceFit};

use crate::app::App;

/// Bytes of a text that are read, and lines that are shown: enough to know a version by.
const MOST: u64 = 256 << 10;
const LINES: usize = 2_000;
/// Pixels of the longer side of a picture.
const SIDE: u32 = 1_200;
const HIGH: f32 = 18.0;

/// What there is to see of a file.
pub(super) enum Preview {
    Text(Vec<String>),
    Picture(Pixels),
    Nothing,
}

impl Preview {
    /// Reads the file at `path`: for a worker.
    pub(super) fn of(path: &Path) -> Self {
        if maia_find::meaning::is_picture(path)
            && let Some(read) = picture::load(path, SIDE)
        {
            let [width, height] = read.pixels.size();
            let rgba = std::sync::Arc::clone(read.pixels.rgba());
            return Self::Picture(Pixels::from_shared(width, height, rgba));
        }
        let Some(bytes) = read_start(path, MOST).filter(|bytes| !bytes.contains(&0)) else {
            return Self::Nothing;
        };
        let text = String::from_utf8_lossy(&bytes);
        let lines = text.lines().take(LINES);
        Self::Text(lines.map(|line| line.replace('\t', "    ")).collect())
    }

    pub(super) fn view(&self, app: &App) -> El {
        let c = &app.look.colors;
        match self {
            Self::Text(lines) => {
                let count = lines.len();
                let rows = rune::col()
                    .key("versions/lines")
                    .w_full()
                    .growth(rune::GrowthSpec::default())
                    .virtual_rows(
                        count,
                        HIGH,
                        |_: &App, at| format!("versions/line/{at}").into(),
                        text_line,
                    );
                rune::col()
                    .key("versions/text")
                    .grow(1.0)
                    .shrink()
                    .min_h(0.0)
                    .w_full()
                    .px(18.0)
                    .py(12.0)
                    .scroll(ScrollSpec::default())
                    .child(rows)
            }
            Self::Picture(pixels) => rune::col().grow(1.0).w_full().padding(18.0).child(
                rune::el()
                    .grow(1.0)
                    .w_full()
                    .role("img")
                    .label("The picture as it was")
                    .pixels_fit(pixels, SurfaceFit::Fit),
            ),
            Self::Nothing => rune::col()
                .grow(1.0)
                .w_full()
                .center()
                .gap(8.0)
                .child(rune::icon(&icons::EYE_OFF, 20.0).color(c.faint))
                .child(line("There is no preview of it", style::TEXT, c.quiet)),
        }
    }
}

fn text_line(app: &App, at: usize) -> El {
    let earlier = app.dialog_ref::<super::Earlier>();
    let Some(Preview::Text(lines)) = earlier.and_then(|it| it.preview.as_ref()) else {
        return rune::el();
    };
    let text = lines.get(at).cloned().unwrap_or_default();
    line(text, style::CODE, app.look.colors.ink)
        .h(HIGH)
        .truncate()
}
