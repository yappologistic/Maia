//! The rows of the sidebar.

use maia_base::say;
use maia_desktop::network;
use maia_ui::{IconButton, dot, found, icons, line, spinner, style};
use rune::{Current, Drag, El, Phase, Tx};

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
    let c = &look.colors;
    let ink = if here { c.accent_text } else { c.quiet };
    let dress = match &spot.about {
        About::Folder(icon) => Dress {
            help: match &spot.goal {
                Goal::Path(path) if !place::is_drawn(path) => app.short(path),
                _ => String::new(),
            },
            ..Dress::new(rune::icon(icon, 16.0).color(ink))
        },
        About::Mark(_, mark) => bookmark(app, spot, *mark, here),
        About::Timeline => Dress {
            help: "Files changed in the last month, anywhere in your home folder".into(),
            ..Dress::new(rune::icon(&icons::CLOCK, 16.0).color(ink))
        },
        About::Drive(volume) => drive(app, volume, here, wide),
        About::Share(place) => share(app, place, here),
        About::Smart(smart) => Dress {
            help: find::summary(app, smart),
            ..Dress::new(rune::icon(&icons::FOLDER_SEARCH, 16.0).color(ink))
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
    let font = if here { style::LABEL } else { style::TEXT };
    let mut inks = c.inks(false);
    if dress.faint {
        inks.name = c.quiet;
    }
    let name = found(&spot.name, &spot.lit, font, inks)
        .truncate()
        .grow(1.0)
        .shrink()
        .min_w(0.0);
    let high = if dress.second.is_some() { TALL } else { ROW };
    let end = dress
        .end
        .map(|end| rune::row().my(-6.0).mr(-6.0).child(end));
    let words = rune::col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(3.0)
        .child(
            rune::row()
                .w_full()
                .gap(4.0)
                .items_center()
                .child(name)
                .children(end),
        )
        .children(dress.second);
    let mut row = rune::row()
        .key(spot.key.clone())
        .h((high * look.room).round())
        .w_full()
        .px(10.0)
        .gap(10.0)
        .items_center()
        .radius(look.corner(style::CONTROL))
        .hover_group()
        .role("link")
        .label(spot.name.clone())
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
    let asked = app.over.popup.is_some() && app.sidebar.asked == spot.key;
    let ground = if here {
        Some(c.press)
    } else {
        asked.then_some(c.hover)
    };
    let (go, aside, ask, key) = (
        spot.goal.clone(),
        spot.goal.clone(),
        spot.goal.clone(),
        spot.key.clone(),
    );
    look.answers(row, ground)
        .on_press(move |app: &mut App, tx: &mut Tx| {
            let apart = tx.mods().cmd;
            app.go_to_goal(&go, if apart { Open::Apart } else { Open::Here });
        })
        .on_middle_press(move |app: &mut App, _: &mut Tx| app.go_to_goal(&aside, Open::Aside))
        .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| {
            app.side_menu(&ask, tx);
            app.sidebar.asked.clone_from(&key);
        })
}

fn bookmark(app: &App, spot: &Spot<'_>, mark: Mark, here: bool) -> Dress {
    let look = &app.look;
    let c = &look.colors;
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
    let ink = if here { c.accent_text } else { c.quiet };
    let where_it_is = app.short(path);
    Dress {
        faint: mark == Mark::Gone,
        help: if mark == Mark::Gone {
            format!("{where_it_is}\nNothing is there now")
        } else {
            where_it_is
        },
        ..Dress::new(rune::icon(icon, 16.0).color(label.unwrap_or(ink)))
    }
}

fn tagged(app: &App, tag: &str, here: bool) -> Dress {
    let look = &app.look;
    let c = &look.colors;
    let sign = match label_color(look, tag) {
        Some(color) => rune::row()
            .size(16.0, 16.0)
            .center()
            .child(dot(color, 10.0)),
        None => rune::icon(&icons::TAG, 16.0).color(if here { c.accent_text } else { c.quiet }),
    };
    Dress {
        help: format!("Everything in your home folder tagged “{tag}”"),
        ..Dress::new(sign)
    }
}

/// A drive: its name, how full it is, and the button that takes it out.
fn drive(app: &App, volume: &Volume, here: bool, wide: f32) -> Dress {
    let look = &app.look;
    let c = &look.colors;
    let busy = volume
        .drive
        .as_ref()
        .is_some_and(|drive| app.is_drive_busy(drive));
    let end = if busy {
        Some(waits(app))
    } else {
        volume.drive.as_ref().and_then(|drive| {
            let (act, verb) = way_out(drive)?;
            let device = drive.device.clone();
            let button = IconButton::new(
                look,
                format!("out/{device}"),
                &icons::EJECT,
                format!("{verb} {}", volume.name),
            )
            .size(24.0)
            .on_press(move |app: &mut App, _: &mut Tx| {
                app.drive_act(&device, &act, None);
            })
            .el();
            // A drive that stays is seldom unmounted.
            let rests = if drive.removable { 1.0 } else { 0.0 };
            Some(button.group_opacity(rests, 1.0))
        })
    };
    let about = volume.about();
    let small = |words: String| line(words, style::SMALL, c.quiet);
    let full = volume.room;
    let full = full.and_then(|room| room_meter(look, room, c.accent));
    let second = match (full, volume.room) {
        (Some(full), Some([_, free])) => {
            let free = if wide < WORDY {
                say::size(free)
            } else {
                format!("{} free", say::size(free))
            };
            Some(
                rune::row()
                    .w_full()
                    .gap(8.0)
                    .items_center()
                    .child(rune::row().grow(1.0).min_w(20.0).child(full))
                    .child(small(free)),
            )
        }
        _ if volume.is_mounted() => None,
        _ => Some(small(about.clone()).truncate()),
    };
    let help = match (&volume.drive, volume.room) {
        (_, Some([total, free])) => format!(
            "{}\n{} free of {}",
            volume.path.display(),
            say::size(free),
            say::size(total)
        ),
        (Some(drive), None) if !volume.is_mounted() => {
            let deed = if volume.is_locked() {
                "unlock"
            } else {
                "mount"
            };
            format!("{}\nPress to {deed}", drive.device)
        }
        _ => volume.path.display().to_string(),
    };
    let ink = if here { c.accent_text } else { c.quiet };
    Dress {
        faint: !volume.is_mounted(),
        second,
        about,
        end,
        help,
        ..Dress::new(rune::icon(volume.icon(), 16.0).color(ink))
    }
}

/// A share or a device, and the button that closes it.
fn share(app: &App, place: &network::Place, here: bool) -> Dress {
    let look = &app.look;
    let c = &look.colors;
    let icon = share_sign(place.kind);
    let end = if app.is_joining(&place.address) {
        Some(waits(app))
    } else {
        place.is_mounted.then(|| {
            let own = place.clone();
            IconButton::new(
                look,
                format!("out/{}", place.address),
                &icons::EJECT,
                format!("Disconnect {}", place.name),
            )
            .size(24.0)
            .on_press(move |app: &mut App, _: &mut Tx| app.disconnect(&own))
            .el()
        })
    };
    let ink = if here { c.accent_text } else { c.quiet };
    Dress {
        faint: !place.is_mounted,
        end,
        help: about_share(place),
        ..Dress::new(rune::icon(icon, 16.0).color(ink))
    }
}

/// Something is done with it.
fn waits(app: &App) -> El {
    let turning = spinner(&app.look, 14.0, app.look.colors.accent_text);
    rune::row().size(24.0, 24.0).center().child(turning)
}

/// Lets the bookmark `at` be drawn to another place among them, and shows where it would go.
fn moves(app: &App, el: El, at: usize) -> El {
    let count = app.saved.bookmarks.len();
    let step = (ROW * app.look.room).round() + GAP;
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
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "it is held between nothing and the count"
    )]
    let to = (at as f32 + rows).round().clamp(0.0, count as f32) as usize;
    to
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
