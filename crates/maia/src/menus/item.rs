//! The menu of what is chosen in a list.

use std::path::PathBuf;

use maia_config::Command;
use maia_desktop::mime::origins;
use maia_fs::kind::Kind;
use maia_ui::{Item, Sign, icons};

use super::{Chosen, Where};
use crate::app::App;
use crate::palette::sign;
use crate::popup::Lines;

/// Programs offered for a file. The others are behind "Other Application".
const PROGRAMS: usize = 12;

const OPEN_IN: [(Command, &str); 4] = [
    (Command::OpenInNewTab, "New Tab"),
    (Command::OpenInRightSplit, "Panel to the Right"),
    (Command::OpenInBottomSplit, "Panel Below"),
    (Command::OpenInNewWindow, "New Window"),
];

const COMPRESS: [(Command, &str); 5] = [
    (Command::CompressZip, "Zip"),
    (Command::CompressTarGz, "Tar.gz"),
    (Command::CompressTarXz, "Tar.xz"),
    (Command::Compress7z, "7-Zip"),
    (Command::CompressLocked, "With a Password…"),
];

const PICTURE: [(Command, &str); 3] = [
    (Command::RotateLeft, "Rotate Left"),
    (Command::RotateRight, "Rotate Right"),
    (Command::CropPicture, "Crop…"),
];

const RESIZE: [(Command, &str); 4] = [
    (Command::ResizeHalf, "Half the Size"),
    (Command::ResizeQuarter, "A Quarter of the Size"),
    (Command::ResizeFit, "To Fit 1920 px"),
    (Command::ResizeCustom, "Another Size…"),
];

const CONVERT: [(Command, &str); 12] = [
    (Command::ConvertJpg, "JPG"),
    (Command::ConvertPng, "PNG"),
    (Command::ConvertWebp, "WebP"),
    (Command::ConvertPdf, "PDF…"),
    (Command::ConvertMp3, "MP3"),
    (Command::ConvertOpus, "Opus"),
    (Command::ConvertFlac, "FLAC"),
    (Command::ConvertMp4, "MP4"),
    (Command::ConvertWebm, "WebM"),
    (Command::ConvertSoundMp3, "Sound Only (MP3)"),
    (Command::MergePdfs, "Merge into One PDF…"),
    (Command::SplitPdf, "Split into Pages"),
];

/// What stands in the menu itself in the manner of Windows, by what it is called. The rest is
/// behind "More", as it is there.
const SHORT: [&str; 15] = [
    "Open",
    "Run as Administrator",
    "Open With",
    "Open In",
    "Open Link Target Location",
    "Open Terminal Here",
    "Actions",
    "Paste into Folder",
    "Copy Path",
    "Batch Rename…",
    "Extract Here",
    "Compress",
    "Tags",
    "Send",
    "Properties",
];

/// The path as it is stands in the menu itself.
const COPY_AS: [(Command, &str); 6] = [
    (Command::CopyName, "Name"),
    (Command::CopyPath, "Path for a Shell"),
    (Command::CopyPathRelative, "Relative Path"),
    (Command::CopyPathLine, "Path with Line"),
    (Command::CopyCodeBlocks, "Code Blocks"),
    (Command::CopyWebLink, "Web Link"),
];

const SEND: [(Command, &str); 3] = [
    (Command::SendToPhone, "To a Phone…"),
    (Command::Email, "By Email"),
    (Command::Print, "To a Printer…"),
];

impl App {
    /// The menu of what is chosen.
    pub(super) fn item_lines(&self) -> Lines {
        let chosen = Chosen::of(self.tab());
        let mut lines = Lines::new().pinnable();
        match self.place() {
            Where::Computer => self.drive_lines(&mut lines),
            Where::Archive => {
                self.signs_of(&mut lines);
                lines
                    .offer_all(self, &[Command::Activate])
                    .rule()
                    .offer_all(
                        self,
                        &[Command::CopyTo, Command::ExtractHere, Command::CopyPathRaw],
                    );
            }
            Where::Trash => {
                self.signs_of(&mut lines);
                lines.offer_all(
                    self,
                    &[
                        Command::RestoreTrash,
                        Command::Activate,
                        Command::CopyTo,
                        Command::CopyPathRaw,
                        Command::DeletePermanent,
                        Command::Properties,
                    ],
                );
            }
            Where::Folder | Where::Page => {
                self.file_lines(&mut lines, &chosen);
                if self.look.is_windows() {
                    return lines.tucked(|name| SHORT.contains(&name));
                }
            }
        }
        lines
    }

    fn signs_of(&self, lines: &mut Lines) {
        for command in [
            Command::Cut,
            Command::Copy,
            Command::Rename,
            Command::Duplicate,
            Command::Trash,
        ] {
            lines.sign(self, command, sign(command));
        }
    }

    fn named_lines(&self, commands: &[(Command, &str)], signed: bool) -> Lines {
        let mut lines = Lines::new();
        for (command, name) in commands {
            if self.can(*command) {
                lines.named(self, *command, signed.then(|| sign(*command)), name);
            }
        }
        lines
    }

    fn file_lines(&self, lines: &mut Lines, chosen: &Chosen<'_>) {
        self.signs_of(lines);
        self.open_lines(lines, chosen);
        self.own_actions(lines, false);
        lines.rule();
        self.bring_lines(lines, chosen);
        lines.rule();
        self.change_lines(lines, chosen);
        lines
            .more("Tags", Some(&icons::TAG), self.tag_lines())
            .more("Send", Some(&icons::SEND), self.named_lines(&SEND, true));
        lines.rule();
        self.keep_lines(lines, chosen);
        lines
            .rule()
            .offer_all(self, &[Command::DeletePermanent, Command::Properties]);
    }

    /// What opens it, and where.
    fn open_lines(&self, lines: &mut Lines, chosen: &Chosen<'_>) {
        lines.offer_all(self, &[Command::Activate, Command::RunAsAdministrator]);
        if chosen.any(|one| !one.is_folder()) {
            lines.more("Open With", Some(&icons::EXTERNAL_LINK), self.programs());
        }
        if self.can(Command::QuickLook) {
            lines.offer(self, Command::QuickLook, Some(&icons::EYE));
        }
        let inner = self.named_lines(&OPEN_IN, true);
        lines
            .more("Open In", Some(&icons::APP_WINDOW), inner)
            .offer_all(
                self,
                &[
                    Command::OpenInEditor,
                    Command::OpenLinkTarget,
                    Command::OpenWebLink,
                    Command::ShowInSystem,
                    Command::SystemProperties,
                    Command::CompareFiles,
                ],
            );
        let id = Command::OpenTerminal.info().id;
        let mut item = Item::act("Open Terminal Here").signed(sign(Command::OpenTerminal));
        let folder = self.folder_of_chosen();
        if folder == self.tab().path {
            item = item.keyed(crate::keys::caps(&self.keymap, Command::OpenTerminal));
        }
        lines.known(id, item, move |app, _| app.terminal_at(folder.clone()));
    }

    /// What brings files into it, and it to other folders.
    fn bring_lines(&self, lines: &mut Lines, chosen: &Chosen<'_>) {
        let paste = Command::Paste;
        if chosen.one().is_some_and(maia_fs::listing::Item::is_folder) && self.can(paste) {
            lines.named(self, paste, Some(sign(paste)), "Paste into Folder");
        }
        lines.offer_all(
            self,
            &[
                Command::CopyTo,
                Command::MoveTo,
                Command::CopyToOther,
                Command::MoveToOther,
            ],
        );
        self.taking_copies(lines);
    }

    /// What keeps it at hand, and what else there is to know about it.
    fn keep_lines(&self, lines: &mut Lines, chosen: &Chosen<'_>) {
        if chosen.is_folders() {
            self.bookmark_line(lines);
        }
        self.share_lines(lines);
        let (icon, name) = if self.is_pinned_to_top() {
            (&icons::PIN_OFF, "Unpin from Top")
        } else {
            (&icons::PIN, "Pin to Top")
        };
        let mut more = Lines::new();
        more.offer_all(
            self,
            &[
                Command::CreateLink,
                Command::PreviousVersions,
                Command::WhatsUsing,
            ],
        );
        lines
            .named(self, Command::PinToTop, Some(icon), name)
            .offer_all(self, &[Command::AddToShelf])
            .more("More", Some(&icons::ELLIPSIS), more);
    }

    /// What makes something else of files.
    fn change_lines(&self, lines: &mut Lines, chosen: &Chosen<'_>) {
        if chosen.count > 1 {
            lines.offer_all(self, &[Command::BatchRename]);
        }
        lines.offer_all(self, &[Command::ExtractHere]).more(
            "Compress",
            Some(&icons::PACKAGE),
            self.named_lines(&COMPRESS, false),
        );
        let mut picture = self.named_lines(&PICTURE, true);
        picture.more(
            "Resize",
            Some(&icons::SCALING),
            self.named_lines(&RESIZE, false),
        );
        picture.rule().offer_all(
            self,
            &[
                Command::SetWallpaper,
                Command::ViewPictures,
                Command::ViewCalendar,
            ],
        );
        // Pictures can be looked at when nothing here can change them, too.
        if chosen.all(|one| one.kind() == Kind::Picture) {
            lines.more("Picture", Some(&icons::IMAGE), picture);
        }
        lines.more(
            "Convert",
            Some(&icons::REPLACE),
            self.named_lines(&CONVERT, false),
        );
        lines.offer_all(self, &[Command::EditTags]);
    }

    /// The folder that is chosen, or the one a chosen item is in.
    fn folder_of_chosen(&self) -> PathBuf {
        let tab = self.tab();
        let (ids, count) = tab.first_meant(1);
        let first = ids
            .first()
            .and_then(|id| Some((tab.item(*id)?, tab.path_of(*id)?)));
        match first {
            Some((item, path)) if item.is_folder() && count == 1 => path,
            Some((_, path)) => path.parent().unwrap_or(&tab.path).to_path_buf(),
            None => tab.path.clone(),
        }
    }

    fn drive_lines(&self, lines: &mut Lines) {
        lines
            .offer_all(self, &[Command::Activate])
            .more(
                "Open In",
                Some(&icons::APP_WINDOW),
                self.named_lines(&OPEN_IN, true),
            )
            .offer_all(
                self,
                &[
                    Command::OpenTerminal,
                    Command::ShowInSystem,
                    Command::SystemProperties,
                ],
            )
            .rule();
        self.deeds_of_chosen(lines);
        lines.rule();
        self.taking_copies(lines);
        lines.offer_all(self, &[Command::WhatsUsing, Command::Properties]);
    }

    /// What is taken of files besides them.
    fn taking_copies(&self, lines: &mut Lines) {
        let raw = Command::CopyPathRaw;
        lines.named(self, raw, Some(sign(raw)), "Copy Path").more(
            "Copy As",
            Some(&icons::CLIPBOARD_COPY),
            self.named_lines(&COPY_AS, false),
        );
    }

    /// The programs that open the first file that is chosen, its own first.
    fn programs(&self) -> Lines {
        let mut lines = Lines::new();
        let tab = self.tab();
        let ids = tab.meant();
        let first = ids.iter().filter_map(|id| tab.item(*id));
        if let Some(file) = first.into_iter().find(|item| !item.is_folder()) {
            let mut programs = self.engines.catalogue.programs_for(&file.text());
            programs.truncate(PROGRAMS);
            let origins = origins(&programs.iter().collect::<Vec<_>>());
            for (at, (program, origin)) in programs.into_iter().zip(origins).enumerate() {
                let id = program.id;
                let icon = Sign::Named(program.icon);
                let mut item = Item::act(program.name).behind(Some(icon));
                if at == 0 {
                    item = item.noted("Usual");
                } else if let Some(origin) = origin {
                    item = item.noted(origin);
                }
                lines.known(&format!("app:{id}"), item, move |app, _| app.open_by(&id));
            }
        }
        lines
            .rule()
            .offer_named(self, Command::OpenWith, "Other Application…");
        lines
    }

    /// Whether all that is chosen stays at the top of its folder.
    fn is_pinned_to_top(&self) -> bool {
        let tab = self.tab();
        // Few are pinned: when more are chosen than that, some are not.
        let (ids, count) = tab.first_meant(self.saved.pinned.len());
        !ids.is_empty()
            && ids.len() == count
            && ids.iter().all(|id| {
                tab.path_of(*id)
                    .is_some_and(|path| self.saved.pinned.contains(&path))
            })
    }
}
