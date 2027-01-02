//! What stands for an item in every view: its small picture, the icon the desktop has for it, or
//! Maia's own sign.

use std::path::Path;
use std::time::SystemTime;

use maia_base::{can, dots, names};
use maia_fs::kind::Kind;
use maia_fs::listing::Item;
use maia_media::icons::{DriveIcon, SystemIcon};
use maia_media::thumbnail::Thumbnail;
use maia_ui::{Look, file_sign, folder_sign, icons, style};
use rune::{El, Pixels, SurfaceFit};

use super::pictures::{Wears, ending, time_of};
use crate::app::App;
use crate::list::label_color;
use crate::place;
use crate::signs;
use crate::tab::Tab;

/// How large the sign in a row is.
pub const ROW: f32 = 18.0;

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
    let on_accent = size <= ROW && is_on_accent(app, tab, id);
    sign_on(app, tab, id, item, size, on_accent)
}

/// The same for a place outside the list, which has no ground of its own for what is chosen.
pub fn sign_apart(app: &App, tab: &Tab, id: u32, item: &Item<'_>, size: f32) -> El {
    sign_on(app, tab, id, item, size, false)
}

fn sign_on(app: &App, tab: &Tab, id: u32, item: &Item<'_>, size: f32, on_accent: bool) -> El {
    let look = &app.look;
    if let Some(sign) = app.sign_of_drive(tab, id, size) {
        return sign;
    }
    let pictures = &app.engines.pictures;
    let path = tab.path_of(id).unwrap_or_default();
    let wears = app.wears();
    let themed = |label| {
        let room = icon_room(look, size);
        let size_and_label = (room, label);
        let icon = pictures.icon_of(wears, &app.engines.catalogue, item, &path, size_and_label)?;
        Some(icon_in(&icon, size, room, pictures.density()))
    };
    let thumbnail = (!item.is_folder())
        .then(|| small_picture(app, tab, item, &path, size))
        .flatten();
    if thumbnail.is_none() {
        let room = icon_room(look, size);
        if let Some(icon) = pictures.icon_of_link(wears, item, &path, room) {
            return icon_in(&icon, size, room, pictures.density()).a11y_hidden();
        }
    }
    let sign = if item.is_folder() {
        let tag = app.engines.tags.leading(&path);
        let tint = tag.as_ref().and_then(|tag| label_color(look, tag));
        let label = tag.and_then(|tag| maia_fs::tags::label(&tag));
        // A folder that was given a colour shows it, which no icon of a theme can. The Finder has
        // its own way.
        let can_show = tint.is_none() || matches!(wears, Wears::Finder { .. });
        if let Some(icon) = can_show.then(|| themed(label)).flatten() {
            let sheet = app.shows_sheet(item, &path, size);
            icon.children(sheet.then(|| sheet_in(size)))
        } else {
            // The usual one is in the accent, and would not be seen on it.
            let tint = tint.or(on_accent.then_some(look.colors.on_selected));
            folder_sign(look, size, tint, folder_icon(app, tab, &path))
        }
    } else {
        match thumbnail {
            Some(page) if app.shows_page(&item.text(), size) => page_sign(app, &page, size),
            Some(thumbnail) => picture(app, &thumbnail, item.kind(), size),
            _ => themed(None).unwrap_or_else(|| {
                if on_accent {
                    let sign = rune::icon(signs::of_kind(item.kind()).icon, size);
                    return sign.color(look.colors.on_selected);
                }
                file_sign(look, signs::of_kind(item.kind()), size, signs::word(item))
            }),
        }
    };
    let badge = (item.is_link() && matches!(wears, Wears::Finder { .. }))
        .then(|| app.system_sign(&SystemIcon::Link, size))
        .flatten();
    let sign = match badge {
        // It is as large as the icon and lies over it.
        Some(badge) => sign.child(badge.pin(Some(0.0), None, None, Some(0.0))),
        None if item.is_link() && size > ROW => {
            sign.child(link_badge(look, size, item.is_broken()))
        }
        None => sign,
    };
    // What it says is in the name and the type.
    sign.a11y_hidden()
}

/// Whether the item `id` lies on the accent, on which the colours of the kinds are not seen: what is
/// chosen does in the style of macOS, in the list that has the keyboard.
fn is_on_accent(app: &App, tab: &Tab, id: u32) -> bool {
    app.look.is_mac()
        && tab.choice.marks.has(id)
        && app.tab().id == tab.id
        && app.list_has_keys(app.panels.active())
}

/// The small picture of an item for a square of `size` points, as far as it is there: also of a
/// folder, where the list asks for those.
pub fn thumbnail(app: &App, tab: &Tab, id: u32, item: &Item<'_>, size: f32) -> Option<Thumbnail> {
    // The page of a text is an icon with room around it, and no picture.
    let is_page = app.engines.pictures.thumbnails.has_page(&item.text());
    let path = tab.path_of(id).filter(|_| !is_page)?;
    small_picture(app, tab, item, &path, size)
}

fn small_picture(
    app: &App,
    tab: &Tab,
    item: &Item<'_>,
    path: &Path,
    size: f32,
) -> Option<Thumbnail> {
    let pictures = &app.engines.pictures;
    let name = item.text();
    // One that was made for the style of macOS stays there.
    let is_shown = !pictures.thumbnails.has_page(&name) || app.shows_page(&name, size);
    (is_shown && item.special().is_none() && pictures.shows_in(tab.id))
        .then(|| pictures.thumbnail(path, time_of(item.modified()), size))
        .flatten()
}

fn square(size: f32) -> El {
    rune::col().size(size, size).items_center()
}

/// What Finder leaves free at each side of a square of `size` points for a small picture, as
/// measured in macOS 26 from 40 to 192 points.
fn mac_free(size: f32) -> f32 {
    let part = if size <= 96.0 { 8.0 } else { 7.0 };
    size * part / 128.0
}

/// How large a picture of these sides is in a square of `size` points in the style of macOS: whole,
/// and a tiny one as large as the others, as Finder has it.
fn mac_drawn([wide, high]: [f32; 2], size: f32, density: f32) -> [f32; 2] {
    let free = mac_free(size);
    let scale = (size - free * 2.0) / wide.max(high);
    [wide, high].map(|side| ((side * scale * density).round() / density).max(1.0))
}

/// How large a small picture is drawn in the middle of a square of `size` points in the style of
/// macOS.
pub fn mac_sheet(app: &App, thumbnail: &Thumbnail, size: f32) -> [f32; 2] {
    if size > ROW && app.settings.thumb_fill {
        return [size - mac_free(size) * 2.0; 2];
    }
    let sides = thumbnail.size.map(|side| side.max(1) as f32);
    mac_drawn(sides, size, app.engines.pictures.density())
}

/// A small picture as Finder has it: a white sheet with a light line in it and a shadow, in the
/// middle of its square.
fn mac_picture(app: &App, thumbnail: &Thumbnail, kind: Kind, size: f32) -> El {
    let (look, pictures) = (&app.look, &app.engines.pictures);
    let [wide, high] = mac_sheet(app, thumbnail, size);
    let pixels = pictures.textures.of(thumbnail.id, &thumbnail.pixels);
    // In rows there is no more of a shadow than a line.
    let [corner, down, blur] = match size {
        ..=ROW => [1.0, 0.5, 0.0],
        ..=64.0 => [size / 16.0, size / 64.0, size / 16.0],
        _ => [4.5, size / 64.0, size * 3.0 / 64.0],
    };
    // It lies over the picture, which would hide a border.
    let line = rune::el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(look.corner(corner))
        .continuous_corners()
        .border(1.0, rune::Color::WHITE.alpha(0.25))
        .inert();
    let sheet = rune::el()
        .key(format!("picture/{}", thumbnail.id))
        .size(wide, high)
        .fill(rune::Color::WHITE)
        .pixels_fit(&pixels, SurfaceFit::Fill)
        .radius(look.corner(corner))
        .continuous_corners()
        .shadow(down, blur, rune::Color::BLACK.alpha(0.28));
    let badge = (kind == Kind::Video && size >= 56.0).then(|| film_badge(size));
    square(size)
        .justify_center()
        .child(sheet.child(line).children(badge))
}

/// The first page of a text in place of its icon. The sheet, its shadow and what is free around them
/// are in the picture, as in any icon of the Finder.
fn page_sign(app: &App, page: &Thumbnail, size: f32) -> El {
    let pixels = app.engines.pictures.textures.of(page.id, &page.pixels);
    let sheet = rune::el().key(format!("page/{}", page.id));
    square(size).child(sheet.size(size, size).pixels_fit(&pixels, SurfaceFit::Fill))
}

/// A small picture in a square of `size` points: filling it in rows and when the person wants
/// that, else whole, standing on the lower edge so that the names below it are equally far.
fn picture(app: &App, thumbnail: &Thumbnail, kind: Kind, size: f32) -> El {
    let look = &app.look;
    if look.is_mac() {
        return mac_picture(app, thumbnail, kind, size);
    }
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
    if kind == Kind::Video && size >= 56.0 {
        el = el.child(film_badge(size));
    }
    square(size).justify_end().child(el)
}

/// An icon in the middle of a square of `size` points, fitted into `room` of them.
fn icon_in(icon: &Pixels, size: f32, room: f32, density: f32) -> El {
    let sides = [icon.size().0, icon.size().1].map(|side| side as f32);
    let [wide, high] = icon_shown(sides, room, density);
    let icon = rune::el().key("icon/theme").size(wide, high).pixels(icon);
    square(size).justify_center().child(icon)
}

/// The sheet of paper that looks out of a folder with something in it, over its icon in a square of
/// `size` points. macOS has no such icon to give away: this is where its sheet is, which is narrower
/// in the drawing for rows.
fn sheet_in(size: f32) -> El {
    let part = |of_256: f32| size * of_256 / 256.0;
    let [aside, top, high, round] = if size <= ROW {
        [32.0, 48.0, 16.0, 6.0]
    } else {
        [19.0, 59.0, 9.0, 4.0]
    }
    .map(part);
    rune::el()
        .pin(Some(aside), Some(top), Some(aside), None)
        .h(high)
        .corners([round, round, 0.0, 0.0])
        .fill(rune::Color::WHITE)
}

/// How large an icon of `sides` pixels is shown in a square of `room` points, `density` pixels to
/// a point. One that has nearly as many as the square is shown pixel for pixel, or it would be
/// blurred.
fn icon_shown(sides: [f32; 2], room: f32, density: f32) -> [f32; 2] {
    let long = sides[0].max(sides[1]).max(1.0);
    let scale = if dots::fills(long, room * density) {
        1.0 / density
    } else {
        (room / long).min(1.0)
    };
    sides.map(|side| side * scale)
}

/// The room that an icon of the system is fitted into where a sign is `size` points high. All of
/// the window is drawn larger in the manner of Windows, which in rows would be too much for the
/// size that icons have there. They stay as large as in Maia's own look.
fn icon_room(look: &Look, size: f32) -> f32 {
    if size <= ROW {
        size / look.style.scale()
    } else {
        size
    }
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
    /// What the system shows for a drive, where that is wanted and there.
    pub fn system_drive(&self, drive: DriveIcon, size: f32) -> Option<El> {
        self.system_sign(&SystemIcon::Drive(drive), size)
    }

    /// What stands for the place at `path` in a row of places, whose sign is `icon`, in the manner
    /// of Windows: the icon that the system has for it where that is wanted and there, else the
    /// sign in a colour of its own. `None` in Maia's own style, and for what is no folder.
    pub fn place_sign(&self, path: &Path, icon: &'static rune::Icon, size: f32) -> Option<El> {
        let look = &self.look;
        if !look.is_windows() {
            return None;
        }
        let is_folder = icon.name == icons::FOLDER.name;
        let hue = signs::of_place(icon);
        let own = if place::is_computer(path) {
            Some(SystemIcon::Computer)
        } else if self.bin_at(path).is_some() {
            Some(SystemIcon::Bin)
        } else if path == self.engines.around.folders.home {
            // The one for the folder of a person says nothing of a home.
            None
        } else if is_folder {
            Some(SystemIcon::Folder)
        } else {
            let known = self.engines.pictures.known_at(path);
            known.map(SystemIcon::Place)
        };
        if let Some(own) = own.and_then(|own| self.system_sign(&own, size)) {
            return Some(own);
        }
        if is_folder {
            return Some(folder_sign(look, size, None, None).a11y_hidden());
        }
        if self.has_system_signs() && icon.name == icons::HOUSE.name {
            return Some(signs::house(&look.colors, size));
        }
        hue.map(|hue| rune::icon(icon, size).color(look.colors.either(hue)))
    }

    /// The folder or drive at `path` as Finder draws it, in the style of macOS. Until its own icon is
    /// there it has that of any folder, or Maia's. `None` for what is neither.
    pub fn path_sign(&self, path: &Path, size: f32) -> Option<El> {
        if !self.look.is_mac() || place::is_drawn(path) || place::unmounted(path).is_some() {
            return None;
        }
        let drive = self.volume_at(path);
        let usual = match drive {
            _ if self.bin_at(path).is_some() => SystemIcon::Bin,
            Some(drive) => SystemIcon::Drive(drive.system_icon()?),
            None => SystemIcon::Folder,
        };
        let own = SystemIcon::Own(path.to_owned(), None);
        let known = self.engines.pictures.known_at(path);
        let icon = self.system_sign(&own, size);
        let icon = icon.or_else(|| self.system_sign(&SystemIcon::Place(known?), size));
        let icon = icon.or_else(|| self.system_sign(&usual, size));
        Some(icon.unwrap_or_else(|| match drive {
            Some(drive) => maia_ui::drive_sign(&self.look, size, drive.icon()).a11y_hidden(),
            None => self.folder_at(path, size),
        }))
    }

    /// What Finder shows for the file or folder at `path` where it is not in a list, in the style of
    /// macOS. `None` in any other, for a folder whose label is a colour here, and for a file until
    /// its icon is there.
    pub fn finder_sign(&self, path: &Path, folder: bool, size: f32) -> Option<El> {
        if folder {
            let is_plain = self.engines.tags.leading(path).is_none();
            return self.path_sign(path, size).filter(|_| is_plain);
        }
        self.look.is_mac().then_some(())?;
        let own = self.system_sign(
            &SystemIcon::Kind(ending(&names::shown(path.file_name()?))),
            size,
        );
        own.or_else(|| self.system_sign(&SystemIcon::Kind(String::new()), size))
    }

    /// What stands for the Timeline beside places with icons of the system, which has none for it.
    pub fn timeline_sign(&self, size: f32) -> Option<El> {
        let is_beside = self.look.is_windows() && self.has_system_signs();
        is_beside.then(|| signs::clock(&self.look.colors, size))
    }

    /// Whether places have the icons of the system.
    fn has_system_signs(&self) -> bool {
        can::OWN_LOOK && self.settings.system_icons
    }

    /// Whose icons files, folders and drives have in the window as it is.
    pub fn wears(&self) -> Wears {
        Wears::of(&self.settings, self.look.colors.dark)
    }

    /// The icon that the system has for `asked`, where those are wanted and it is there.
    fn system_sign(&self, asked: &SystemIcon, size: f32) -> Option<El> {
        let pictures = &self.engines.pictures;
        let room = icon_room(&self.look, size);
        let icon = pictures.icon_worn(self.wears(), asked, room)?;
        Some(icon_in(&icon, size, room, pictures.density()).a11y_hidden())
    }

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
        let name = path.file_name().unwrap_or_default();
        if self
            .engines
            .pictures
            .thumbnails
            .has_page(&names::shown(name))
        {
            let is_shown = self.shows_page(&names::shown(name), size);
            return is_shown.then(|| page_sign(self, &thumbnail, size).a11y_hidden());
        }
        let name = name.as_encoded_bytes();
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
        Some(cover)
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

#[cfg(test)]
mod tests {
    use maia_media::icons::pixels_for;
    use maia_ui::Style;

    use super::*;

    /// The sides in pixels that Finder draws them with, at two dots to a point.
    #[test]
    fn a_picture_is_as_large_as_in_finder_and_never_cut() {
        for (sides, size, finder) in [
            ([640.0, 420.0], 16.0, [28.0, 18.0]),
            ([420.0, 640.0], 16.0, [18.0, 28.0]),
            ([640.0, 420.0], 64.0, [112.0, 74.0]),
            ([420.0, 640.0], 64.0, [74.0, 112.0]),
            ([1600.0, 300.0], 64.0, [112.0, 21.0]),
            ([24.0, 24.0], 64.0, [112.0, 112.0]),
            ([420.0, 640.0], 80.0, [92.0, 140.0]),
            ([420.0, 640.0], 128.0, [150.0, 228.0]),
        ] {
            let drawn = mac_drawn(sides, size, 2.0).map(|side| side * 2.0);
            assert_eq!(drawn, finder, "{sides:?} at {size}");
        }
    }

    #[test]
    fn icons_in_rows_are_shown_pixel_for_pixel_at_every_scale() {
        for style in [Style::Own, Style::Windows] {
            let look = Look {
                style,
                ..Look::new(maia_theme::by_id("Day").colors())
            };
            // The sizes that a system has where a small icon is 16 points high.
            for (scale, sizes) in [
                (1.0, [16, 32, 48, 256]),
                (1.25, [20, 40, 60, 256]),
                (1.5, [24, 48, 72, 256]),
                (2.0, [32, 64, 96, 256]),
            ] {
                let density = scale * style.scale();
                let room = icon_room(&look, ROW);
                let taken = dots::best(&sizes, pixels_for(room * density)).unwrap();
                assert_eq!(taken, 0, "{style:?} {scale}");
                let side = sizes[taken] as f32;
                let [wide, high] = icon_shown([side; 2], room, density);
                assert!((wide * density - side).abs() < 0.01, "{style:?} {scale}");
                assert_eq!(wide, high);
            }
        }
    }
}
