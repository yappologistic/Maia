//! What is done to files beyond the everyday: the jobs that are under way and their questions,
//! dragging, archives, pictures, names of many files at once, and what is known of a file.

mod administrator;
mod again;
mod archives;
mod bring;
mod carry;
mod chosen;
mod common;
mod compress;
mod convert;
mod differs;
mod earlier;
mod hand;
mod history;
mod music;
mod naming;
mod password;
mod paths;
mod phone;
mod pictures;
mod places;
mod print;
mod programs;
mod properties;
mod question;
#[cfg(any(test, feature = "pictures"))]
pub mod scenes;
mod send;
mod shelf;
mod sides;
mod tag;
mod transfers;
mod trashed;

pub use carry::{Target, carries, carries_what, lands, lands_in_list, lands_on_item, right_tile};
pub use password::{After, secret_in};
pub use programs::runs;
pub use shelf::{loose as loose_shelf, shelf};
pub use tag::tag_trouble;
pub use transfers::{SEEN_AFTER as JOB_SEEN_AFTER, Transfers, chip, seen as jobs_seen, work_into};
pub use trashed::all_trashed;

pub use bring::{How, Order, Way};
pub use common::{
    NEW_FILE, choose_next_part, name as name_of, names, on_clipboard, sign, to_be_typed, what,
};
use std::path::PathBuf;

use maia_config::Command;
use maia_ops::archive::Format;
use maia_ops::convert::Target as Kind;
use maia_ops::picture::{Size, Turn};
use rune::{SecretInput, Tx};

use crate::app::App;

/// The longer side of a picture that is to fit a screen, in pixels.
const FITS: u32 = 1920;

/// What the window keeps for all this.
#[derive(Default)]
pub struct Files {
    /// The jobs that are over, and how the panel of all jobs stands.
    pub transfers: Transfers,
    /// Files gathered to be put somewhere together.
    pub shelf: shelf::Shelf,
    /// Things on their way into folders whose disks have not answered yet.
    orders: bring::Orders,
    /// Files being dragged.
    carry: Option<carry::Carry>,
    /// Those that were dragged out of the window and may come back.
    away: Option<carry::Carry>,
    /// A press of the right button that may become a drag.
    held: Option<carry::Held>,
    /// Tags on their way to files.
    tagging: Vec<tag::Tagging>,
    /// The locked archive a password was asked for last, and the tab it is in.
    asked: Option<(u64, PathBuf)>,
    /// Takes what is typed as a secret in a dialog that is gone.
    nowhere: SecretInput,
    /// How hard to press when things are compressed: as the last time.
    level: maia_ops::archive::Level,
    /// The line at which something was found in a file last.
    line: Option<(PathBuf, u32)>,
    /// When old things in the trash were looked for.
    sweep: trashed::Sweep,
    trash: trashed::Known,
    /// What was copied or cut, the last first.
    copied: Vec<earlier::Set>,
    /// How often something was copied, or was about to be.
    pub copies: u64,
    /// Changes that are being taken back one after the other.
    steps: Option<history::Steps>,
    /// Two panels being compared.
    sides: Option<sides::Sides>,
}

impl App {
    /// Does `command` when it is one of these.
    pub fn run_more_files(&mut self, command: Command, tx: &mut Tx) -> bool {
        match command {
            Command::Transfers => self.open_transfers(),
            Command::AddToShelf => self.add_to_shelf(),
            Command::ShelfMoveHere => self.shelf_here(Way::Move),
            Command::ShelfCopyHere => self.shelf_here(Way::Copy),
            Command::ClearShelf => self.clear_shelf(),
            Command::ExtractHere => self.extract_here(),
            Command::CompressZip => self.compress(Format::Zip, false, tx),
            Command::CompressTarGz => self.compress(Format::TarGz, false, tx),
            Command::CompressTarXz => self.compress(Format::TarXz, false, tx),
            Command::Compress7z => self.compress(Format::Seven, false, tx),
            Command::CompressLocked => self.compress(Format::Zip, true, tx),
            Command::CopyPath
            | Command::CopyName
            | Command::CopyPathRaw
            | Command::CopyPathRelative => self.copy_paths(command, tx),
            Command::CopyPathLine => self.copy_path_line(),
            Command::Email => self.email(),
            Command::ToggleSharePlace => self.toggle_share_place(),
            Command::OpenInEditor => self.edit_chosen(),
            Command::ShowInSystem => self.show_in_system(),
            Command::SystemProperties => self.system_properties(),
            Command::RunAsAdministrator => self.run_as_administrator(),
            Command::SetWallpaper => self.set_wallpaper(),
            Command::Print => self.print(),
            Command::SendToPhone => self.send_to_phone(),
            Command::CopyToOther => self.send_across(false),
            Command::MoveToOther => self.send_across(true),
            Command::CopyTo => self.send_to(false),
            Command::MoveTo => self.send_to(true),
            Command::PasteEarlier => self.show_earlier(),
            Command::UndoHistory => self.show_history(),
            Command::OpenWith => self.open_with(),
            Command::ConvertJpg => self.convert(Kind::Jpg, tx),
            Command::ConvertPng => self.convert(Kind::Png, tx),
            Command::ConvertWebp => self.convert(Kind::Webp, tx),
            Command::ConvertPdf => self.convert(Kind::PicturePdf, tx),
            Command::ConvertMp3 => self.convert(Kind::Mp3, tx),
            Command::ConvertOpus => self.convert(Kind::Opus, tx),
            Command::ConvertFlac => self.convert(Kind::Flac, tx),
            Command::ConvertMp4 => self.convert(Kind::Mp4, tx),
            Command::ConvertWebm => self.convert(Kind::Webm, tx),
            Command::ConvertSoundMp3 => self.convert(Kind::SoundOnly, tx),
            Command::MergePdfs => self.convert(Kind::MergedPdf, tx),
            Command::SplitPdf => self.convert(Kind::Pages, tx),
            Command::RotateLeft => self.turn_chosen(Turn::Left),
            Command::RotateRight => self.turn_chosen(Turn::Right),
            Command::ResizeHalf => self.resize_pictures(Size::Percent(50.0)),
            Command::ResizeQuarter => self.resize_pictures(Size::Percent(25.0)),
            Command::ResizeFit => self.resize_pictures(Size::AtMost(FITS)),
            Command::ResizeCustom => self.resize_as_typed(tx),
            Command::CropPicture => self.crop_picture(),
            Command::EditTags => self.edit_music(),
            Command::CompareFiles => self.compare_files(),
            Command::ComparePanels => self.compare_panels(),
            Command::SelectDifferences => self.select_differences(),
            Command::SyncPanels => self.sync_panels(),
            Command::BatchRename => self.rename_by_rules(tx),
            Command::Properties => self.show_properties(),
            Command::CreateLink => self.create_links(),
            Command::PinToTop => self.pin_to_top(),
            Command::RestoreTrash => self.restore_chosen(),
            Command::EmptyTrash => self.ask_empty_trash(),
            _ => return false,
        }
        true
    }

    /// Takes in what was on its way for all this. True when there is something new to see.
    pub fn poll_files(&mut self, tx: &mut Tx) -> bool {
        self.jobs_later(tx);
        self.sweep_trash(tx);
        self.know_trash();
        self.poll_carry(tx)
            | self.poll_shelf()
            | self.poll_tagging()
            | self.poll_locked()
            | self.poll_steps()
            | self.poll_sides()
    }
}
