//! The preview of films and music, which play in it.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use maia_base::time;
use maia_media::facts::dimensions;
use maia_media::media::Player;
use maia_media::preview::{Answer, Media};
use maia_media::thumbnail::Wanted;
use maia_ui::{IconButton, Item, icons, line, style, words};
use rune::{Align, Drag, El, Key, KeyEvent, Phase, Pixels, Tx};

use super::facts::Fact;
use super::show::{Place, Show};
use super::wait::{Wait, said};
use crate::app::App;
use crate::keys;
use crate::panels::Id;
use crate::popup::Lines;

/// The height of the row with the buttons.
const ROW: f32 = 44.0;
/// Seconds that a key goes on or back.
const STEP: f64 = 5.0;
/// How often the place in the film is drawn anew while it plays.
const TICK: Duration = Duration::from_millis(250);
/// The width of its pictures in pixels: more would only cost, beside a list.
const WIDTH: u32 = 960;
/// The largest side of the cover of music, in points.
const COVER: f32 = 220.0;

/// What is known of a file once it was looked at.
struct Known {
    size: Option<[u32; 2]>,
    has_sound: bool,
    duration: f64,
    title: Option<String>,
    from: Vec<String>,
    codecs: Vec<String>,
}

/// How it stands now.
#[derive(Clone, Copy, Default)]
struct Now {
    position: f64,
    is_playing: bool,
    is_muted: bool,
}

/// A film or a piece of music.
pub struct Film {
    path: Arc<Path>,
    modified: Option<SystemTime>,
    media: Box<Media>,
    wait: Wait,
    known: Option<Known>,
    is_lost: bool,
    now: Now,
    /// The clock when the preview was drawn last.
    clock: f64,
    /// Its pictures, one after the other in the same place.
    screen: Pixels,
    has_picture: bool,
    has_asked: bool,
}

impl Film {
    /// Of the file at `path`.
    pub fn new(media: Box<Media>, path: &Path) -> Self {
        Self {
            path: Arc::from(path),
            modified: path.metadata().ok().and_then(|about| about.modified().ok()),
            media,
            wait: Wait::new(),
            known: None,
            is_lost: false,
            now: Now::default(),
            clock: 0.0,
            screen: Pixels::new(),
            has_picture: false,
            has_asked: false,
        }
    }

    /// Lets the player do something, once it is there.
    fn with(&mut self, deed: impl FnOnce(&mut Player)) {
        if let Answer::Ready((_, player)) = self.media.get(WIDTH) {
            deed(player);
            self.now = Now {
                position: player.position(),
                is_playing: player.is_playing(),
                is_muted: player.is_muted(),
            };
        }
    }

    fn go_on(&mut self, by: f64) {
        self.with(|player| player.seek((player.position() + by).max(0.0)));
    }

    fn toggle(&mut self) {
        self.with(Player::toggle);
    }

    fn mute(&mut self) {
        self.with(|player| player.set_muted(!player.is_muted()));
    }

    /// What is seen of it: the film, its first picture, or the cover of the music.
    fn picture(&self, app: &App, known: &Known, room: [f32; 2]) -> El {
        let pictures = &app.engines.pictures;
        let c = &app.look.colors;
        let still = pictures.thumbnail(&self.path, self.modified, COVER * 2.0);
        let texture = still
            .as_ref()
            .map(|still| pictures.textures.of(still.id, &still.pixels));
        let is_film = known.size.is_some();
        let (size, pixels) = match (known.size, still) {
            (Some(size), _) if self.has_picture => (size, Some(self.screen.clone())),
            (Some(size), _) => (size, texture),
            (None, Some(still)) => (still.size, texture),
            (None, None) => {
                let side = room[0].min(room[1]).clamp(24.0, 160.0);
                return rune::col()
                    .size(side, side)
                    .center()
                    .radius(app.look.corner(12.0))
                    .fill(c.raised)
                    .border(1.0, c.line)
                    .shadow(4.0, 16.0, c.shadow)
                    .child(rune::icon(&icons::MUSIC, side * 0.36).color(c.quiet));
            }
        };
        let [w, h] = size.map(|side| side.max(1) as f32);
        let most = if is_film { f32::INFINITY } else { COVER };
        let scale = (room[0] / w).min(room[1] / h).min(most / w.max(h));
        let el = rune::el().size(w * scale, h * scale);
        let el = if is_film {
            el.fill(rune::Color::BLACK)
        } else {
            let corner = app.look.corner(12.0);
            el.radius(corner)
                .clip_rounded(corner)
                .shadow(4.0, 16.0, c.shadow)
        };
        match pixels {
            Some(pixels) => el.pixels_fit(&pixels, rune::SurfaceFit::Fill),
            None => el,
        }
    }

    fn controls(&self, app: &App, at: Place, known: &Known) -> El {
        let look = &app.look;
        let c = &look.colors;
        let id = at.panel;
        let button = |name: &str, icon, label: &str, keys: &str, deed: fn(&mut Self)| {
            IconButton::new(look, at.key(name), icon, label)
                .keys(vec![keys.to_owned()])
                .size(30.0)
                .on_press(move |app: &mut App, _: &mut Tx| {
                    if let Some(film) = app.inspect.show_as::<Self>(id) {
                        deed(film);
                    }
                })
                .el()
        };
        let (icon, label) = if self.now.is_playing {
            (&icons::PAUSE, "Pause")
        } else {
            (&icons::PLAY, "Play")
        };
        let play = button("play", icon, label, "Space", Self::toggle);
        let mute = known.has_sound.then(|| {
            let (icon, label) = if self.now.is_muted {
                (&icons::VOLUME_X, "Turn the sound on")
            } else {
                (&icons::VOLUME_2, "Mute")
            };
            button("sound", icon, label, "M", Self::mute)
        });
        let clock = |seconds: f64| time::length(seconds.max(0.0) as u64);
        let times = format!("{} / {}", clock(self.now.position), clock(known.duration));
        rune::row()
            .size(at.size[0], ROW)
            .px(8.0)
            .gap(8.0)
            .items_center()
            .child(play)
            .child(self.slide(app, at, known.duration))
            .children((at.size[0] > 260.0).then(|| line(times, style::META, c.quiet)))
            .children(mute)
    }

    /// Where one is, which can be dragged.
    fn slide(&self, app: &App, at: Place, duration: f64) -> El {
        let look = &app.look;
        let c = &look.colors;
        let id = at.panel;
        let share = if duration > 0.0 {
            (self.now.position / duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let line = |color, share: f32| {
            let line = rune::el().h(4.0).radius(look.corner(2.0)).fill(color);
            line.flex_basis(0.0).grow(share.max(0.0001))
        };
        let knob = rune::el()
            .size(12.0, 12.0)
            .radius(look.corner(6.0))
            .fill(c.accent);
        rune::row()
            .key(at.key("place"))
            .grow(1.0)
            .min_w(0.0)
            .h(24.0)
            .items_center()
            .role("slider")
            .label("Place in it")
            .range_value(self.now.position, 0.0, duration.max(0.1))
            .on_drag(move |app: &mut App, drag: &mut Drag, tx: &mut Tx| {
                if drag.phase == Phase::Up || drag.w <= 0.0 {
                    return;
                }
                if let Some(film) = app.inspect.show_as::<Self>(id) {
                    let share = f64::from((drag.x / drag.w).clamp(0.0, 1.0));
                    film.with(|player| player.seek(share * player.duration()));
                    tx.instant();
                }
            })
            .child(line(c.accent, share))
            .child(knob)
            .child(line(c.press, 1.0 - share))
    }

    fn take(&mut self) -> bool {
        match self.media.get(WIDTH) {
            Answer::Waiting => return false,
            Answer::Lost => self.is_lost = true,
            Answer::Ready((probe, _)) => {
                let from = [probe.artist.clone(), probe.album.clone()];
                let sound = probe.video.map(|_| probe.audio_codec.clone());
                let codecs = [Some(probe.codec.clone()), sound];
                let codecs = codecs.into_iter().flatten();
                self.known = Some(Known {
                    size: probe.video,
                    has_sound: probe.audio,
                    duration: probe.duration,
                    title: probe.title.clone(),
                    from: from.into_iter().flatten().collect(),
                    codecs: codecs.filter(|codec| !codec.is_empty()).collect(),
                });
            }
        }
        true
    }

    /// Asks for what is shown until it plays.
    fn ask(&mut self, app: &App, at: Id) {
        let serial = app.inspect.now(at).map(|now| now.serial);
        if let Some(serial) = serial.filter(|_| !self.has_asked) {
            let pictures = &app.engines.pictures;
            let wanted = Wanted {
                path: Arc::clone(&self.path),
                modified: self.modified,
                side: pictures.side(COVER * 2.0),
            };
            pictures.thumbnails.show(serial, vec![wanted]);
            self.has_asked = true;
        }
    }
}

impl Show for Film {
    fn view(&self, app: &App, at: Place) -> El {
        let c = &app.look.colors;
        let [wide, high] = at.size;
        if self.is_lost {
            return said(app, at.size, "This file cannot be played");
        }
        let Some(known) = &self.known else {
            return self.wait.el(app, at.size, "");
        };
        let room = [wide, (high - ROW).max(0.0)];
        let is_film = known.size.is_some();
        let has_words = !is_film && room[1] > 120.0;
        let told = has_words.then(|| {
            let of = |text: &str, font, ink| {
                let text = (!text.is_empty()).then(|| text.to_owned());
                text.map(|text| words(text, font, ink).align(Align::Center))
            };
            rune::col()
                .gap(4.0)
                .px(24.0)
                .items_center()
                .children(of(
                    known.title.as_deref().unwrap_or(""),
                    style::TITLE,
                    c.ink,
                ))
                .children(of(&known.from.join(" · "), style::TEXT, c.quiet))
        });
        let for_picture = if is_film {
            room
        } else {
            let below = if has_words { 96.0 } else { 16.0 };
            [(room[0] - 48.0).max(0.0), (room[1] - below).max(24.0)]
        };
        let id = at.panel;
        let stage = rune::col()
            .key(at.key("stage"))
            .size(room[0], room[1])
            .center()
            .gap(16.0)
            .fill(if is_film { c.desk } else { c.sheet })
            .clip_soft(0.0)
            // The button below does the same for the keyboard.
            .on_press(move |app: &mut App, _: &mut Tx| {
                if let Some(film) = app.inspect.show_as::<Self>(id) {
                    film.toggle();
                }
            })
            .tab_index(-1)
            .a11y_hidden()
            .child(self.picture(app, known, for_picture));
        rune::col()
            .size(wide, high)
            .child(stage.children(told))
            .child(self.controls(app, at, known))
    }

    fn facts(&self, _: &App) -> Vec<Fact> {
        let Some(known) = &self.known else {
            return Vec::new();
        };
        let mut facts = Vec::new();
        if known.duration > 0.0 {
            facts.push(Fact::new("Duration", time::length(known.duration as u64)));
        }
        if let Some(size) = known.size {
            facts.push(Fact::new("Resolution", dimensions(size)));
        }
        if !known.codecs.is_empty() {
            facts.push(Fact::new("Codecs", known.codecs.join(", ")));
        }
        facts
    }

    fn menu(&self, _: &App, id: Id, lines: &mut Lines) {
        let mut line = |label: &str, keys: &str, deed: fn(&mut Self)| {
            let item = Item::act(label).keyed(vec![keys.to_owned()]);
            lines.line(item, move |app: &mut App, _| {
                if let Some(film) = app.inspect.show_as::<Self>(id) {
                    deed(film);
                }
            });
        };
        let play = if self.now.is_playing { "Pause" } else { "Play" };
        line(play, "Space", Self::toggle);
        line("Go Back 5 Seconds", "←", |film| film.go_on(-STEP));
        line("Go On 5 Seconds", "→", |film| film.go_on(STEP));
        let sound = if self.now.is_muted {
            "Turn the Sound On"
        } else {
            "Mute"
        };
        line(sound, "M", Self::mute);
    }

    fn key(&mut self, app: &mut App, _: Id, event: &KeyEvent, _: &mut Tx) -> bool {
        if !keys::plain(event.mods) {
            return false;
        }
        match &event.key {
            Key::Left => self.go_on(-STEP),
            Key::Right => self.go_on(STEP),
            Key::Home => self.with(|player| player.seek(0.0)),
            Key::Escape => app.inspect.focus = None,
            Key::Text(typed) if typed == " " || typed == "k" => self.toggle(),
            Key::Text(typed) if typed == "m" => self.mute(),
            _ => return false,
        }
        true
    }

    fn poll(&mut self, app: &mut App, at: Id) -> bool {
        self.ask(app, at);
        if self.known.is_none() && !self.is_lost {
            return self.take() || self.wait.poll(app, at);
        }
        if !self.now.is_playing {
            return false;
        }
        let mut frame = None;
        self.with(|player| frame = player.frame());
        if let Some(frame) = frame {
            self.screen
                .set_shared(frame.width(), frame.height(), Arc::clone(frame.rgba()));
            if !std::mem::replace(&mut self.has_picture, true) {
                return true;
            }
        }
        if self.now.is_playing {
            app.inspect.wake(at, TICK);
        }
        // Its pictures are drawn without this: only the clock and the buttons are drawn anew.
        let is_later = (self.now.position - self.clock).abs() >= TICK.as_secs_f64() * 0.9;
        if is_later {
            self.clock = self.now.position;
        }
        is_later || !self.now.is_playing
    }

    #[cfg(any(test, feature = "pictures"))]
    fn is_busy(&mut self) -> bool {
        self.known.is_none() && !self.is_lost
    }
}
