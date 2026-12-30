//! The sign of each kind of file, and its colour.

use maia_fs::kind::Kind;
use maia_fs::listing::Item;
use maia_theme::Colors;
use maia_ui::{FileSign, icons};
use rune::{Color, El, Icon, Shape};

macro_rules! signs {
    ($($name:ident = $icon:ident, $light:literal, $dark:literal;)*) => {
        $(static $name: FileSign = FileSign { icon: &icons::$icon, hue: [$light, $dark] };)*
    };
}

signs! {
    PICTURE = IMAGE, 0x1f8a55, 0x62c894;
    VIDEO = FILM, 0x8a4bd0, 0xb793f0;
    AUDIO = MUSIC, 0xc2417f, 0xf08db8;
    ARCHIVE = PACKAGE, 0x9a6b1e, 0xd8ab62;
    CODE = FILE_CODE, 0x2a72c8, 0x7db4f2;
    DOCUMENT = FILE_TEXT, 0x2f6bd8, 0x82aef8;
    TEXT = FILE_TEXT, 0x6d7280, 0xa3a9b6;
    SHEET = TABLE, 0x1c8450, 0x5fc48d;
    SLIDES = PRESENTATION, 0xc4581c, 0xf0986a;
    PDF = FILE_TEXT, 0xcb3a3a, 0xf28b8b;
    FONT = TYPE, 0x7a5cc8, 0xb09cf0;
    DISK = DISC, 0x5b6b7c, 0x9db0c4;
    BOOK = BOOK_OPEN, 0xa3562a, 0xe0a07a;
    PROGRAM = TERMINAL, 0x3f7d2a, 0x93cc7c;
    OTHER = FILE, 0x6d7280, 0xa3a9b6;
}

/// The colours of the places whose files are of all kinds.
const HOME: [u32; 2] = [0xb0561a, 0xf0a878];
const DESKTOP: [u32; 2] = [0x1a73a8, 0x74c0ee];
const DOWNLOADS: [u32; 2] = [0x127a72, 0x5ec8bc];
/// Those of what is of one kind are nearly those of its files, and a little stronger: they are seen
/// on what is behind the window too.
const DOCUMENTS: [u32; 2] = [0x2a66d2, 0x8fb8fa];
const VIDEOS: [u32; 2] = [0x8a4bd0, 0xc3a5f4];
const MUSIC: [u32; 2] = [0xb03470, 0xf49cc2];
const PICTURES: [u32; 2] = [0x1a7a4a, 0x62c894];

/// The sign of a file of this kind. Folders are drawn as folders instead.
pub fn of_kind(kind: Kind) -> &'static FileSign {
    match kind {
        Kind::Picture => &PICTURE,
        Kind::Video => &VIDEO,
        Kind::Audio => &AUDIO,
        Kind::Archive => &ARCHIVE,
        Kind::Code => &CODE,
        Kind::Document => &DOCUMENT,
        Kind::Text => &TEXT,
        Kind::Sheet => &SHEET,
        Kind::Slides => &SLIDES,
        Kind::Pdf => &PDF,
        Kind::Font => &FONT,
        Kind::Disk => &DISK,
        Kind::Book => &BOOK,
        Kind::Program => &PROGRAM,
        Kind::Folder | Kind::Other => &OTHER,
    }
}

/// The colours of a place everyone has, by its sign: on a light ground and on a dark one. They go
/// with those of the files that are kept there. None for what is no folder.
pub fn of_place(icon: &Icon) -> Option<[u32; 2]> {
    let hues = [
        (&icons::HOUSE, HOME),
        (&icons::APP_WINDOW, DESKTOP),
        (&icons::DOWNLOAD, DOWNLOADS),
        (&icons::FILE_TEXT, DOCUMENTS),
        (&icons::MUSIC, MUSIC),
        (&icons::IMAGE, PICTURES),
        (&icons::FILM, VIDEOS),
    ];
    let mut known = hues
        .into_iter()
        .filter(|(known, _)| known.name == icon.name);
    known.next().map(|(_, hue)| hue)
}

/// The Timeline beside icons in full colours.
const CLOCK: [u32; 2] = [0x1f68a6, 0x6cb8f0];
/// The square that the two signs below are written down in.
const SQUARE: f32 = 16.0;

/// The home folder, `size` points high, for a row of icons of the system: that has none for it, and
/// one of lines alone looks foreign beside full colours.
pub fn house(c: &Colors, size: f32) -> El {
    let walls = [
        [8.0, 1.2],
        [15.0, 7.4],
        [13.6, 8.6],
        [13.6, 14.6],
        [2.4, 14.6],
        [2.4, 8.6],
        [1.0, 7.4],
    ];
    let door = [[6.3, 14.6], [6.3, 9.4], [9.7, 9.4], [9.7, 14.6]];
    drawn(size, c.either(HOME), &walls, &[&door])
}

/// The Timeline in the same way.
pub fn clock(c: &Colors, size: f32) -> El {
    /// Corners of the circle.
    const STEPS: u8 = 48;
    let turns = (0..STEPS).map(|step| f32::from(step) / f32::from(STEPS) * std::f32::consts::TAU);
    let face: Vec<[f32; 2]> = turns
        .map(|turn| [8.0 + 6.8 * turn.cos(), 8.0 + 6.8 * turn.sin()])
        .collect();
    let long = [[7.35, 3.8], [8.65, 3.8], [8.65, 8.65], [7.35, 8.65]];
    let short = [[7.35, 7.35], [11.4, 7.35], [11.4, 8.65], [7.35, 8.65]];
    drawn(size, c.either(CLOCK), &face, &[&long, &short])
}

/// A sign of one outline in `color` with white `marks` on it.
fn drawn(size: f32, color: Color, outline: &[[f32; 2]], marks: &[&[[f32; 2]]]) -> El {
    let fitted = |points: &[[f32; 2]]| -> Vec<[f32; 2]> {
        let points = points.iter();
        points.map(|at| at.map(|far| far * size / SQUARE)).collect()
    };
    let shape = Shape::new().fill(fitted(outline), color);
    let shape = marks
        .iter()
        .fold(shape, |shape, mark| shape.fill(fitted(mark), Color::WHITE));
    rune::el().size(size, size).shape(shape).a11y_hidden()
}

/// The end of a file's name as a large sign has room for it.
pub fn word(item: &Item<'_>) -> Option<String> {
    let extension = std::str::from_utf8(item.extension()).ok()?;
    (1..=5)
        .contains(&extension.chars().count())
        .then(|| extension.to_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use maia_theme::{Behind, OF_WINDOWS, contrast};

    #[test]
    fn the_colours_of_places_can_be_seen_on_the_window_and_on_mica() {
        let places = [
            &icons::HOUSE,
            &icons::APP_WINDOW,
            &icons::DOWNLOAD,
            &icons::FILE_TEXT,
            &icons::MUSIC,
            &icons::IMAGE,
            &icons::FILM,
        ];
        for (id, ends) in [
            (OF_WINDOWS.0, [0xb0b0b0, 0xffffff]),
            (OF_WINDOWS.1, [0x000000, 0x505050]),
        ] {
            let c = maia_theme::by_id(id).over(Behind::Material, 0.0);
            let hues = places.map(|icon| (icon.name, of_place(icon).unwrap()));
            for (name, hue) in hues.into_iter().chain([("clock", CLOCK)]) {
                let color = c.either(hue);
                for behind in ends {
                    let ground = Color::srgb(behind).mix(c.ground.alpha(1.0), c.ground.a);
                    // The place one is at has a ground of its own.
                    let chosen = ground.mix(c.hover.alpha(1.0), c.hover.a);
                    for ground in [ground, chosen, c.sheet] {
                        let seen = contrast(color, ground);
                        assert!(seen >= 3.0, "{id} {name} {seen:.2}");
                    }
                }
            }
        }
        // The trash and the computer are no folders of a person.
        assert!(of_place(&icons::TRASH_2).is_none() && of_place(&icons::MONITOR).is_none());
    }
}
