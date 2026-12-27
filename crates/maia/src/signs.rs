//! The sign of each kind of file, and its colour.

use maia_fs::kind::Kind;
use maia_fs::listing::Item;
use maia_ui::{FileSign, icons};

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

/// The end of a file's name as a large sign has room for it.
pub fn word(item: &Item<'_>) -> Option<String> {
    let extension = std::str::from_utf8(item.extension()).ok()?;
    (1..=5)
        .contains(&extension.chars().count())
        .then(|| extension.to_uppercase())
}
