//! What the first versions brought.

use maia_config::Command;
use maia_ui::icons;

use super::{First, Go, Group, On, Picture, Version, films, line, only};

pub(super) const V0_8_3: Version = Version {
    number: "0.8.3",
    date: "30 December 2026",
    words: "More than twenty faults are mended.",
    first: &[
        First {
            on: On::Windows,
            name: "Windows style",
            about: "The whole window in the manner of Windows 11. Off until you turn it on.",
            picture: Picture::Sign(&icons::APP_WINDOW),
            go: Some(Go::Option("Windows style")),
        },
        First {
            on: On::All,
            name: "Undo and Redo keep up",
            about: "They take the right version of a file, however fast they follow each other.",
            picture: Picture::Film(&films::UNDO),
            go: None,
        },
    ],
    groups: &[
        Group {
            name: "Your files",
            lines: &[
                line(
                    &icons::SHIELD,
                    "Clean Build Folders and Free Up Space no longer take a whole project for something that can be made again",
                ),
                line(
                    &icons::PENCIL,
                    "A folder and what is in it can be renamed in one go",
                ),
            ],
        },
        Group {
            name: "Everywhere",
            lines: &[
                line(
                    &icons::COLUMNS_2,
                    "A tab you come back to shows what changed in its folder meanwhile",
                ),
                line(
                    &icons::GIT_BRANCH,
                    "Maia does not fetch or push where a repository would turn an address into a command, and says so",
                ),
            ],
        },
    ],
};

pub(super) const V0_8_2: Version = Version {
    number: "0.8.2",
    date: "29 December 2026",
    words: "Folders that never rest are read, and damaged settings are kept.",
    first: &[First {
        on: On::Windows,
        name: "The Recycle Bin opens in Maia",
        about: "What you threw away on all drives in one list, to look at, put back or delete for good.",
        picture: Picture::Sign(&icons::TRASH_2),
        go: None,
    }],
    groups: &[
        Group {
            name: "On Windows",
            lines: &[
                only(
                    On::Windows,
                    &icons::DOWNLOAD,
                    "Maia updates itself when you ask it to, and the version before goes back if the new one does not start",
                )
                .go(Go::Run(Command::CheckUpdates)),
                only(
                    On::Windows,
                    &icons::SHIELD,
                    "Try again as administrator, when Windows refuses something",
                ),
                only(
                    On::Windows,
                    &icons::SPARKLES,
                    "Mica and Acrylic behind the window, on Windows 11",
                )
                .go(Go::Option("Window background")),
            ],
        },
        Group {
            name: "Everywhere",
            lines: &[
                only(
                    On::Linux,
                    &icons::SPARKLES,
                    "A blurred desktop behind the window, where the desktop can do that",
                )
                .go(Go::Option("Window background")),
                line(
                    &icons::FOLDER_OPEN,
                    "A folder in which something changes all the time is read to its end",
                ),
                line(
                    &icons::SHIELD,
                    "Damaged settings are kept in a copy as they were",
                ),
            ],
        },
    ],
};

pub(super) const V0_8_1: Version = Version {
    number: "0.8.1",
    date: "28 December 2026",
    words: "Files are safer where a disk has no trash.",
    first: &[First {
        on: On::Windows,
        name: "Folders open in Maia",
        about: "Those you double-click, drives and Win+E. Off until you turn it on, and Explorer is there again when you turn it off.",
        picture: Picture::Sign(&icons::FOLDER_OPEN),
        go: Some(Go::Option("Open folders in Maia")),
    }],
    groups: &[Group {
        name: "Safer",
        lines: &[
            only(
                On::Mac,
                &icons::COPY,
                "Documents, Pictures, Desktop and the like can be copied",
            ),
            only(
                On::Linux,
                &icons::FOLDER_OPEN,
                "Turning Maia off for folders gives the lists of default programs back as they were",
            ),
            only(
                On::Windows,
                &icons::ZAP,
                "Copying many small files is about four times as fast",
            ),
            line(
                &icons::SHIELD,
                "Where a disk has no trash, the new file is safely there before the old one is deleted",
            ),
            line(
                &icons::PENCIL,
                "A name can be changed from É to é where the disk takes both for the same",
            ),
        ],
    }],
};

pub(super) const V0_8_0: Version = Version {
    number: "0.8.0",
    date: "26 December 2026",
    words: "The whole window is new, and so is all that works behind it.",
    first: &[
        First {
            on: On::All,
            name: "Menus that you can type in",
            about: "Open the menu of a file and type a few letters of what you want.",
            picture: Picture::Film(&films::MENU),
            go: None,
        },
        First {
            on: On::All,
            name: "Everything can be found",
            about: "Commands, options, tabs, marks and layouts are found by typing.",
            picture: Picture::Film(&films::PALETTE),
            go: Some(Go::Run(Command::Palette)),
        },
    ],
    groups: &[Group {
        name: "Everywhere",
        lines: &[
            line(
                &icons::PALETTE,
                "Themes show the whole window as you go through them",
            )
            .go(Go::Run(Command::ChooseTheme)),
            line(
                &icons::ROTATE_CCW,
                "Each option goes back to how it came with one press",
            )
            .go(Go::Run(Command::Options)),
            line(
                &icons::EYE,
                "Screen readers can read the window and press what is in it",
            ),
        ],
    }],
};
