//! What each version brought, the newest first. A new version is a new entry at the top.
//!
//! It is read by who uses Maia and not by who makes it: what is there now, in a sentence.

use maia_base::can;
use maia_config::Command;
use maia_ui::icons;
use rune::Icon;

use super::films::{self, Film};

/// A version.
pub struct Version {
    pub number: &'static str,
    pub date: &'static str,
    /// What it is about, in a sentence.
    pub words: &'static str,
    /// Two or three things that stand out.
    pub first: &'static [First],
    pub groups: &'static [Group],
}

/// Something that stands out, with a picture.
pub struct First {
    pub on: On,
    pub name: &'static str,
    pub about: &'static str,
    pub picture: Picture,
    pub go: Option<Go>,
}

/// What is seen of it.
#[derive(Clone, Copy)]
pub enum Picture {
    /// The small window at work.
    Film(&'static Film),
    /// Maia's own sign.
    Mark,
    /// How long something took and takes now: the times, and the second as a share of the first.
    Faster([&'static str; 2], f32),
    /// A file that is not as it was, and one that is, each with what is said of it.
    Files([[&'static str; 2]; 2]),
    /// What Maia says when there is a newer one.
    Newer,
    /// Only a sign.
    Sign(&'static Icon),
}

/// Lines that belong together.
pub struct Group {
    pub name: &'static str,
    pub lines: &'static [Line],
}

/// Something new, in a sentence.
pub struct Line {
    pub on: On,
    pub icon: &'static Icon,
    pub words: &'static str,
    pub go: Option<Go>,
}

/// Where one can try it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Go {
    Run(Command),
    /// The option called so.
    Option(&'static str),
}

/// It stands out where nothing weighs more.
const EARLY: &str = "A file that ends too early while it is moved, from a failing disk or a share that drops, is an error now. The original stays.";

/// The systems that something is new on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    All,
    Windows,
    Mac,
    Linux,
    /// Windows and Linux.
    NotMac,
}

/// The one this is, by something that only it can.
const HERE: On = if can::SYSTEM_PROPERTIES {
    On::Windows
} else if can::MENU_BAR {
    On::Mac
} else {
    On::Linux
};

impl On {
    /// Whether it is new on the system that this is.
    pub fn is_here(self) -> bool {
        self.is_on(HERE)
    }

    fn is_on(self, system: Self) -> bool {
        match self {
            Self::All => true,
            Self::NotMac => system != Self::Mac,
            one => one == system,
        }
    }
}

const fn line(icon: &'static Icon, words: &'static str) -> Line {
    Line {
        on: On::All,
        icon,
        words,
        go: None,
    }
}

const fn only(on: On, icon: &'static Icon, words: &'static str) -> Line {
    Line {
        on,
        icon,
        words,
        go: None,
    }
}

impl Line {
    const fn go(mut self, go: Go) -> Self {
        self.go = Some(go);
        self
    }
}

/// All that is told of.
pub static VERSIONS: [Version; 10] = [
    Version {
        number: "0.8.9",
        date: "2 January 2027",
        words: "Closer to the system it runs on, and Go To takes any path.",
        first: &[
            First {
                on: On::Mac,
                name: "Quick Look",
                about: "In the macOS style, Space shows a file large over the window. The arrows go on to the next, and Space or Escape closes it.",
                picture: Picture::Sign(&icons::EYE),
                go: Some(Go::Option("macOS style")),
            },
            First {
                on: On::Mac,
                name: "More of Finder",
                about: "The macOS style has the order of its sidebar, its tabs and more of its keys. Texts show their first page, and a folder shows whether something is in it.",
                picture: Picture::Sign(&icons::APP_WINDOW),
                go: Some(Go::Option("macOS style")),
            },
            First {
                on: On::Windows,
                name: "It moves like Windows 11",
                about: "In the Windows style menus slide out, dialogs settle into place, and switches and sliders answer the pointer.",
                picture: Picture::Sign(&icons::APP_WINDOW),
                go: Some(Go::Option("Smooth animations")),
            },
            First {
                on: On::Windows,
                name: "Your contrast theme",
                about: "With a contrast theme of Windows, the Windows style has the colours that you chose there.",
                picture: Picture::Sign(&icons::PALETTE),
                go: None,
            },
            First {
                on: On::NotMac,
                name: "Go To takes any path",
                about: "Paste a path in quotes or a file:// address, and Maia goes there.",
                picture: Picture::Sign(&icons::FOLDER_OPEN),
                go: Some(Go::Run(Command::GoTo)),
            },
        ],
        groups: &[Group {
            name: "Everywhere",
            lines: &[
                only(
                    On::Mac,
                    &icons::TRIANGLE_ALERT,
                    "Did you copy or move files to another disk with 0.8.0 to 0.8.5? Please read what is told of 0.8.6 here",
                ),
                only(
                    On::Mac,
                    &icons::KEYBOARD,
                    "In the macOS style, Command and D duplicates now, and with Shift it is the bookmark. Command and I shows the information. Keys you chose yourself stay",
                ),
                only(
                    On::Mac,
                    &icons::HARD_DRIVE,
                    "In the macOS style, the space that macOS can clear counts as available",
                ),
                only(
                    On::Mac,
                    &icons::FOLDER_OPEN,
                    "Go To takes a path in quotes, a file:// address, and a path as the terminal writes it",
                )
                .go(Go::Run(Command::GoTo)),
                line(
                    &icons::FOLDER,
                    "When the last tab is closed, the folder you chose for new tabs or for the first window opens. It was the home folder always",
                )
                .go(Go::Option("A new tab shows")),
                line(
                    &icons::INFO,
                    "Properties says how much of a folder is really on this disk, where much of it is only in the cloud",
                ),
                line(
                    &icons::LIST,
                    "A long list in Options stays inside a small window",
                ),
                only(
                    On::Linux,
                    &icons::EYE_OFF,
                    "What a folder lists in a file called .hidden is hidden, as in other programs of the desktop",
                )
                .go(Go::Option("Hidden files")),
            ],
        }],
    },
    Version {
        number: "0.8.8",
        date: "1 January 2027",
        words: "At home on the Mac, and smaller if you like.",
        first: &[
            First {
                on: On::Mac,
                name: "macOS style",
                about: "The whole window in the manner of macOS 26: glass, shapes, colours, icons and font. Return gives a name there, as in Finder. Off until you turn it on.",
                picture: Picture::Sign(&icons::APP_WINDOW),
                go: Some(Go::Option("macOS style")),
            },
            First {
                on: On::Mac,
                name: "Maia's menus are at the top of the screen",
                about: "Nearly every command is in them, with its keys. Help finds one by its name.",
                picture: Picture::Sign(&icons::LIST),
                go: None,
            },
            First {
                on: On::Mac,
                name: "Maia instead of Finder",
                about: "What other programs show in Finder opens here, and up to macOS 15 the folders they open too. Off until you turn it on.",
                picture: Picture::Sign(&icons::FOLDER_OPEN),
                go: Some(Go::Option("Open folders in Maia")),
            },
            First {
                on: On::Windows,
                name: "Run as Administrator",
                about: "It is in the menu of a program. Windows asks you first, and Maia itself gets no more rights.",
                picture: Picture::Sign(&icons::SHIELD),
                go: None,
            },
            First {
                on: On::NotMac,
                name: "Smaller, if you like",
                about: "Everything can be 70 or 80 % of its usual size.",
                picture: Picture::Sign(&icons::MINIMIZE),
                go: Some(Go::Option("Size of everything")),
            },
        ],
        groups: &[
            Group {
                name: "Everywhere",
                lines: &[
                    only(
                        On::Mac,
                        &icons::TRIANGLE_ALERT,
                        "Did you copy or move files to another disk with 0.8.0 to 0.8.5? Please read what is told of 0.8.6 here",
                    ),
                    only(
                        On::Mac,
                        &icons::MINIMIZE,
                        "Everything can be 70 or 80 % of its usual size",
                    )
                    .go(Go::Option("Size of everything")),
                    line(
                        &icons::SHIELD,
                        "In Clean Build Folders and Free Up Space, Enter is Cancel as well when something would be deleted for good. So it is when a program would be stopped",
                    ),
                    line(
                        &icons::FOLDER,
                        "Before a file is saved over, Maia names its folder when two could be meant",
                    ),
                    line(
                        &icons::FOLDER_PLUS,
                        "A double click on the button for a new folder asks for its name too. Before, it could stay New folder",
                    ),
                    line(
                        &icons::PENCIL,
                        "A new name is given when you go to another tab, also while the folder is read again just then",
                    ),
                    only(
                        On::Mac,
                        &icons::FOLDER,
                        "Files can be dragged by their icon as well, also where a box to select them is shown",
                    ),
                    only(
                        On::Mac,
                        &icons::ARROW_DOWN,
                        "Command and the arrow up leads to the folder above, and with the arrow down it opens what is chosen",
                    ),
                    only(
                        On::Mac,
                        &icons::KEYBOARD,
                        "In the macOS style, Command with 1 to 4 shows a folder as icons, a list, columns or a stack, and the kinds of files have the words of macOS",
                    )
                    .go(Go::Option("macOS style")),
                    only(
                        On::Mac,
                        &icons::DOWNLOAD,
                        "From now on Maia updates itself when you ask it to, and the version before goes back if the new one does not start",
                    )
                    .go(Go::Run(Command::CheckUpdates)),
                    only(
                        On::Linux,
                        &icons::DOWNLOAD,
                        "An AppImage says where the next one is, so programs that update AppImages find it",
                    ),
                ],
            },
        ],
    },
    Version {
        number: "0.8.7",
        date: "31 December 2026",
        words: "Questions wait for their turn, and archives come out whole.",
        first: &[
            First {
                on: On::All,
                name: "You see that Enter is Cancel",
                about: "In most questions that warn, Cancel has a ring now. In Clean Build Folders and Free Up Space, Enter still deletes.",
                picture: Picture::Sign(&icons::SHIELD),
                go: None,
            },
            First {
                on: On::All,
                name: "A button for a new folder",
                about: "It is above the list, beside the filter. In the style of Windows it is under New.",
                picture: Picture::Sign(&icons::FOLDER_PLUS),
                go: None,
            },
            First {
                on: On::Linux,
                name: "The file you look for is the one you get",
                about: "When another program asks for a file, Enter in Go To or in the filter hands it over. Before, it was opened.",
                picture: Picture::Sign(&icons::FILE_TEXT),
                go: None,
            },
        ],
        groups: &[
            Group {
                name: "Your files",
                lines: &[
                    only(
                        On::Mac,
                        &icons::TRIANGLE_ALERT,
                        "Did you copy or move files to another disk with 0.8.0 to 0.8.5? Please read what is told of 0.8.6 here",
                    ),
                    line(
                        &icons::FILE_ARCHIVE,
                        "A .gz with something after its end is unpacked whole. Before, its last part could be missing",
                    ),
                    line(
                        &icons::LOCK,
                        "When unpacking needs a password while another question is open, Maia asks for it afterwards. Before, the job failed",
                    ),
                    line(
                        &icons::SHIELD,
                        "A second click or key press no longer answers the question of a job that has only just come up",
                    ),
                    line(
                        &icons::PENCIL,
                        "A new name is given and chosen in the tab where you typed it, also when you go to another one",
                    ),
                    only(
                        On::Windows,
                        &icons::FILES,
                        "A file and what is in a folder of the same name can be taken out of an archive together",
                    ),
                    only(
                        On::Mac,
                        &icons::FILES,
                        "A file and what is in a folder of the same name can be taken out of an archive together",
                    ),
                ],
            },
            Group {
                name: "In the window",
                lines: &[
                    line(
                        &icons::APP_WINDOW,
                        "Maia does not close by itself while a job waits for your answer",
                    ),
                    line(
                        &icons::IMAGE,
                        "A thumbnail that could not be made is tried again when you come back to it after an hour, or at once with Refresh",
                    ),
                ],
            },
        ],
    },
    Version {
        number: "0.8.6",
        date: "31 December 2026",
        words: "About keeping your files safe, and about not waiting for them.",
        first: &[
            First {
                on: On::Mac,
                name: "Look at files you copied or moved to another disk",
                about: "From 0.8.0 to 0.8.5 the copy of a file that macOS keeps compressed could hold only zeros, and a move then deleted the original. That is mended. Open a few that you moved with one of those, and check.",
                picture: Picture::Files([["0.8.0 to 0.8.5", "Could be zeros"], ["Now", "As it was"]]),
                go: None,
            },
            First {
                on: On::NotMac,
                name: "Files are safer",
                about: EARLY,
                picture: Picture::Files([["The copy", "Ended early"], ["The original", "Still there"]]),
                go: None,
            },
            First {
                on: On::All,
                name: "Much faster with many files",
                about: "Throwing away 100,000 files from one list, on Linux.",
                picture: Picture::Faster(["15 to 25 seconds", "Under 1 second"], 0.04),
                go: None,
            },
            First {
                on: On::All,
                name: "Maia says when there is a newer one",
                about: "It asks GitHub once a day and installs nothing by itself. Nothing about you or your files is sent.",
                picture: Picture::Newer,
                go: Some(Go::Option("Look for updates every day")),
            },
        ],
        groups: &[
            Group {
                name: "Your files",
                lines: &[
                    only(On::Mac, &icons::SHIELD, EARLY),
                    only(
                        On::Windows,
                        &icons::SHIELD,
                        "In a folder whose name ends in a dot, changing song tags or photo details no longer changes a file in the folder beside it",
                    ),
                    line(
                        &icons::UNDO_2,
                        "Undo looks whether a file is still the one it put there, and refuses if it is another",
                    ),
                    line(
                        &icons::TRASH_2,
                        "Undo finds files in the trash after many moves, replacements and restores",
                    ),
                    line(
                        &icons::PENCIL,
                        "A name you are typing, a drag or an open menu stays with its file when the folder changes meanwhile",
                    ),
                    line(
                        &icons::FILES,
                        "Of two versions of a file that was thrown away, the one that could not go back stays listed",
                    ),
                ],
            },
            Group {
                name: "Faster, as measured on Linux",
                lines: &[
                    line(
                        &icons::ROTATE_CCW,
                        "Putting back 5,000 files that were thrown away: 0.6 seconds, was 5.6",
                    ),
                    line(
                        &icons::FILE_ARCHIVE,
                        "Unpacking 20,000 chosen files from an archive: about one second, was nine",
                    ),
                    line(
                        &icons::LIST,
                        "With a million files chosen the window stays smooth",
                    ),
                ],
            },
            Group {
                name: "In the window",
                lines: &[
                    line(
                        &icons::ROCKET,
                        "The welcome tour is new, with a small window to try the keys in",
                    )
                    .go(Go::Run(Command::Welcome)),
                    line(
                        &icons::HARD_DRIVE,
                        "A first window can show the drives or a folder you choose",
                    )
                    .go(Go::Option("A first window shows")),
                    line(
                        &icons::FILE_TEXT,
                        "Two clicks open a file also where one click opens only folders",
                    )
                    .go(Go::Option("One click opens")),
                    line(
                        &icons::EYE,
                        "Small and coloured words are easier to read, and in high contrast so is what is chosen",
                    ),
                    line(
                        &icons::APP_WINDOW,
                        "Buttons stay whole in a small window",
                    ),
                    only(
                        On::Windows,
                        &icons::SCISSORS,
                        "What you cut in Explorer is moved when you paste it in Maia, no longer copied",
                    ),
                    only(
                        On::Windows,
                        &icons::COPY,
                        "Copy and paste inside Maia work in a folder opened as \\\\server\\share",
                    ),
                ],
            },
        ],
    },
    Version {
        number: "0.8.5",
        date: "31 December 2026",
        words: "A new icon, prompts as they are meant, and one name for each thing.",
        first: &[
            First {
                on: On::All,
                name: "A new icon",
                about: "A cat that looks out of a glass folder.",
                picture: Picture::Mark,
                go: None,
            },
            First {
                on: On::All,
                name: "Office documents show their text",
                about: "On every system and without another program: docx, xlsx, pptx, odt, ods and odp.",
                picture: Picture::Sign(&icons::FILE_TEXT),
                go: None,
            },
            First {
                on: On::All,
                name: "A button for a second panel",
                about: "It opens one beside the first, and closes it again.",
                picture: Picture::Film(&films::BESIDE),
                go: Some(Go::Option("Button for a second panel")),
            },
        ],
        groups: &[
            Group {
                name: "Terminal",
                lines: &[
                    line(
                        &icons::SQUARE_TERMINAL,
                        "Arrows, round ends and small pictures in prompts are drawn as they should be",
                    )
                    .go(Go::Run(Command::TerminalPanel)),
                    line(
                        &icons::CODE,
                        "The font you set for code is used in the terminal too",
                    ),
                ],
            },
            Group {
                name: "Everywhere",
                lines: &[
                    only(
                        On::Windows,
                        &icons::KEYBOARD,
                        "F5 refreshes and F6 goes to the next panel. Copy and move to the other panel are Alt+F5 and Alt+F6",
                    ),
                    only(
                        On::Windows,
                        &icons::APP_WINDOW,
                        "Files you drag go to another program with Alt+Tab",
                    ),
                    line(
                        &icons::SEARCH,
                        "Every command has one name in menus, buttons and the palette",
                    )
                    .go(Go::Run(Command::Palette)),
                    line(
                        &icons::SHIELD,
                        "Enter in a question does what is meant, and in most that warn it is Cancel",
                    ),
                ],
            },
        ],
    },
    Version {
        number: "0.8.4",
        date: "30 December 2026",
        words: "Smoother if you like, and safer between disks.",
        first: &[
            First {
                on: On::All,
                name: "Smooth animations",
                about: "Menus, dialogs, folders and scrolling glide. Off until you turn them on, and a click never waits for them.",
                picture: Picture::Sign(&icons::SPARKLES),
                go: Some(Go::Option("Smooth animations")),
            },
            First {
                on: On::Windows,
                name: "The Windows style is finer",
                about: "Options is a page of its own, Computer shows drives as cards, and menus are short.",
                picture: Picture::Sign(&icons::APP_WINDOW),
                go: Some(Go::Run(Command::Computer)),
            },
        ],
        groups: &[
            Group {
                name: "Your files",
                lines: &[
                    line(
                        &icons::HARD_DRIVE,
                        "After a move the originals wait until the other disk really has the copies",
                    ),
                    line(
                        &icons::PENCIL,
                        "Renaming many files at once gets names right that differ only in capital letters",
                    ),
                    only(
                        On::Windows,
                        &icons::ZAP,
                        "Folders with many small files move to another drive about five times as fast",
                    ),
                ],
            },
            Group {
                name: "Everywhere",
                lines: &[
                    line(
                        &icons::KEYBOARD,
                        "Keys you chose yourself win over those that Maia comes with",
                    ),
                    line(
                        &icons::EYE,
                        "High contrast has clear edges around panels, tabs and buttons",
                    ),
                ],
            },
        ],
    },
    Version {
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
    },
    Version {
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
    },
    Version {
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
    },
    Version {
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
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::ALL as OPTIONS;
    use crate::start::VERSION;
    use crate::welcome::version;

    fn goes() -> impl Iterator<Item = (On, Go)> {
        VERSIONS.iter().flat_map(|it| {
            let first = it.first.iter().map(|one| (one.on, one.go));
            let lines = it.groups.iter().flat_map(|group| group.lines);
            let lines = lines.map(|line| (line.on, line.go));
            first.chain(lines).filter_map(|(on, go)| Some((on, go?)))
        })
    }

    #[test]
    fn versions_descend_from_this_one() {
        let numbers: Vec<_> = VERSIONS.iter().map(|it| version(it.number)).collect();
        assert!(numbers.is_sorted_by(|newer, older| newer > older));
        assert!(numbers[0] <= version(VERSION), "none is told of early");
    }

    #[test]
    fn each_version_brought_something_to_every_system() {
        for it in &VERSIONS {
            for system in [On::Windows, On::Mac, On::Linux] {
                let first = it.first.iter().filter(|one| one.on.is_on(system));
                assert!(first.count() <= 3, "{}: not all can stand out", it.number);
                let mut lines = it.groups.iter().flat_map(|group| group.lines);
                assert!(
                    lines.any(|line| line.on.is_on(system)),
                    "{} on {system:?}",
                    it.number
                );
            }
            for words in it.first.iter().map(|one| one.about).chain([it.words]) {
                assert!(words.ends_with('.'), "{words}");
            }
        }
    }

    #[test]
    fn the_copies_full_of_zeros_come_first_on_a_mac_and_are_told_of_nowhere_else() {
        let mut all = VERSIONS.iter();
        let version = all.find(|it| it.number == "0.8.6").unwrap();
        let told = |system| {
            let first = version.first.iter().filter(|one| one.on.is_on(system));
            let first = first.map(|one| one.about);
            let lines = version.groups.iter().flat_map(|group| group.lines);
            let lines = lines.filter(|line| line.on.is_on(system));
            let all: Vec<_> = first.chain(lines.map(|line| line.words)).collect();
            all.iter().position(|words| words.contains("zeros"))
        };
        assert_eq!(told(On::Mac), Some(0));
        assert_eq!([told(On::Windows), told(On::Linux)], [None, None]);
        // Who comes from before that one sees the newest first, and is sent there.
        let sent = |system| {
            let mut lines = VERSIONS[0].groups.iter().flat_map(|group| group.lines);
            lines.any(|line| line.on.is_on(system) && line.words.contains("0.8.6"))
        };
        assert_eq!(
            [On::Mac, On::Windows, On::Linux].map(sent),
            [true, false, false]
        );
    }

    #[test]
    fn what_a_system_does_not_have_is_not_told_of_there() {
        for it in &VERSIONS {
            for system in [On::Mac, On::Linux] {
                let first = it.first.iter().filter(|one| one.on.is_on(system));
                let lines = it.groups.iter().flat_map(|group| group.lines);
                let lines = lines.filter(|line| line.on.is_on(system));
                let told = first.flat_map(|one| [one.name, one.about]);
                // Until then nothing gave folders to another program on a Mac.
                let alone = system == On::Mac && version(it.number) < version("0.8.8");
                for words in told.chain(lines.map(|line| line.words)).chain([it.words]) {
                    let of_windows = ["Explorer", "\\\\", "Mica", "Alt+F"];
                    let not_theirs = of_windows.iter().any(|it| words.contains(it))
                        || alone && words.contains("open in Maia");
                    assert!(!not_theirs, "{} on {system:?}: {words}", it.number);
                }
            }
        }
    }

    #[test]
    fn each_date_is_that_of_the_release() {
        let releases =
            include_str!("../../../../packaging/io.github.yappologistic.Maia.metainfo.xml");
        for it in &VERSIONS {
            let at = format!("<release version=\"{}\" date=\"", it.number);
            let (_, date) = releases.split_once(&at).expect(it.number);
            let (date, _) = date.split_once('"').unwrap();
            let parts: Vec<_> = date.split('-').collect();
            let [year, month, day] = parts[..] else {
                panic!("{date}");
            };
            let day = day.trim_start_matches('0');
            let month = match month {
                "12" => "December",
                "01" => "January",
                other => panic!("name the month {other} here"),
            };
            assert_eq!(it.date, format!("{day} {month} {year}"), "{}", it.number);
        }
    }

    #[test]
    fn what_can_be_tried_is_there() {
        for (on, go) in goes() {
            match go {
                Go::Run(command) => assert!(!on.is_here() || command.is_here(), "{command:?}"),
                Go::Option(name) => {
                    let mut all = OPTIONS.iter();
                    assert!(all.any(|opt| opt.title == name), "no option {name}");
                }
            }
        }
    }
}
