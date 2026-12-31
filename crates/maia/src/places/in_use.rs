//! Which programs keep a drive from being taken away.

use std::path::PathBuf;

use maia_base::Wake;
use maia_desktop::drives::{Act, Drive};
use maia_find::holders::{Holders, Row, What};
use maia_ui::{Button, Dialog as Sheet, Kind, Look, icons, line, spinner, style, words};
use rune::{Cx, El, Tx};

use crate::app::App;
use crate::dialog::{Dialog, News};

/// Programs that are named; the others are counted.
const NAMED: usize = 6;

/// Says what is in the way of `act`.
pub(super) struct InUse {
    drive: Drive,
    act: Act,
    holders: Holders,
    looked: bool,
}

impl InUse {
    pub(super) fn new(drive: Drive, act: Act, folders: Vec<PathBuf>, wake: Wake) -> Self {
        Self {
            drive,
            act,
            holders: Holders::start(What::Paths(folders), wake),
            looked: false,
        }
    }
}

fn row(look: &Look, row: &Row) -> Option<El> {
    let c = &look.colors;
    let process = row.process.as_ref()?;
    let hold = row
        .hold
        .as_ref()
        .map(maia_find::holders::Hold::text)
        .unwrap_or_default();
    Some(
        rune::row()
            .w_full()
            .gap(8.0)
            .items_baseline()
            .child(line(process.name.clone(), style::LABEL, c.ink).truncate())
            .child(
                line(hold, style::TEXT, c.quiet)
                    .truncate_middle()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            )
            .child(line(process.pid.to_string(), style::META, c.quiet)),
    )
}

impl Dialog for InUse {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let c = &look.colors;
        let count = self.holders.count();
        let rows = (0..count.min(NAMED)).filter_map(|at| row(look, self.holders.row(at)?));
        let mut body: Vec<El> = rows.collect();
        if count > NAMED {
            let more = format!("and {} more", count - NAMED);
            body.push(line(more, style::TEXT, c.quiet));
        }
        if !self.looked {
            body.push(
                rune::row()
                    .gap(8.0)
                    .items_center()
                    .child(spinner(look, 14.0, c.quiet))
                    .child(line("Looking for what uses it", style::TEXT, c.quiet)),
            );
        } else if count == 0 {
            body.push(words(self.holders.empty_note(), style::TEXT, c.quiet));
        }
        Sheet::new(
            look,
            "in-use",
            format!("“{}” is in use", self.drive.title()),
        )
        .icon(&icons::HARD_DRIVE)
        .about(match self.act {
            Act::Eject => "It can be taken out once these programs are done with it.",
            Act::Format(..) => "It can be formatted once these programs are done with it.",
            _ => "It can be unmounted once these programs are done with it.",
        })
        .width(440.0)
        .alert()
        .body(body)
        .foot([
            Button::new(look, "in-use/no", "Cancel")
                .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                .el(),
            Button::new(look, "in-use/again", "Try Again")
                .kind(Kind::Main)
                .on_press(|app: &mut App, _: &mut Tx| {
                    let again = app
                        .dialog_as::<Self>()
                        .map(|it| (it.drive.clone(), it.act.clone()));
                    app.close_dialog();
                    match again {
                        // Nothing is erased without being asked anew.
                        Some((drive, Act::Format(..))) => app.ask_format(&drive.device),
                        Some((drive, act)) => app.drive_begins(&drive, &act, None),
                        None => {}
                    }
                })
                .el()
                .autofocus(),
        ])
        .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn poll(&mut self, _: &mut App, _: &mut Tx) -> News {
        if self.holders.poll() {
            self.looked = true;
            return News::Some;
        }
        News::None
    }
}
