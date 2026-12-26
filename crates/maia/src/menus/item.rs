//! The menu of what is chosen in a list.

use std::path::PathBuf;

use maia_config::Command;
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
    (Command::OpenInRightSplit, "Right Split"),
    (Command::OpenInBottomSplit, "Bottom Split"),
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
    (Command::MergePdfs, "Merge Into One PDF…"),
    (Command::SplitPdf, "Split Into Pages"),
];

/// The path as it is stands in the menu itself.
const COPY_AS: [(Command, &str); 6] = [
    (Command::CopyName, "Name"),
    (Command::CopyPath, "Path for a Shell"),
    (Command::CopyPathRelative, "Relative Path"),
    (Command::CopyPathLine, "Path With Line"),
    (Command::CopyCodeBlocks, "Code Blocks"),
    (Command::CopyWebLink, "Web Link"),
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
                        &[Command::CopyTo, Command::ExtractHere, Command::CopyPath],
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
                        Command::CopyPath,
                        Command::DeletePermanent,
                        Command::Properties,
                    ],
                );
            }
            Where::Folder | Where::Page => self.file_lines(&mut lines, &chosen),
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

    fn file_lines(&self, lines: &mut Lines, chosen: &Chosen) {
        self.signs_of(lines);
        lines.offer_all(self, &[Command::Activate]);
        if chosen.any(|one| !one.is_folder) {
            lines.more("Open With", Some(&icons::EXTERNAL_LINK), self.programs());
        }
        let inner = self.named_lines(&OPEN_IN, true);
        lines.more("Open In", Some(&icons::APP_WINDOW), inner);
        lines.offer_all(
            self,
            &[
                Command::OpenInEditor,
                Command::OpenLinkTarget,
                Command::OpenWebLink,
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
        self.own_actions(lines, false);
        lines.rule();
        if chosen.one().is_some_and(|one| one.is_folder) && self.can(Command::Paste) {
            lines.named(
                self,
                Command::Paste,
                Some(sign(Command::Paste)),
                "Paste Into Folder",
            );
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
        lines.rule();
        self.change_lines(lines, chosen);
        lines
            .more("Tags", Some(&icons::TAG), self.tag_lines())
            .more(
                "Send",
                Some(&icons::SEND),
                self.named_lines(
                    &[
                        (Command::SendToPhone, "To a Phone…"),
                        (Command::Email, "By Email"),
                        (Command::Print, "To a Printer…"),
                    ],
                    true,
                ),
            )
            .rule();
        if chosen.is_folders() {
            let known = Command::ToggleBookmark.info().id;
            lines.known(known, self.bookmark_item(), |app, tx| {
                app.run(Command::ToggleBookmark, tx);
            });
        }
        self.share_lines(lines);
        let pinned = self.is_pinned_to_top();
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
            .named(
                self,
                Command::PinToTop,
                Some(if pinned { &icons::PIN_OFF } else { &icons::PIN }),
                if pinned {
                    "Unpin From Top"
                } else {
                    "Pin To Top"
                },
            )
            .offer_all(self, &[Command::AddToShelf])
            .more("More", Some(&icons::ELLIPSIS), more)
            .rule()
            .offer_all(self, &[Command::DeletePermanent, Command::Properties]);
    }

    /// What makes something else of files.
    fn change_lines(&self, lines: &mut Lines, chosen: &Chosen) {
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
        if chosen.all(|one| one.kind == Kind::Picture) {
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
        let ids = tab.choice.targets(&tab.view);
        let first = ids
            .first()
            .and_then(|id| Some((tab.item(*id)?, tab.path_of(*id)?)));
        match first {
            Some((item, path)) if item.is_folder() && ids.len() == 1 => path,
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
            .offer_all(self, &[Command::OpenTerminal])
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
        let catalogue = &self.engines.catalogue;
        let types = catalogue.types();
        let ids = tab.choice.targets(&tab.view);
        let first = ids.iter().filter_map(|id| tab.item(*id));
        if let Some(file) = first.into_iter().find(|item| !item.is_folder()) {
            let name = file.text();
            let kind = types.of_name(&name, maia_desktop::mime::Shape::File);
            let known = catalogue.applications();
            let usual = known.default_for(kind, &types).map(|app| app.id.clone());
            for program in known.that_open(kind, &types).into_iter().take(PROGRAMS) {
                let id = program.id.clone();
                let icon = Sign::Named(program.icon.clone());
                let mut item = Item::act(program.name.clone()).behind(Some(icon));
                if usual.as_ref() == Some(&id) {
                    item = item.noted("Usual");
                }
                lines.known(&format!("app:{id}"), item, move |app, _| app.open_by(&id));
            }
        }
        lines
            .rule()
            .offer_named(self, Command::OpenWith, "Other Application…");
        lines
    }

    /// Opens the files that are chosen with the application `id`.
    fn open_by(&mut self, id: &str) {
        let files: Vec<PathBuf> = {
            let tab = self.tab();
            let ids = tab.choice.targets(&tab.view);
            let files = ids
                .iter()
                .filter(|id| tab.item(**id).is_some_and(|item| !item.is_folder()));
            files.filter_map(|id| tab.path_of(*id)).collect()
        };
        self.open_files_by(id, files);
    }

    /// Opens `files` with the application `id`.
    pub(crate) fn open_files_by(&mut self, id: &str, files: Vec<PathBuf>) {
        let applications = self.engines.catalogue.applications();
        let Some(program) = applications.get(id).cloned() else {
            return self.notices.complain("That application is gone");
        };
        if self.settings.tracks_recents() {
            for file in &files {
                self.saved.note_recent(file);
            }
            self.keep_saved();
        }
        let within = self.tab().is_real().then(|| self.tab().path.clone());
        let launcher = std::sync::Arc::clone(&self.engines.launcher);
        self.launching.push(self.engines.errand(move || {
            launcher
                .launch(&program, &files, within.as_deref(), None)
                .err()
        }));
    }

    /// Whether all that is chosen stays at the top of its folder.
    fn is_pinned_to_top(&self) -> bool {
        let tab = self.tab();
        let ids = tab.choice.targets(&tab.view);
        // Few are pinned: when more are chosen than that, some are not.
        !ids.is_empty()
            && ids.len() <= self.saved.pinned.len()
            && ids.iter().all(|id| {
                tab.path_of(*id)
                    .is_some_and(|path| self.saved.pinned.contains(&path))
            })
    }
}
