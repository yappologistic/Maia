//! What is around the lists: the bar at the top, the sidebar, and each panel's own bars.

mod commands;
mod dock;
mod foot;
mod kinds;
mod mac;
mod menubar;
mod path;
mod side;
mod tabs;
mod title;
mod tools;

pub use commands::{commands, head_high};
pub use dock::{Docking, docking};
pub use foot::foot;
pub use kinds::Kinds;
pub use menubar::{MenuBar, menus};
pub use side::{FILTER as SIDE_FILTER, side};
pub use tabs::{Held, Revealed, strip_at};
pub use title::{title, titlebar};
pub use tools::{TINY, filter_key, tools};

use maia_ui::{Look, style};
use rune::{Cx, El, Tx};

use crate::app::App;
use crate::frame::Rect;
use crate::panel::Panel;

use maia_ui::glass::{ScrollEdge, Side};

pub use mac::{GLASS_AT as MAC_GLASS, SMALL as MAC_SMALL, Shade, rule as mac_rule};

/// How high the foot of a panel is.
pub fn foot_high(look: &Look) -> f32 {
    if look.is_mac() {
        mac::FOOT
    } else {
        style::FOOT
    }
}

/// Prepares the window for the toolbars of the style of macOS; see [`mac_head`] for what it returns.
pub fn mac_lead(app: &App, cx: &mut Cx<App>) -> f32 {
    mac::lead(app, cx)
}

/// Whether the keyboard is at the slider for the size of pictures below the list of `panel`.
pub fn is_at_size(panel: u64, tx: &Tx) -> bool {
    tx.focused()
        .is_some_and(|at| at.ends_with(&mac::size_key(panel)))
}

/// The system's own buttons in a picture of the style of macOS that another system draws.
pub fn mac_lights(app: &App) -> Option<El> {
    mac::stand_in(app)
}

/// What the bar at the top of a page that fills the window keeps free for the system's buttons, at
/// its beginning and its end, and how high it is: in the style of macOS as high as a toolbar, in the
/// middle of which the buttons are.
pub fn page_bar(app: &App, cx: &Cx<App>) -> [f32; 3] {
    let insets = cx.chrome_insets();
    let high = page_bar_high(&app.look);
    if mac::stand_in(app).is_some() && app.look.is_mac() {
        return [mac::AFTER_LIGHTS, insets.trailing, high];
    }
    [insets.leading, insets.trailing, high]
}

/// How high that bar is.
pub fn page_bar_high(look: &Look) -> f32 {
    if look.is_mac() {
        crate::frame::mac::BAR
    } else {
        style::BAR
    }
}

/// How high [`mac_head`] is.
pub fn mac_head_high(panel: &Panel) -> f32 {
    use crate::frame::mac::{BAR, TABS};
    if panel.tabs().len() > 1 {
        BAR + TABS
    } else {
        BAR
    }
}

/// The toolbar of `panel` in the style of macOS, and its tabs where it has several. What goes on
/// beneath it fades there.
pub fn mac_head(app: &App, panel: &Panel, rect: Rect, lead: f32) -> El {
    let look = &app.look;
    let tabs = (panel.tabs().len() > 1).then(|| mac::strip(app, panel, rect.w));
    let head = rune::col();
    let head = if panel.under(look) > 0.0 {
        ScrollEdge::new(Side::Top, look.colors.sheet).on(head, mac::around(look))
    } else {
        head
    };
    head.w(rect.w)
        .child(mac::bar(app, panel, rect, lead))
        .children(tabs)
}
