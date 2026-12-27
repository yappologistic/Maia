//! The README of a folder, on a card below its files.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::SystemTime;

use maia_config::Command;
use maia_fs::listing::Item;
use maia_text::readme;
use maia_ui::{Button, IconButton, Kind, hairline, icons, line, style};
use rune::{Cursor, Drag, El, Phase, ScrollSpec, Tx};

use super::page::Document;
use super::pictures::time_of;
use crate::app::App;
use crate::menus::Where;
use crate::panel::Panel;
use crate::panels::Id;

/// The least a card and the list above it are high, and the least width of both.
const LEAST: [f32; 2] = [96.0, 200.0];
const NARROWEST: f32 = 300.0;
/// The height of a card that nobody made higher or lower, and its part of the room at most.
const USUAL: f32 = 220.0;
const SHARE: f32 = 0.4;
/// The height of its line with the name.
const HEAD: f32 = 34.0;
/// The room at the sides of its text.
const PAD: f32 = 18.0;
/// Text wider than this is hard to read.
const WIDEST: f32 = 760.0;

/// The README of what one panel lists.
pub struct Readme {
    /// The list it was looked for in: the tab, and its version then.
    of: (u64, u64),
    file: Option<(PathBuf, Option<SystemTime>)>,
    document: Option<Arc<Document>>,
    reading: Option<Receiver<Option<Document>>>,
    /// What its pictures are asked for by.
    serial: u64,
    /// As high as there is room for.
    is_large: bool,
    /// How high all of it is, once it was drawn.
    whole: Option<f32>,
}

impl App {
    /// The README among the files that the panel `id` lists, when its card is wanted.
    fn readme_of(&self, id: Id) -> Option<(PathBuf, Option<SystemTime>)> {
        let tab = self.tab_of(id)?;
        let is_plain = !tab.hides_list() && tab.is_real() && tab.smart.is_none() && !tab.flat;
        if !is_plain || self.saved.readme_hidden.contains(&tab.path) {
            return None;
        }
        // Its own files only, whatever is unfolded or found below it.
        let mut files: Vec<(u32, PathBuf)> = Vec::new();
        for id in 0..tab.listing.end() {
            let is_near = |item: &Item<'_>| {
                // Most names are told apart by their first letter.
                matches!(item.name().first(), Some(b'r' | b'R'))
                    && !item.is_folder()
                    && item.special().is_none()
                    && item.folder().as_os_str().is_empty()
            };
            if tab.item(id).as_ref().is_some_and(is_near)
                && let Some(path) = tab.path_of(id)
            {
                files.push((id, path));
            }
        }
        let names = files.iter().filter_map(|(_, path)| path.file_name());
        let (id, path) = files.get(readme::find(names)?)?;
        let modified = tab.item(*id).and_then(|item| time_of(item.modified()));
        Some((path.clone(), modified))
    }

    /// Has the README of every folder that is listed read. True when one is to be drawn anew.
    pub(super) fn poll_readmes(&mut self) -> bool {
        let mut changed = false;
        let panels: Vec<(Id, (u64, u64))> = self
            .panels
            .iter()
            .map(|panel| (panel.id, (panel.tab().id, panel.tab().version)))
            .collect();
        let on = self.settings.show_readme;
        let thumbnails = &self.engines.pictures.thumbnails;
        self.inspect.readmes.retain(|id, readme| {
            let stays = on && panels.iter().any(|(panel, _)| panel == id);
            if !stays {
                thumbnails.show(readme.serial, Vec::new());
                changed = true;
            }
            stays
        });
        if !on {
            return changed;
        }
        for (id, of) in panels {
            let known = self.inspect.readmes.get(&id);
            if known.is_none_or(|readme| readme.of != of) {
                let file = self.readme_of(id).filter(|_| self.place() != Where::Trash);
                changed |= self.read_readme(id, of, file);
            }
            changed |= self.take_readme(id);
        }
        changed
    }

    /// Begins to read `file` when it is not what the panel `id` shows already.
    fn read_readme(
        &mut self,
        id: Id,
        of: (u64, u64),
        file: Option<(PathBuf, Option<SystemTime>)>,
    ) -> bool {
        if let Some(known) = self.inspect.readmes.get_mut(&id)
            && known.file == file
        {
            known.of = of;
            return false;
        }
        let reading = file.clone().map(|(path, _)| {
            self.engines
                .errand(move || Some(Document::new(readme::read(&path)?, &path)))
        });
        let serial = self.number();
        let old = self.inspect.readmes.remove(&id);
        if let Some(old) = &old {
            let thumbnails = &self.engines.pictures.thumbnails;
            thumbnails.show(old.serial, Vec::new());
        }
        let path = file.as_ref().map(|(path, _)| path);
        // One that changed is shown as it was until it is read.
        let same = old.filter(|old| path.is_some() && old.file.as_ref().map(|it| &it.0) == path);
        self.inspect.readmes.insert(
            id,
            Readme {
                of,
                file,
                is_large: same.as_ref().is_some_and(|old| old.is_large),
                whole: same.as_ref().and_then(|old| old.whole),
                document: same.and_then(|old| old.document),
                reading,
                serial,
            },
        );
        true
    }

    fn take_readme(&mut self, id: Id) -> bool {
        let Some(readme) = self.inspect.readmes.get_mut(&id) else {
            return false;
        };
        let polled = readme.document.as_ref().is_some_and(|it| it.poll());
        let answer = match readme.reading.as_ref().map(Receiver::try_recv) {
            None | Some(Err(TryRecvError::Empty)) => return polled,
            Some(answer) => answer.ok().flatten(),
        };
        readme.reading = None;
        readme.document = answer.map(Arc::new);
        let wants = readme.document.clone().map(|it| (it, readme.serial));
        if let Some((document, serial)) = wants {
            document.want_pictures(self, serial);
        }
        true
    }

    /// Whether one is still being read.
    #[cfg(any(test, feature = "pictures"))]
    pub(super) fn reads_readme(&self) -> bool {
        let mut readmes = self.inspect.readmes.values();
        readmes.any(|readme| readme.reading.is_some())
    }

    /// How high the card of `panel` is in a room of this size, nothing without one. One file is
    /// not shown twice, on the card and in the preview.
    fn readme_height(&self, panel: &Panel, room: [f32; 2]) -> Option<f32> {
        let readme = self.inspect.readmes.get(&panel.id)?;
        let (path, _) = readme.file.as_ref().filter(|_| readme.document.is_some())?;
        let beside = self.inspect.of(panel.id).filter(|_| panel.inspector);
        if beside.is_some_and(|it| it.is_about(path)) {
            return None;
        }
        let most = room[1] - LEAST[1];
        if room[0] < NARROWEST || most < LEAST[0] {
            return None;
        }
        let wanted = if readme.is_large {
            most
        } else if self.settings.readme_height > 0.0 {
            self.settings.readme_height
        } else {
            USUAL.min(room[1] * SHARE)
        };
        let whole = readme.whole.unwrap_or(most);
        Some(wanted.clamp(LEAST[0], most).min(whole).round())
    }
}

/// The card with the README of what `panel` lists, and its height. `room` is for the list and it.
pub fn card(app: &App, panel: &Panel, room: [f32; 2]) -> Option<(El, f32)> {
    let id = panel.id;
    let high = app.readme_height(panel, room)?;
    let readme = app.inspect.readmes.get(&id)?;
    // The preview shows it already, and all of it.
    let shown = app.inspect.now(id).filter(|_| panel.inspector);
    if shown.map(|now| &now.subject.path) == readme.file.as_ref().map(|(path, _)| path) {
        return None;
    }
    let document = readme.document.as_ref()?;
    let look = &app.look;
    let column = (room[0] - 2.0 * PAD).min(WIDEST);
    let rest = document.is_cut().then(|| {
        let path = readme.file.as_ref().map(|(path, _)| path.clone());
        Button::new(look, format!("readme/{id}/open"), "Open the Whole File")
            .kind(Kind::Quiet)
            .on_press(move |app: &mut App, _: &mut Tx| {
                app.open_files(path.clone().into_iter().collect());
            })
            .el()
    });
    let body = rune::col()
        .key(format!("readme/{id}/scroll"))
        .size(room[0], high - HEAD - 2.0)
        .scroll(ScrollSpec::default())
        .role("document")
        .label("README")
        .selection_group(true)
        .child(
            rune::col()
                .w_full()
                .px(PAD)
                .pb(14.0)
                .gap(12.0)
                .on_layout(move |app: &mut App, [_, _, _, high]: [f32; 4]| {
                    if let Some(readme) = app.inspect.readmes.get_mut(&id) {
                        readme.whole = Some(high + HEAD + 2.0);
                    }
                })
                .child(document.el(app, &format!("readme/{id}/page"), 13.0, column))
                .children(rest),
        );
    let card = rune::col()
        .key(format!("readme/{id}"))
        .role("region")
        .label("README of this folder")
        .size(room[0], high)
        .fill(look.colors.sheet)
        .clip_soft(0.0)
        .child(hairline(look))
        .child(head(app, id, readme, room[0]))
        .child(body)
        .child(hairline(look))
        .child(handle(app, id, room, high));
    Some((card, high))
}

/// The name of the file, and the buttons for all of the card.
fn head(app: &App, id: Id, readme: &Readme, wide: f32) -> El {
    let look = &app.look;
    let c = &look.colors;
    let name = readme.file.as_ref().map(|(path, _)| app.name_of_path(path));
    let is_large = readme.is_large;
    let (icon, says) = if is_large {
        (&icons::MINIMIZE_2, "Show less")
    } else {
        (&icons::MAXIMIZE_2, "Show all")
    };
    rune::row()
        .size(wide, HEAD)
        .pl(PAD)
        .pr(8.0)
        .gap(8.0)
        .items_center()
        .child(rune::icon(&icons::BOOK_OPEN, 14.0).color(c.quiet))
        .child(
            line(name.unwrap_or_default(), style::META, c.quiet)
                .truncate()
                .grow(1.0)
                .min_w(0.0)
                .shrink(),
        )
        .child(
            IconButton::new(look, format!("readme/{id}/size"), icon, says)
                .size(24.0)
                .on_press(move |app: &mut App, _: &mut Tx| {
                    if let Some(readme) = app.inspect.readmes.get_mut(&id) {
                        readme.is_large = !readme.is_large;
                    }
                })
                .el(),
        )
        .child(
            IconButton::new(
                look,
                format!("readme/{id}/hide"),
                &icons::X,
                "Hide this folder's README",
            )
            .size(24.0)
            .on_press(move |app: &mut App, _: &mut Tx| app.hide_readme(id))
            .el(),
        )
}

/// The upper edge of the card, which makes it higher and lower.
fn handle(app: &App, id: Id, room: [f32; 2], high: f32) -> El {
    let lit = rune::el()
        .pin(Some(0.0), Some(0.0), None, None)
        .size(room[0], 3.0)
        .fill(app.look.colors.accent)
        .group_opacity(0.0, 1.0);
    rune::el()
        .key(format!("readme/{id}/edge"))
        .pin(Some(0.0), Some(0.0), None, None)
        .size(room[0], 7.0)
        .cursor(Cursor::ResizeRow)
        .preserve_focus_on_press(true)
        .hover_group()
        .on_double_press(|app: &mut App, _: &mut Tx| app.size_readme(0.0))
        .on_drag(
            move |app: &mut App, drag: &mut Drag, tx: &mut Tx| match drag.phase {
                Phase::Down => drag.data = high,
                Phase::Move => {
                    if let Some(readme) = app.inspect.readmes.get_mut(&id) {
                        readme.is_large = false;
                    }
                    let most = (room[1] - LEAST[1]).max(LEAST[0]);
                    app.settings.readme_height = (drag.data - drag.dy).clamp(LEAST[0], most);
                    tx.instant();
                }
                Phase::Up => app.size_readme(app.settings.readme_height),
            },
        )
        .child(lit)
}

impl App {
    /// Keeps how high the card is, 0 being as high as it usually is.
    fn size_readme(&mut self, high: f32) {
        self.settings.readme_height = high.round();
        self.keep_settings();
    }

    /// Hides the card of the folder in the panel `id` for good.
    fn hide_readme(&mut self, id: Id) {
        let Some(path) = self.tab_of(id).map(|tab| tab.path.clone()) else {
            return;
        };
        self.saved.hide_readme(&path);
        self.keep_saved();
        if let Some(readme) = self.inspect.readmes.get_mut(&id) {
            readme.file = None;
            readme.document = None;
        }
        self.notices.offer(
            "This folder's README is hidden",
            "Hide All",
            Command::ToggleReadme,
        );
    }

    /// Turns the cards on or off. On shows also those that were hidden.
    pub(crate) fn toggle_readme(&mut self) {
        self.settings.show_readme = !self.settings.show_readme;
        if self.settings.show_readme && !self.saved.readme_hidden.is_empty() {
            self.saved.readme_hidden.clear();
            self.keep_saved();
        }
        self.inspect.readmes.clear();
        self.keep_settings();
    }
}
