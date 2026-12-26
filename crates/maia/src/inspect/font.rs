//! The preview of a font: lines written with it.

use std::path::{Path, PathBuf};
use std::sync::mpsc::TryRecvError;

use maia_base::say;
use maia_media::Pixels;
use maia_media::font::{self, Line, Names, Sheet};
use maia_media::preview::{Answer, Later};
use maia_ui::{Button, icons, line, style};
use rune::{El, KeyEvent, ScrollPos, ScrollSpec, Tx};

use super::facts::Fact;
use super::paper::scroll_key;
use super::show::{Place, Show};
use super::wait::{Wait, said};
use crate::app::App;
use crate::panels::Id;
use crate::writes::Written;

/// Room at the sides.
const PAD: f32 = 18.0;
/// The room for the sizes beside the lines.
const SIZES: f32 = 16.0;
/// Over how much a line that is too long fades.
const FADE: f32 = 32.0;

/// A font.
pub struct Font {
    path: PathBuf,
    coming: Later<Result<Sheet, String>>,
    wait: Wait,
    is_there: bool,
    /// The family written in itself, and the number of that picture.
    title: Option<(u64, Pixels)>,
    /// The lines with their sizes in points, and the numbers of their pictures.
    lines: Vec<(f32, u64, Pixels)>,
    names: Names,
    wrong: Option<String>,
    is_installed: bool,
    installing: Option<Written<Result<Option<PathBuf>, String>>>,
    at: ScrollPos,
}

impl Font {
    /// Of the file at `path`, which is being read.
    pub fn new(coming: Later<Result<Sheet, String>>, path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            coming,
            wait: Wait::new(),
            is_there: false,
            title: None,
            lines: Vec::new(),
            names: Names::default(),
            wrong: None,
            is_installed: false,
            installing: None,
            at: ScrollPos::default(),
        }
    }

    fn take(&mut self) -> bool {
        match self.coming.get() {
            Answer::Waiting => return false,
            Answer::Lost => self.wrong = Some("This font cannot be read".to_owned()),
            Answer::Ready(Err(why)) => self.wrong = Some(why.clone()),
            Answer::Ready(Ok(sheet)) => {
                self.names = sheet.names.clone();
                self.is_installed = sheet.installed;
                let title = sheet.title.as_ref().and_then(Line::pixels);
                self.title = title.map(|title| (maia_media::number(), title));
                let lines = sheet
                    .lines
                    .iter()
                    .filter_map(|(size, line)| Some((*size, maia_media::number(), line.pixels()?)));
                self.lines = lines.collect();
            }
        }
        self.is_there = true;
        true
    }

    /// The folder it can be installed in.
    fn folder(&self, app: &App) -> Option<PathBuf> {
        let end = self.path.extension()?.to_str()?;
        if !self.is_there || self.wrong.is_some() || !font::can_install(end) {
            return None;
        }
        let folders = &app.engines.around.folders;
        font::folder(&folders.home, &folders.data)
    }

    fn install(&mut self, app: &App) {
        if self.is_installed || self.installing.is_some() {
            return;
        }
        let Some(fonts) = self.folder(app) else {
            return;
        };
        let (path, tools) = (self.path.clone(), app.engines.around.tools.clone());
        let install = move || font::install(&path, &fonts, &tools);
        let doing = format!("Installing {}", self.names.family);
        self.installing = Some(app.engines.write(doing, install));
    }

    fn poll_install(&mut self, app: &mut App) -> bool {
        let Some(answer) = self.installing.as_ref().map(Written::try_recv) else {
            return false;
        };
        match answer {
            Err(TryRecvError::Empty) => return false,
            Ok(Ok(_)) => {
                self.is_installed = true;
                app.notices.say(format!("Installed {}", self.names.family));
            }
            Ok(Err(why)) => {
                let what = format!("Couldn't install {}: {why}", self.names.family);
                app.notices.complain(what);
            }
            Err(TryRecvError::Disconnected) => {}
        }
        self.installing = None;
        true
    }
}

impl Font {
    /// The button that installs it, or that it is.
    fn offer(&self, app: &App, at: Place) -> Option<El> {
        self.folder(app)?;
        let look = &app.look;
        let id = at.panel;
        let row = rune::row().pt(4.0).h(34.0).gap(6.0).items_center();
        if self.is_installed {
            let check = rune::icon(&icons::CHECK, 14.0).color(look.colors.good);
            let words = line("Installed", style::META, look.colors.quiet);
            return Some(row.child(check).child(words));
        }
        let button = Button::new(look, at.key("install"), "Install")
            .icon(&icons::DOWNLOAD)
            .help("Copy it into your fonts folder, for every app", Vec::new())
            .busy(self.installing.is_some())
            .on_press(move |app: &mut App, _: &mut Tx| {
                app.with_show(id, |show, app| {
                    if let Some(font) = show.as_a_mut::<Self>() {
                        font.install(app);
                    }
                });
            })
            .el();
        Some(row.child(button))
    }
}

impl Show for Font {
    fn view(&self, app: &App, at: Place) -> El {
        let [wide, high] = at.size;
        if !self.is_there {
            return self.wait.el(app, at.size, "");
        }
        if let Some(why) = &self.wrong {
            return said(app, at.size, why);
        }
        let look = &app.look;
        let c = &look.colors;
        let pictures = &app.engines.pictures;
        let density = pictures.density();
        // What does not fit goes out of sight softly, and is no smaller for that.
        let written = |id: u64, pixels: &Pixels, room: f32| {
            let size = [pixels.width(), pixels.height()].map(|side| side as f32 / density);
            let el = rune::el()
                .size(size[0], size[1])
                .pixels(&pictures.textures.of(id, pixels))
                .pixels_tint(c.ink);
            if size[0] <= room {
                return el;
            }
            rune::row()
                .size(room, size[1])
                .clip_soft(0.0)
                .mask_fade_x(0.0, (FADE / room.max(FADE)).min(1.0))
                .child(el)
        };
        let room = (wide - 2.0 * PAD).max(1.0);
        let lines = self.lines.iter().map(|(size, id, pixels)| {
            let label = line(format!("{size:.0}"), style::META, c.faint);
            rune::row()
                .gap(12.0)
                .items_center()
                .child(rune::row().w(SIZES).justify_end().child(label))
                .child(written(*id, pixels, room - SIZES - 12.0))
        });
        let names = &self.names;
        let glyphs = say::count(names.glyphs.into(), "glyph", "glyphs");
        let version = Some(&names.version).filter(|version| !version.is_empty());
        let version = version.map(|version| format!("version {version}"));
        let about = [Some(names.style.clone()), version, Some(glyphs)];
        let about: Vec<String> = about.into_iter().flatten().collect();
        let about = about.iter().filter(|part| !part.is_empty());
        let about: Vec<&str> = about.map(String::as_str).collect();
        let title = match &self.title {
            Some((id, title)) => written(*id, title, room),
            None => line(names.family.clone(), style::TITLE, c.ink).truncate(),
        };
        let head = rune::col()
            .gap(6.0)
            .pb(16.0)
            .child(title.role("img").label(names.family.clone()))
            .child(line(about.join(" · "), style::META, c.quiet).truncate())
            .children(self.offer(app, at));
        let id = at.panel;
        rune::col()
            .key(at.key("scroll"))
            .size(wide, high)
            .scroll(ScrollSpec::default())
            .px(PAD)
            .py(16.0)
            .gap(10.0)
            .role("group")
            .label("Lines written with this font")
            .on_scroll_offset_state(move |app: &mut App, pos, tx| {
                if let Some(font) = app.inspect.show_as::<Self>(id) {
                    font.at = pos;
                }
                tx.live_only();
            })
            .child(head)
            .children(lines)
    }

    fn facts(&self, _: &App) -> Vec<Fact> {
        let names = &self.names;
        let rows = [
            ("Family", names.family.clone()),
            ("Style", names.style.clone()),
            ("Version", names.version.clone()),
            ("Glyphs", say::number(u64::from(names.glyphs))),
        ];
        let rows = rows.into_iter().filter(|(_, value)| !value.is_empty());
        rows.map(|(name, value)| Fact::new(name, value)).collect()
    }

    fn key(&mut self, app: &mut App, at: Id, event: &KeyEvent, tx: &mut Tx) -> bool {
        scroll_key(event, &app.key_in_show(at, "scroll"), self.at, 40.0, tx)
    }

    fn poll(&mut self, app: &mut App, at: Id) -> bool {
        if !self.is_there {
            return self.take() || self.wait.poll(app, at);
        }
        self.poll_install(app)
    }

    #[cfg(any(test, feature = "pictures"))]
    fn is_busy(&mut self) -> bool {
        !self.is_there || self.installing.is_some()
    }
}
