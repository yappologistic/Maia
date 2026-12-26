//! The preview of a font: lines written with it.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use maia_media::Pixels;
use maia_media::font::{self, Sheet};
use maia_media::preview::{Answer, Later};
use maia_ui::{Button, Kind, icons, line, style};
use rune::{El, KeyEvent, ScrollPos, ScrollSpec, Tx};

use super::facts::Fact;
use super::page::scroll_key;
use super::show::{Place, Show};
use super::wait::{Wait, said};
use crate::app::App;
use crate::panels::Id;

/// Room at the sides.
const PAD: f32 = 18.0;

/// A font.
pub struct Font {
    path: PathBuf,
    coming: Later<Result<Sheet, String>>,
    wait: Wait,
    is_there: bool,
    /// The lines, with the numbers their pictures are known by.
    lines: Vec<(u64, Pixels)>,
    facts: Vec<Fact>,
    family: String,
    wrong: Option<String>,
    is_installed: bool,
    installing: Option<Receiver<Result<Option<PathBuf>, String>>>,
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
            lines: Vec::new(),
            facts: Vec::new(),
            family: String::new(),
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
                let names = &sheet.names;
                self.family.clone_from(&names.family);
                let rows = [
                    ("Family", names.family.clone()),
                    ("Style", names.style.clone()),
                    ("Version", names.version.clone()),
                    ("Glyphs", maia_base::say::number(u64::from(names.glyphs))),
                ];
                let rows = rows.into_iter().filter(|(_, value)| !value.is_empty());
                self.facts = rows.map(|(name, value)| Fact::new(name, value)).collect();
                self.is_installed = sheet.installed;
                let lines = sheet.lines.iter().filter_map(|(_, line)| line.pixels());
                self.lines = lines.map(|line| (maia_media::number(), line)).collect();
            }
        }
        self.is_there = true;
        true
    }

    fn can_install(&self) -> bool {
        let end = self.path.extension().and_then(|end| end.to_str());
        self.is_there && self.wrong.is_none() && end.is_some_and(font::can_install)
    }

    fn install(&mut self, app: &App) {
        if self.is_installed || self.installing.is_some() {
            return;
        }
        let around = &app.engines.around;
        let (path, tools) = (self.path.clone(), around.tools.clone());
        let fonts = around.folders.data.join("fonts");
        let install = move || font::install(&path, &fonts, &tools);
        self.installing = Some(app.engines.long_errand(install));
    }

    fn poll_install(&mut self, app: &mut App) -> bool {
        let Some(answer) = self.installing.as_ref().map(Receiver::try_recv) else {
            return false;
        };
        match answer {
            Err(TryRecvError::Empty) => return false,
            Ok(Ok(_)) => {
                self.is_installed = true;
                app.notices.say(format!("Installed {}", self.family));
            }
            Ok(Err(why)) => {
                let what = format!("Couldn't install {}: {why}", self.family);
                app.notices.complain(what);
            }
            Err(TryRecvError::Disconnected) => {}
        }
        self.installing = None;
        true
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
        let pictures = &app.engines.pictures;
        let density = pictures.density();
        let lines = self.lines.iter().map(|(id, pixels)| {
            let size = [pixels.width(), pixels.height()].map(|side| side as f32 / density);
            rune::el()
                .size(size[0], size[1])
                .pixels(&pictures.textures.of(*id, pixels))
                .pixels_tint(app.look.colors.ink)
        });
        let id = at.panel;
        rune::col()
            .key(at.key("scroll"))
            .size(wide, high)
            .scroll(ScrollSpec::default())
            .px(PAD)
            .py(14.0)
            .gap(10.0)
            .role("img")
            .label("Lines written with this font")
            .on_scroll_offset_state(move |app: &mut App, pos, tx| {
                if let Some(font) = app.inspect.show_as::<Self>(id) {
                    font.at = pos;
                }
                tx.live_only();
            })
            .children(lines)
    }

    fn bar(&self, app: &App, at: Place) -> Vec<El> {
        let look = &app.look;
        let id = at.panel;
        if !self.can_install() {
            return Vec::new();
        }
        let gap = rune::el().grow(1.0);
        if self.is_installed {
            let check = rune::icon(&icons::CHECK, 14.0).color(look.colors.good);
            let words = line("Installed", style::META, look.colors.quiet);
            let both = rune::row().gap(6.0).mr(6.0).items_center();
            return vec![gap, both.child(check).child(words)];
        }
        let button = Button::new(look, at.key("install"), "Install")
            .kind(Kind::Plain)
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
        vec![gap, button]
    }

    fn facts(&self, _: &App) -> Vec<Fact> {
        self.facts.clone()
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
