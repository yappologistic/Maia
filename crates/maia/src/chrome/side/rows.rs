//! The rows of the sidebar.

use maia_base::say;
use maia_desktop::drives::Drive;
use maia_desktop::network;
use maia_theme::Inks;
use maia_ui::{IconButton, Look, dot, found, icons, line, spinner, style};
use rune::{Color, Current, Drag, El, Icon, Phase, Tx};

use crate::app::App;
use crate::files::{self, Target};
use crate::find;
use crate::list::label_color;
use crate::place;
use crate::places::computer::room_meter;
use crate::places::menu::way_out;
use crate::places::share_sign;
use crate::places::volumes::Volume;
use crate::sidebar::Mark;
use crate::sidebar::Moving;
use crate::sidebar::parts::{About, Goal, Open, Spot, about_share};

/// How high a row is, and one with a second line, before the size of the text is counted in.
const ROW: f32 = 30.0;
const TALL: f32 = 44.0;
/// What is between two rows.
const GAP: f32 = 1.0;
/// How large the sign of a row is.
const SIGN: f32 = 16.0;
/// The same in the style of macOS, as Finder has them, with its rows of the middle size: how high a
/// row is, the room of its sign and how large that is, its corner, and what is between the
/// sidebar's edge and the rows.
const MAC_ROW: f32 = 32.0;
const MAC_ROOM: f32 = 18.0;
const MAC_SIGN: f32 = 20.5;
const MAC_CORNER: f32 = 8.0;
pub(super) const BESIDE: f32 = 10.0;

/// How large the sign of a row is in `look`.
fn sign_size(look: &Look) -> f32 {
    if look.is_mac() { MAC_SIGN } else { SIGN }
}

/// How high a row with one line is, and what is between two.
fn step(look: &Look) -> [f32; 2] {
    if look.is_mac() {
        [(MAC_ROW * look.room).round(), 0.0]
    } else {
        [(ROW * look.room).round(), GAP]
    }
}
/// A sidebar narrower than this says "203 GB" where others say "203 GB free".
const WORDY: f32 = 200.0;

/// What sets one row apart from others.
struct Dress {
    sign: El,
    /// What is there now but not of use yet, or no longer.
    faint: bool,
    /// Under the name, and in words.
    second: Option<El>,
    about: String,
    /// After the name.
    end: Option<El>,
    help: String,
}

impl Dress {
    fn new(sign: El) -> Self {
        Self {
            sign,
            faint: false,
            second: None,
            about: String::new(),
            end: None,
            help: String::new(),
        }
    }
}

/// The row of `spot` in a sidebar that is `wide`, lit when one is `here`.
pub(super) fn row(app: &App, spot: &Spot<'_>, here: bool, wide: f32) -> El {
    let look = &app.look;
    let dress = match &spot.about {
        About::Folder(icon) => Dress {
            help: match &spot.goal {
                Goal::Path(path) if !place::is_drawn(path) => app.short(path),
                _ => String::new(),
            },
            ..Dress::new(place_sign(app, &spot.goal, icon, here))
        },
        About::Mark(_, mark) => bookmark(app, spot, *mark, here),
        About::Timeline => Dress {
            help: "Files changed in the last month, anywhere in your home folder".into(),
            ..Dress::new(place_sign(app, &spot.goal, &icons::CLOCK, here))
        },
        About::Drive(volume) => drive(app, volume, here, wide),
        About::Share(place) => share(app, place, here),
        About::Smart(smart) => Dress {
            help: find::summary(app, smart),
            ..Dress::new(sign(look, &icons::FOLDER_SEARCH, here))
        },
        About::Tag(tag) => tagged(app, tag, here),
    };
    let el = dressed(app, spot, dress, here);
    let el = match &spot.about {
        About::Mark(at, _) => moves(app, el, *at),
        _ => el,
    };
    match &spot.goal {
        Goal::Tag(tag) => files::lands(app, el, Target::Tag(tag.clone())),
        Goal::Path(path) | Goal::Mark(path) if place::unmounted(path).is_none() => {
            files::lands(app, el, Target::Folder(path.clone()))
        }
        Goal::Share(network::Place {
            folder: Some(folder),
            ..
        }) => files::lands(app, el, Target::Folder(folder.clone())),
        _ => el,
    }
}

fn dressed(app: &App, spot: &Spot<'_>, dress: Dress, here: bool) -> El {
    let look = &app.look;
    let c = &look.colors;
    let high = if dress.second.is_some() {
        (TALL * look.room).round()
    } else {
        step(look)[0]
    };
    let mut inks = c.inks(false);
    if look.is_mac() {
        inks.name = mac_ink(look);
    }
    if dress.faint {
        inks.name = c.quiet;
    }
    let words = named(look, spot, inks, here, dress.end).children(dress.second);
    let mark = look.accent_bar().filter(|_| here);
    let mark = mark.map(|mark| look.follows(mark, "side"));
    let mut row = rune::row()
        .key(spot.key.clone())
        .h(high)
        .w_full()
        .px(10.0)
        .gap(if look.is_mac() { 8.0 } else { 10.0 })
        .items_center()
        .radius(look.corner(if look.is_mac() {
            MAC_CORNER
        } else {
            style::CONTROL
        }))
        .hover_group()
        .role("link")
        .label(spot.name.clone())
        .children(mark)
        .child(dress.sign)
        .child(words);
    if here {
        row = row.current(Current::Page);
    }
    if !dress.about.is_empty() {
        row = row.a11y_value(dress.about);
    }
    if !dress.help.is_empty() {
        row = look.helped(row, dress.help);
    }
    // While its menu is open it is plain which row that is about.
    let popup = app.over.popup.as_ref();
    let asked = popup.is_some_and(|popup| popup.row.as_ref() == Some(&spot.key));
    let ground = if here && look.is_mac() {
        Some(c.ink.alpha(0.08))
    } else if here {
        Some(look.chosen())
    } else {
        asked.then_some(c.hover)
    };
    led(look.answers(row, ground), spot)
}

/// The name of `spot`, with `end` at the end of its line, in a column for what is below it.
fn named(look: &Look, spot: &Spot<'_>, inks: Inks, here: bool, end: Option<El>) -> El {
    let font = if here && !look.is_mac() {
        look.label()
    } else {
        style::TEXT
    };
    let name = found(&spot.name, &spot.lit, font, inks)
        .truncate()
        .grow(1.0)
        .shrink()
        .min_w(0.0);
    let end = end.map(|end| rune::row().my(-6.0).mr(-6.0).child(end));
    let head = rune::row().w_full().gap(4.0).items_center();
    rune::col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(3.0)
        .child(head.child(name).children(end))
}

/// `row`, which leads where `spot` does: here, in another window or in another tab, and asks for
/// its menu.
fn led(row: El, spot: &Spot<'_>) -> El {
    let (go, aside, ask) = (spot.goal.clone(), spot.goal.clone(), spot.goal.clone());
    let key = spot.key.clone();
    row.on_press(move |app: &mut App, tx: &mut Tx| {
        let apart = tx.mods().cmd;
        app.go_to_goal(&go, if apart { Open::Apart } else { Open::Here });
    })
    .on_middle_press(move |app: &mut App, _: &mut Tx| app.go_to_goal(&aside, Open::Aside))
    .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| {
        app.side_menu(&ask, tx);
        if let Some(popup) = &mut app.over.popup {
            popup.row = Some(key.clone());
        }
    })
}

fn bookmark(app: &App, spot: &Spot<'_>, mark: Mark, here: bool) -> Dress {
    let look = &app.look;
    let Goal::Mark(path) = &spot.goal else {
        return Dress::new(rune::el());
    };
    // A folder with a colour label shows it here too.
    let tags = app.engines.tags.of(path).unwrap_or_default();
    let label = tags.iter().find_map(|tag| label_color(look, tag));
    let icon = match mark {
        Mark::File => &icons::FILE,
        Mark::Link => &icons::FOLDER_SYMLINK,
        Mark::Folder => app.icon_of_path(path),
        Mark::Gone => &icons::FOLDER_X,
    };
    // A colour that a person gave a folder says more than the one of its kind.
    let own = (label.is_none() && mark == Mark::Folder)
        .then(|| app.place_sign(path, icon, sign_size(look)))
        .flatten();
    let ink = label.unwrap_or_else(|| ink(look, here));
    let where_it_is = app.short(path);
    Dress {
        faint: mark == Mark::Gone,
        help: if mark == Mark::Gone {
            format!("{where_it_is}\nNothing is there now")
        } else {
            where_it_is
        },
        ..Dress::new(own.unwrap_or_else(|| sign_in(look, icon, ink)))
    }
}

fn tagged(app: &App, tag: &str, here: bool) -> Dress {
    let look = &app.look;
    let sign = match label_color(look, tag) {
        Some(color) => rune::row()
            .size(16.0, 16.0)
            .center()
            .child(dot(color, 10.0)),
        None => sign(look, &icons::TAG, here),
    };
    Dress {
        help: format!("Everything in your home folder tagged “{tag}”"),
        ..Dress::new(sign)
    }
}

/// A drive: its name, how full it is, and the button that takes it out.
fn drive(app: &App, volume: &Volume, here: bool, wide: f32) -> Dress {
    let look = &app.look;
    let about = volume.about();
    let second = if look.is_mac() {
        // One line, as in Finder. How full it is stands in its help.
        None
    } else if volume.is_mounted() {
        fullness(look, volume, wide)
    } else {
        Some(small(look, about.clone()).truncate())
    };
    let own = volume.system_icon().filter(|_| look.is_windows());
    let own = own.and_then(|drive| app.system_drive(drive, SIGN));
    Dress {
        faint: !volume.is_mounted(),
        second,
        about,
        end: volume
            .drive
            .as_ref()
            .and_then(|drive| exit(app, drive, &volume.name)),
        help: volume.help(),
        ..Dress::new(own.unwrap_or_else(|| sign(look, volume.icon(), here)))
    }
}

/// How full a drive is, as a bar and in words.
fn fullness(look: &Look, volume: &Volume, wide: f32) -> Option<El> {
    let room = volume.room?;
    // Beside so many rows of places it is quiet until a drive is full.
    let (fine, high) = if look.is_windows() {
        (look.colors.faint, 3.0)
    } else {
        (look.colors.accent, 4.0)
    };
    let bar = room_meter(look, room, fine)?.h(high);
    let [_, free] = room.map(say::size);
    let free = if wide < WORDY {
        free
    } else {
        format!("{free} free")
    };
    let row = rune::row().w_full().gap(8.0).items_center();
    let bar = rune::row().grow(1.0).min_w(20.0).child(bar);
    Some(row.child(bar).child(small(look, free)))
}

/// The button that takes a drive out, or the ring while something is done with it.
fn exit(app: &App, drive: &Drive, name: &str) -> Option<El> {
    if app.is_drive_busy(drive) {
        return Some(waits(app));
    }
    let (act, verb) = way_out(drive)?;
    let device = drive.device.clone();
    let button = out(&app.look, &drive.device, format!("{verb} {name}"));
    let button = button.on_press(move |app: &mut App, _: &mut Tx| {
        app.drive_act(&device, &act, None);
    });
    // A drive that stays is seldom unmounted.
    let rests = if drive.removable { 1.0 } else { 0.0 };
    Some(button.el().group_opacity(rests, 1.0))
}

/// A share or a device, and the button that closes it.
fn share(app: &App, place: &network::Place, here: bool) -> Dress {
    let look = &app.look;
    let end = if app.is_joining(&place.address) {
        Some(waits(app))
    } else {
        place.is_mounted.then(|| {
            let own = place.clone();
            out(look, &place.address, format!("Disconnect {}", place.name))
                .on_press(move |app: &mut App, _: &mut Tx| app.disconnect(&own))
                .el()
        })
    };
    Dress {
        faint: !place.is_mounted,
        end,
        help: about_share(place),
        ..Dress::new(sign(look, share_sign(place.kind), here))
    }
}

/// The button that closes what is at `address`.
fn out<'a>(look: &'a Look, address: &str, does: String) -> IconButton<'a> {
    IconButton::new(look, format!("out/{address}"), &icons::EJECT, does).size(24.0)
}

/// The sign of a place everyone has, or of a folder gone to lately: in the manner of Windows with
/// colours that stay when one is `here`.
fn place_sign(app: &App, goal: &Goal, icon: &'static Icon, here: bool) -> El {
    let own = match goal {
        Goal::Path(path) => app.place_sign(path, icon, sign_size(&app.look)),
        Goal::Timeline => app.timeline_sign(sign_size(&app.look)),
        _ => None,
    };
    // Finder has an empty page for the documents.
    let icon = if app.look.is_mac() && icon.name == icons::FILE_TEXT.name {
        &icons::FILE
    } else {
        icon
    };
    own.unwrap_or_else(|| sign(&app.look, icon, here))
}

/// The sign of a row, lit when one is `here`.
fn sign(look: &Look, icon: &'static Icon, here: bool) -> El {
    // The sheet of Documents has no lines in Finder.
    let icon = if look.is_mac() && icon.name == icons::FILE_TEXT.name {
        &icons::FILE
    } else {
        icon
    };
    sign_in(look, icon, ink(look, here))
}

fn sign_in(look: &Look, icon: &'static Icon, ink: Color) -> El {
    let sign = rune::icon(icon, sign_size(look)).color(ink);
    if look.is_mac() {
        // Wide ones go beyond their room, and the words begin below each other.
        let beyond = (MAC_ROOM - MAC_SIGN) / 2.0;
        return sign.mx(beyond).my(beyond);
    }
    sign
}

fn ink(look: &Look, here: bool) -> Color {
    let c = &look.colors;
    match (look.is_mac(), here) {
        // Finder of macOS 26 has them all in the ink of the names.
        (true, _) => mac_ink(look),
        (false, true) => c.accent_text,
        (false, false) => c.quiet,
    }
}

/// What the sidebar is written in in the style of macOS, which is stronger than the names in a list.
fn mac_ink(look: &Look) -> Color {
    match (look.colors.strong, look.colors.dark) {
        (true, _) => look.colors.ink,
        (false, true) => Color::WHITE.alpha(0.95),
        (false, false) => Color::BLACK.alpha(0.9),
    }
}

fn small(look: &Look, words: String) -> El {
    let font = if look.is_windows() {
        look.caption()
    } else {
        style::SMALL
    };
    line(words, font, look.colors.quiet)
}

/// Something is done with it.
fn waits(app: &App) -> El {
    let turning = spinner(&app.look, 14.0, app.look.colors.accent_text);
    rune::row().size(24.0, 24.0).center().child(turning)
}

/// Lets the bookmark `at` be drawn to another place among them, and shows where it would go.
fn moves(app: &App, el: El, at: usize) -> El {
    let count = app.saved.bookmarks.len();
    let step = step(&app.look).into_iter().sum::<f32>();
    let accent = app.look.colors.accent;
    let goes = app.sidebar.moving.filter(|it| it.changes());
    let mark = |top: Option<f32>, bottom: Option<f32>| {
        rune::el()
            .pin(Some(6.0), top, Some(6.0), bottom)
            .h(2.0)
            .radius(1.0)
            .fill(accent)
            .inert()
    };
    let line = goes.and_then(|it| {
        if it.to == at {
            Some(mark(Some(-1.5), None))
        } else if it.to == count && at + 1 == count {
            Some(mark(None, Some(-1.5)))
        } else {
            None
        }
    });
    let is_taken = goes.is_some_and(|it| it.from == at);
    let el = if is_taken { el.opacity(0.5) } else { el };
    el.children(line)
        .on_drag(move |app: &mut App, drag: &mut Drag, _: &mut Tx| {
            // Narrowed down, the rows between are not to be seen.
            if app.sidebar.sieve().is_some() {
                return;
            }
            match drag.phase {
                Phase::Move => {
                    let to = nth(at, drag.y / step, count);
                    app.sidebar.moving = Some(Moving { from: at, to });
                }
                Phase::Down => {}
                Phase::Up => {
                    let moving = app.sidebar.moving.take();
                    if let Some(moving) = moving.filter(|_| !drag.cancelled()) {
                        app.move_bookmark(moving);
                    }
                }
            }
        })
}

/// Before which bookmark the pointer is, `rows` below the top of the one `at`.
fn nth(at: usize, rows: f32, count: usize) -> usize {
    (at as f32 + rows).round().clamp(0.0, count as f32) as usize
}

impl App {
    /// Puts a bookmark before another one.
    pub fn move_bookmark(&mut self, moving: Moving) {
        let marks = &mut self.saved.bookmarks;
        if !moving.changes() || moving.from >= marks.len() {
            return;
        }
        let mark = marks.remove(moving.from);
        let to = moving.to - usize::from(moving.to > moving.from);
        marks.insert(to.min(marks.len()), mark);
        self.keep_saved();
    }
}
