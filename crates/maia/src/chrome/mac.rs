//! What is around the lists in the style of macOS 26, with the measures of Finder there: a toolbar
//! whose buttons stand on glass over each panel, tabs below it, and the path and the count at the
//! foot. The sidebar is in [`super::side`], which asks the look.

mod bar;
mod foot;
mod shade;
mod tabs;

use maia_config::Command;
use maia_ui::glass::{Environment, Glass};
use maia_ui::{IconButton, Look, icons};
use rune::{Color, Cx, El, Icon, TextStyle, Titlebar, Tx};

pub use bar::bar;
pub use foot::{HIGH as FOOT, foot, size_key};
pub use shade::Shade;
pub use tabs::strip;

use crate::app::App;
use crate::frame::mac::BAR;
use crate::keys;

/// The type of titles of columns, of the foot and of tabs.
pub const SMALL: TextStyle = TextStyle::new(11.0, 400.0).lh(14.0);

/// How wide the ground of a button on glass is, and how high.
const TOOL: [f32; 2] = [34.0, 28.0];
/// How high a piece of glass in the toolbar is, and the room above it.
const GLASS: f32 = 36.0;
const ABOVE: f32 = 8.0;
/// Where that glass begins in a window and how high it is.
pub const GLASS_AT: [f32; 2] = [ABOVE, GLASS];
/// The system's buttons: where the first begins, how high they are, and where the room that they
/// take ends.
const LIGHTS: [f32; 2] = [19.0, 14.0];
pub const AFTER_LIGHTS: f32 = 96.0;

/// Tells the window how high the toolbar is and where the system's buttons are in it, and returns
/// where the toolbar begins that has no sidebar beside it.
pub fn lead(app: &App, cx: &mut Cx<App>) -> f32 {
    let zoom = app.zoom();
    let [x, high] = LIGHTS;
    let bar = Titlebar::new(BAR * zoom)
        .own_frame(true)
        .controls(!app.is_viewing())
        // The system draws them as large as ever, also where the window is enlarged.
        .traffic_lights(x * zoom, (BAR * zoom - high) / 2.0);
    cx.set_titlebar(bar);
    cx.caption_color(app.title_ink());
    let has_lights = cx.chrome_insets().leading > 0.0 || stand_in(app).is_some();
    if has_lights { AFTER_LIGHTS } else { ABOVE }
}

/// The system's own buttons for a picture of a window that is drawn on another system.
#[cfg(any(test, feature = "pictures"))]
pub fn stand_in(app: &App) -> Option<El> {
    if maia_base::can::MAC_STYLE || app.is_viewing() {
        return None;
    }
    let [x, side] = LIGHTS;
    let c = &app.look.colors;
    let light = |ink| {
        let ink = if app.look.active {
            ink
        } else {
            c.ink.alpha(0.2)
        };
        rune::el().size(side, side).radius(side).fill(ink)
    };
    let lights = rune::row()
        .key("lights")
        .pin(Some(x), Some((BAR - side) / 2.0), None, None)
        .gap(9.0)
        .inert()
        .a11y_hidden()
        .children(maia_theme::window_buttons().map(light));
    Some(lights)
}

#[cfg(not(any(test, feature = "pictures")))]
pub const fn stand_in(_: &App) -> Option<El> {
    None
}

/// What glass has to know of this window.
pub fn around(look: &Look) -> Environment {
    look.around()
}

/// `el` on a piece of glass that is round at its ends, as a group of the toolbar is.
fn on_glass(app: &App, el: El) -> El {
    let glass = Glass::bar().over(app.shade.beneath());
    glass.on(el, around(&app.look))
}

/// The ink of what stands on the glass of a toolbar, and of what cannot be pressed there.
pub(super) fn bar_inks(look: &Look) -> [Color; 2] {
    let c = &look.colors;
    match (c.strong, c.dark) {
        (true, _) => [c.ink, c.quiet],
        (false, true) if is_behind(look) => [Color::WHITE.alpha(0.3), Color::WHITE.alpha(0.16)],
        (false, false) if is_behind(look) => [Color::BLACK.alpha(0.26), Color::BLACK.alpha(0.1)],
        (false, true) => [Color::WHITE.alpha(0.9), Color::WHITE.alpha(0.31)],
        (false, false) => [Color::BLACK.alpha(0.7), Color::BLACK.alpha(0.255)],
    }
}

/// The ground of a button that is on.
fn lit(look: &Look) -> Color {
    let share = match (is_behind(look), look.colors.dark) {
        (false, true) => 0.18,
        (false, false) => 0.115,
        (true, true) => 0.195,
        (true, false) => 0.12,
    };
    look.colors.ink.alpha(share)
}

/// Whether another window is the one being worked in. All that is around the list is pale then, as
/// in Finder, and what is in the list stays as it is. Who wants more contrast keeps it.
fn is_behind(look: &Look) -> bool {
    look.is_mac() && !look.active && !look.colors.strong
}

/// How much is left of the sidebar where this window is behind another.
pub(super) fn faded(look: &Look) -> f32 {
    if is_behind(look) { 0.5 } else { 1.0 }
}

/// What the name of the window is written in, and the line at its foot with its usual ink in
/// `front`.
fn said_ink(look: &Look, front: Color) -> Color {
    match (is_behind(look), look.colors.dark) {
        (false, _) => front,
        (true, true) => Color::WHITE.alpha(0.25),
        (true, false) => Color::BLACK.alpha(0.28),
    }
}

/// How large the signs of the toolbar are, where macOS has its large ones beside text of 13 points.
const SIGN: f32 = 20.5;

/// A button of the toolbar. It has no ground of its own until the pointer is on it.
struct Tool<'a> {
    look: &'a Look,
    key: String,
    icon: &'static Icon,
    name: String,
    keys: Vec<String>,
    on: Option<bool>,
    off: bool,
    wide: f32,
    /// How large its sign is, and how far that is moved to the right.
    sign: f32,
    aside: f32,
    /// It opens a menu, which a small arrow beside its sign says.
    menu: bool,
}

impl<'a> Tool<'a> {
    fn new(look: &'a Look, key: String, icon: &'static Icon, name: impl Into<String>) -> Self {
        Self {
            look,
            key,
            icon,
            name: name.into(),
            keys: Vec::new(),
            on: None,
            off: false,
            wide: TOOL[0],
            sign: SIGN,
            aside: 0.0,
            menu: false,
        }
    }

    /// The button of `command` in the panel `id`.
    fn of(app: &'a App, id: u64, command: Command, icon: &'static Icon) -> Self {
        let about = command.info();
        Self {
            keys: keys::caps(&app.keymap, command),
            ..Self::new(&app.look, format!("{id}/{}", about.id), icon, about.title)
        }
    }

    fn el(self) -> El {
        let look = self.look;
        let [ink, off] = bar_inks(look);
        let ink = if self.off { off } else { ink };
        let arrow = self
            .menu
            .then(|| rune::icon(&icons::CHEVRON_DOWN_HEAVY, 9.7).color(ink));
        let sign = rune::icon(self.icon, self.sign).color(ink);
        // The button has its sign in the middle with the room around it.
        let sign = sign.ml(self.aside).mr(-self.aside);
        let button = rune::row()
            .key(self.key)
            .size(self.wide, TOOL[1])
            .center()
            .gap(2.65)
            .radius(look.corner(TOOL[1] / 2.0))
            .role("button")
            .disabled(self.off)
            .child(sign)
            .children(arrow);
        let button = match self.on {
            Some(on) => button.checked(on),
            None => button,
        };
        let button = look.told(button, &self.name, &self.keys);
        if self.off {
            return button;
        }
        look.answers(button, (self.on == Some(true)).then(|| lit(look)))
    }
}

/// The button that shows and hides the sidebar.
pub fn toggle(app: &App) -> El {
    let toggle = Tool {
        keys: keys::caps(&app.keymap, Command::ToggleSidebar),
        ..Tool::new(
            &app.look,
            "toggle-side".into(),
            &icons::PANEL_LEFT,
            "Sidebar",
        )
    };
    toggle
        .el()
        .on_press(|app: &mut App, tx: &mut Tx| app.run(Command::ToggleSidebar, tx))
}

/// The line between a list and what is at its edge, for the lower end of something above the list
/// or the upper end of something below it. Finder draws it in two halves of a point: the one at
/// the list is the weaker one where it is at the foot, and the farther one at the head.
pub fn rule(look: &Look, is_above: bool) -> El {
    let line = look.colors.line;
    let half = |share: f32| {
        rune::el()
            .w_full()
            .h(0.5)
            .fill(line.alpha((line.a * share).min(1.0)))
    };
    let whole = rune::col().h(1.0).inert();
    if is_above {
        whole
            .pin(Some(0.0), None, Some(0.0), Some(0.0))
            .child(half(0.6))
            .child(half(1.4))
    } else {
        whole.w_full().child(half(1.4)).child(half(0.6))
    }
}

/// A small button with `icon` that is not on glass.
fn small<'a>(look: &'a Look, key: String, icon: &'static Icon, name: &str) -> IconButton<'a> {
    IconButton::new(look, key, icon, name).size(18.0)
}
