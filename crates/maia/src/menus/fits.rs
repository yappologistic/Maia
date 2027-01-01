//! Whether a command has something to do with what is chosen and where it is.

use maia_config::Command;
use maia_desktop::send::print;
use maia_desktop::wallpaper;
use maia_fs::kind::Kind;
use maia_fs::listing::Item;
use maia_ops::convert;

use super::chosen::{Chosen, Where, extension};
use crate::app::App;
use crate::tab::Tab;

/// Programs and scripts that Windows starts with the rights of an administrator.
const RAISED: [&str; 5] = ["exe", "com", "bat", "cmd", "msc"];

impl App {
    /// Whether `command` fits the place and what is chosen there. What a command needs besides,
    /// a program or a repository, its own area knows.
    pub fn fits(&self, command: Command) -> bool {
        let place = self.place();
        self.fits_tabs(command)
            .or_else(|| self.fits_git(command))
            .or_else(|| self.fits_place(command, place))
            .or_else(|| fits_chosen(self, command, place))
            .unwrap_or_else(|| self.fits_files(command, self.tab()))
    }

    /// Whether `command` fits what is chosen in `tab`, in whichever panel that is: for the few that
    /// each panel has a button for. True for all others.
    pub(crate) fn fits_files(&self, command: Command, tab: &Tab) -> bool {
        match command {
            Command::Copy | Command::Trash | Command::DeletePermanent => tab.has_targets(),
            Command::Rename => tab.has_targets() || tab.found().is_some(),
            Command::Cut | Command::Duplicate => tab.is_real() && tab.has_targets(),
            Command::RestoreTrash => self.place_of(tab) == Where::Trash && tab.has_targets(),
            _ => true,
        }
    }

    fn fits_tabs(&self, command: Command) -> Option<bool> {
        let panel = self.panels.now();
        let (front, tabs) = (panel.front(), panel.tabs());
        let pinned = |at: usize| tabs.get(at).map(|tab| tab.pinned);
        Some(match command {
            // Pinned tabs stand together: one does not leave them.
            Command::MoveTabLeft => front > 0 && pinned(front - 1) == pinned(front),
            Command::MoveTabRight => pinned(front + 1) == pinned(front),
            Command::CopyToOther
            | Command::MoveToOther
            | Command::ComparePanels
            | Command::SelectDifferences
            | Command::SyncPanels => self.panels.count() > 1,
            Command::InspectorLineNumbers
            | Command::InspectorWrap
            | Command::InspectorSource
            | Command::InspectorBlame
            | Command::InspectorFollow
            | Command::InspectorMinimap
            | Command::FindInPreview => panel.inspector,
            Command::LoadLayout | Command::DeleteLayout => !self.saved.layouts.is_empty(),
            Command::GoToMark => !self.saved.marks.is_empty(),
            _ => return None,
        })
    }

    fn fits_place(&self, command: Command, place: Where) -> Option<bool> {
        let tab = self.tab();
        let listed = !matches!(place, Where::Computer | Where::Page);
        Some(match command {
            Command::GroupDeleted | Command::GroupOriginal => place == Where::Trash,
            Command::GroupItems
            | Command::GroupUsage
            | Command::GroupName
            | Command::GroupType
            | Command::GroupDate
            | Command::GroupCreated
            | Command::GroupAccessed
            | Command::GroupSize
            | Command::GroupTag
            | Command::GroupTaken
            | Command::GroupOrigin => listed && (!tab.is_tree() || self.look.is_mac()),
            Command::GroupFree
            | Command::GroupFs
            | Command::GroupFull
            | Command::SortFullAsc
            | Command::SortFullDesc => place == Where::Computer,
            Command::SortTags
            | Command::SortTaken
            | Command::SortDimensions
            | Command::SortDuration
            | Command::SortColour => listed,
            Command::SaveSmart => {
                matches!(place, Where::Folder)
                    && tab.smart.is_none()
                    && !tab.filter.text.trim().is_empty()
            }
            Command::ZoomIn | Command::ZoomOut => tab.mode().has_sizes(),
            Command::TidyFolder => place == Where::Folder && tab.smart.is_none(),
            Command::CodeSearch
            | Command::FindTodos
            | Command::RunTask
            | Command::QuickOpen
            | Command::CleanBuilds
            | Command::FindDuplicates
            | Command::SpaceUsed
            | Command::ViewPictures
            | Command::ViewCalendar
            | Command::OpenTerminal
            | Command::ToggleFlatten => tab.is_real(),
            Command::PasteEarlier => tab.is_real() && self.has_earlier(),
            Command::ShelfMoveHere | Command::ShelfCopyHere => {
                tab.is_real() && tab.smart.is_none() && !self.files.shelf.is_empty()
            }
            Command::SetMark | Command::SavedView | Command::SubfolderMenu => {
                tab.archive.is_none() && place != Where::Page
            }
            _ => return None,
        })
    }
}

fn fits_chosen(app: &App, command: Command, place: Where) -> Option<bool> {
    let tab = app.tab();
    let chosen = || Chosen::of(tab);
    let real = tab.is_real();
    // Things in the trash are put back before anything is done with them.
    let kept = real && place != Where::Trash;
    let pictures = || kept && chosen().converts_as() == Some(convert::Kind::Picture);
    let converts = |kind| kept && chosen().converts_as() == Some(kind);
    Some(match command {
        Command::SendToPhone | Command::MoveTo | Command::WhatsUsing | Command::CopyCodeBlocks => {
            real && app.has_targets()
        }
        // The folder itself, when nothing in it is chosen.
        Command::OpenInEditor => real,
        Command::ShowInSystem | Command::SystemProperties => app.for_the_system().is_some(),
        Command::BatchRename => (kept || tab.archive.is_some()) && app.has_targets(),
        Command::AddToShelf
        | Command::CreateLink
        | Command::PinToTop
        | Command::CompressZip
        | Command::CompressTarGz
        | Command::CompressTarXz
        | Command::Compress7z
        | Command::CompressLocked => kept && app.has_targets(),
        Command::CopyTo => (real || tab.archive.is_some()) && app.has_targets(),
        // A name that ends like a program is all the menu goes by: what is at the path is looked at
        // when it is started.
        Command::RunAsAdministrator => {
            kept && chosen().one().is_some_and(|one| {
                let ending = extension(one);
                !one.is_folder() && RAISED.contains(&ending.as_str())
            })
        }
        Command::OpenWith => real && chosen().any(|one| !one.is_folder()),
        Command::ExtractHere => {
            tab.archive.is_some() || real && chosen().any(|one| one.kind() == Kind::Archive)
        }
        // It opens the preview when there is none.
        Command::EditInPreview => {
            app.panels.now().inspector || real && chosen().one().is_some_and(|one| !one.is_folder())
        }
        Command::OpenLinkTarget => real && chosen().one().is_some_and(Item::is_link),
        Command::Email => kept && chosen().is_files(),
        Command::Print => {
            let types = app.engines.catalogue.types();
            kept && chosen().all(|one| !one.is_folder() && print::is_printable(&types, &one.text()))
        }
        Command::RotateLeft
        | Command::RotateRight
        | Command::ResizeHalf
        | Command::ResizeQuarter
        | Command::ResizeFit
        | Command::ResizeCustom
        | Command::ConvertJpg
        | Command::ConvertPng
        | Command::ConvertWebp
        | Command::ConvertPdf => pictures(),
        Command::CropPicture => pictures() && chosen().count == 1,
        Command::ConvertMp3 | Command::ConvertOpus | Command::ConvertFlac => {
            converts(convert::Kind::Sound)
        }
        Command::ConvertMp4 | Command::ConvertWebm | Command::ConvertSoundMp3 => {
            converts(convert::Kind::Video)
        }
        Command::MergePdfs => converts(convert::Kind::Pdf) && chosen().count > 1,
        Command::SplitPdf => converts(convert::Kind::Pdf) && chosen().count == 1,
        Command::EditTags => kept && chosen().all(|one| one.kind() == Kind::Audio),
        Command::SetWallpaper => {
            let chosen = chosen();
            let file = chosen.one_file().filter(|_| kept);
            file.is_some_and(|one| wallpaper::is_wallpaper(&extension(one)))
        }
        Command::CompareFiles => real && chosen().count == 2 && chosen().is_files(),
        Command::PreviousVersions => kept && chosen().one_file().is_some(),
        Command::GitIgnoreExt => kept && chosen().is_one_extension(),
        Command::CopyWebLink | Command::OpenWebLink | Command::GitIgnore => kept,
        _ => return None,
    })
}
