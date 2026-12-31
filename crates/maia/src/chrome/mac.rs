//! What is around the lists in the style of macOS 26, with the measures of Finder there: a toolbar
//! whose buttons stand on glass over each panel, tabs below it, and the path and the count at the
//! foot. The sidebar is in [`super::side`], which asks the look.

mod bar;
mod foot;
mod tabs;

use maia_config::Command;
use maia_ui::glass::{Environment, Glass};
use maia_ui::{IconButton, Look, icons};
use rune::{Color, Cx, El, Icon, TextStyle, Titlebar, Tx};

pub use bar::bar;
pub use foot::{HIGH as FOOT, foot};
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
/// The system's buttons: where the first begins, how high they are, and where the room that they
/// take ends.
const LIGHTS: [f32; 2] = [19.0, 14.0];
const AFTER_LIGHTS: f32 = 96.0;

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
    let light = |ink: u32| {
        rune::el()
            .size(side, side)
            .radius(side)
            .fill(Color::srgb(ink))
    };
    let lights = rune::row()
        .key("lights")
        .pin(Some(x), Some((BAR - side) / 2.0), None, None)
        .gap(9.0)
        .inert()
        .a11y_hidden()
        .children([0xff_5f57, 0xfe_bc2e, 0x28_c840].map(light));
    Some(lights)
}

#[cfg(not(any(test, feature = "pictures")))]
pub const fn stand_in(_: &App) -> Option<El> {
    None
}

/// What glass has to know of this window.
pub fn around(look: &Look) -> Environment {
    Environment {
        dark: look.colors.dark,
        increase_contrast: look.colors.strong,
        reduce_motion: look.still,
        ..Environment::default()
    }
}

/// `el` on a piece of glass that is round at its ends, as a group of the toolbar is.
fn on_glass(look: &Look, el: El) -> El {
    Glass::regular().capsule().on(el, around(look))
}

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
        let c = &look.colors;
        let ink = if self.off { c.faint } else { c.ink };
        let arrow = self
            .menu
            .then(|| rune::icon(&icons::CHEVRON_DOWN, 10.0).color(ink));
        let button = rune::row()
            .key(self.key)
            .size(self.wide, TOOL[1])
            .center()
            .gap(3.0)
            .radius(look.corner(TOOL[1] / 2.0))
            .role("button")
            .disabled(self.off)
            .child(rune::icon(self.icon, 17.0).color(ink))
            .children(arrow);
        let button = match self.on {
            Some(on) => button.checked(on),
            None => button,
        };
        let button = look.told(button, &self.name, &self.keys);
        if self.off {
            return button;
        }
        let ground = (self.on == Some(true)).then(|| c.ink.alpha(0.1));
        look.answers(button, ground)
            .hover_fill(c.ink.alpha(if ground.is_some() { 0.12 } else { 0.05 }))
            .press_fill(c.ink.alpha(0.16))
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

/// The line between two parts of a panel.
fn rule(look: &Look) -> El {
    rune::el()
        .w_full()
        .h(1.0)
        .child(rune::el().w_full().h(look.hair()).fill(look.colors.line))
}

/// A small button with `icon` that is not on glass.
fn small<'a>(look: &'a Look, key: String, icon: &'static Icon, name: &str) -> IconButton<'a> {
    IconButton::new(look, key, icon, name).size(18.0)
}
