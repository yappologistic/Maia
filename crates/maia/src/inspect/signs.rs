//! What stands for an item in every view: its small picture, the icon the desktop has for it, or
//! Maia's own sign.

use std::path::Path;
use std::time::SystemTime;

use maia_fs::kind::Kind;
use maia_fs::listing::Item;
use maia_media::thumbnail::Thumbnail;
use maia_ui::{Look, file_sign, folder_sign, icons, style};
use rune::{El, SurfaceFit, Transition};

use super::pictures::time_of;
use crate::app::App;
use crate::list::label_color;
use crate::signs;
use crate::tab::Tab;

/// How large the sign in a row is.
pub const ROW: f32 = 18.0;
/// A picture made less than this many seconds ago fades in; one that was there already is there.
const NEW: f32 = 0.25;

/// The sign of `item` by its type alone.
pub fn plain_sign(look: &Look, item: &Item<'_>, size: f32) -> El {
    if item.is_folder() {
        return folder_sign(look, size, None, None);
    }
    // Its letters repeat what the name says.
    file_sign(look, signs::of_kind(item.kind()), size, signs::word(item)).a11y_hidden()
}

/// The sign of `item`, `size` points high.
pub fn sign_of(app: &App, tab: &Tab, id: u32, item: &Item<'_>, size: f32) -> El {
    let look = &app.look;
    if let Some(sign) = app.sign_of_drive(tab, id, size) {
        return sign;
    }
    let pictures = &app.engines.pictures;
    let path = tab.path_of(id).unwrap_or_default();
    let themed = || {
        let on = app.settings.system_icons;
        on.then(|| pictures.icon_of(&app.engines.catalogue, item, &path, size))
            .flatten()
            .map(|icon| {
                let [wide, high] = [icon.size().0, icon.size().1].map(|side| side as f32);
                let scale = (size / wide.max(high).max(1.0)).min(1.0);
                square(size).justify_center().child(
                    rune::el()
                        .key("icon/theme")
                        .size(wide * scale, high * scale)
                        .pixels(&icon),
                )
            })
    };
    let sign = if item.is_folder() {
        let tint = app.engines.tags.leading(&path);
        let tint = tint.and_then(|tag| label_color(look, &tag));
        // A folder that was given a colour shows it, which no icon of a theme can.
        match themed().filter(|_| tint.is_none()) {
            Some(icon) => icon,
            None => folder_sign(look, size, tint, folder_icon(app, tab, &path)),
        }
    } else {
        match thumbnail(app, tab, item, &path, size) {
            Some(thumbnail) => picture(app, &thumbnail, item.kind(), size),
            _ => themed().unwrap_or_else(|| {
                file_sign(look, signs::of_kind(item.kind()), size, signs::word(item))
            }),
        }
    };
    let sign = if item.is_link() && size > ROW {
        sign.child(link_badge(look, size, item.is_broken()))
    } else {
        sign
    };
    // What it says is in the name and the type.
    sign.a11y_hidden()
}

/// Whether [`sign_of`] draws a picture of the file itself.
pub fn has_picture(app: &App, tab: &Tab, id: u32, item: &Item<'_>, size: f32) -> bool {
    let path = tab.path_of(id).unwrap_or_default();
    !item.is_folder() && thumbnail(app, tab, item, &path, size).is_some()
}

fn thumbnail(app: &App, tab: &Tab, item: &Item<'_>, path: &Path, size: f32) -> Option<Thumbnail> {
    let pictures = &app.engines.pictures;
    (item.special().is_none() && pictures.shows_in(tab.id))
        .then(|| pictures.thumbnail(path, time_of(item.modified()), size))
        .flatten()
}

fn square(size: f32) -> El {
    rune::col().size(size, size).items_center()
}

/// A small picture in a square of `size` points: filling it in rows and when the person wants
/// that, else whole, standing on the lower edge so that the names below it are equally far.
fn picture(app: &App, thumbnail: &Thumbnail, kind: Kind, size: f32) -> El {
    let look = &app.look;
    let pictures = &app.engines.pictures;
    let pixels = pictures.textures.of(thumbnail.id, &thumbnail.pixels);
    let [wide, high] = thumbnail.size.map(|side| side.max(1) as f32);
    let fills = size <= ROW || app.settings.thumb_fill;
    let natural = wide.max(high) / pictures.density();
    // A tiny picture is not blown up to the size of the others.
    let long = size.min(natural.max(size * 0.5));
    let drawn = if fills {
        [size, size]
    } else {
        let scale = long / wide.max(high);
        [(wide * scale).max(2.0), (high * scale).max(2.0)]
    };
    let cut_out = is_cut_out(thumbnail);
    let corner = match size {
        ..=ROW => 3.0,
        ..72.0 => style::TINY,
        _ => style::CONTROL,
    };
    let mut el = rune::el()
        .key(format!("picture/{}", thumbnail.id))
        .size(drawn[0], drawn[1])
        .pixels_fit(&pixels, SurfaceFit::Fill);
    if !cut_out {
        // A hairline keeps a white picture apart from the white sheet it lies on.
        el = el
            .radius(look.corner(corner))
            .border(1.0, look.colors.ink.alpha(0.1));
    }
    if !look.still && thumbnail.made.elapsed().as_secs_f32() < NEW {
        el = el.transition(Transition::opacity()).motion(look.calm());
    }
    if kind == Kind::Video && size >= 56.0 {
        el = el.child(film_badge(size));
    }
    square(size).justify_end().child(el)
}

/// Whether a picture has a clear corner: one cut out of its ground gets no frame.
fn is_cut_out(thumbnail: &Thumbnail) -> bool {
    let pixels = &thumbnail.pixels;
    let (right, bottom) = (pixels.width() - 1, pixels.height() - 1);
    [(0, 0), (right, 0), (0, bottom), (right, bottom)]
        .into_iter()
        .any(|(x, y)| pixels.at(x, y)[3] < 250)
}

impl App {
    /// The folder at `path`, in the colour the person gave it and with its sign when it is one of
    /// the places everyone has.
    pub fn folder_at(&self, path: &Path, size: f32) -> El {
        let tag = self.engines.tags.leading(path);
        let tint = tag.and_then(|tag| label_color(&self.look, &tag));
        let mut places = self.sidebar.places.iter();
        let icon = places
            .find(|place| place.path == path)
            .map(|place| place.icon);
        folder_sign(&self.look, size, tint, icon).a11y_hidden()
    }

    /// The picture of the file at `path` in a square of `size` points, as far as it is there. Ask
    /// for it with [`App::want_over`].
    pub fn picture_of(&self, path: &Path, modified: Option<SystemTime>, size: f32) -> Option<El> {
        let thumbnail = self.engines.pictures.thumbnail(path, modified, size)?;
        let name = path.file_name().unwrap_or_default().as_encoded_bytes();
        let kind = Kind::of(name, false, false);
        let picture = picture(self, &thumbnail, kind, size);
        // It stands beside its words, not over a name.
        Some(picture.justify_center().a11y_hidden())
    }

    /// The picture of the file at `path` so that it covers `size`, as far as it is there. Ask for
    /// it with [`App::want_covers`].
    pub fn cover(
        &self,
        path: &Path,
        modified: Option<SystemTime>,
        [wide, high]: [f32; 2],
        corner: f32,
    ) -> Option<El> {
        let pictures = &self.engines.pictures;
        let thumbnail = pictures.thumbnail(path, modified, wide.max(high))?;
        let pixels = pictures.textures.of(thumbnail.id, &thumbnail.pixels);
        let cover = rune::el()
            .key(format!("cover/{}", thumbnail.id))
            .size(wide, high)
            .radius(corner)
            .pixels_fit(&pixels, SurfaceFit::Fill)
            .a11y_hidden();
        let is_new = !self.look.still && thumbnail.made.elapsed().as_secs_f32() < NEW;
        Some(if is_new {
            cover
                .transition(Transition::opacity())
                .motion(self.look.calm())
        } else {
            cover.transition(Transition::none())
        })
    }
}

/// Says that a picture is one of a film.
fn film_badge(size: f32) -> El {
    let side = (size * 0.24).clamp(16.0, 28.0);
    rune::row()
        .pin(Some(5.0), None, None, Some(5.0))
        .size(side, side)
        .center()
        .radius(side * 0.5)
        .fill(rune::Color::BLACK.alpha(0.55))
        .child(rune::icon(&icons::PLAY, side * 0.52).color(rune::Color::WHITE))
}

/// Says that an item is a link.
fn link_badge(look: &Look, size: f32, broken: bool) -> El {
    let c = &look.colors;
    let side = (size * 0.26).clamp(14.0, 24.0);
    rune::row()
        .pin(None, None, Some(0.0), Some(0.0))
        .size(side, side)
        .center()
        .radius(look.corner(side * 0.3))
        .fill(c.raised)
        .border(1.0, c.edge)
        .child(
            rune::icon(&icons::ARROW_UP_RIGHT, side * 0.66).color(if broken {
                c.danger
            } else {
                c.quiet
            }),
        )
}

/// What stands on a folder everyone has.
fn folder_icon(app: &App, tab: &Tab, path: &Path) -> Option<&'static rune::Icon> {
    if tab.path != app.engines.around.folders.home {
        return None;
    }
    let places = &app.sidebar.places;
    places
        .iter()
        .find(|place| place.path == path)
        .map(|place| place.icon)
}
