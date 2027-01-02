//! The window in the manner of Windows 11 and of macOS 26, as on a computer that has it: the accent
//! colour is made up, and Maia's own letters and signs stand in for those of the system.

use maia_config::settings::Settings;
use maia_desktop::appearance::{Appearance, Scheme, Watch};
use maia_fs::kind::Kind;
use maia_fs::look::GroupBy;
use maia_ui::Style;

use super::Scene;
use crate::app::App;
use crate::list::MAC_USUAL;
use crate::manner;
use crate::tab::{Glance, Moment, Reach, Step};

/// The usual accent of Windows, and one that is hard to write on.
const BLUE: [f32; 3] = [0.0, 0.47, 0.83];
const YELLOW: [f32; 3] = [1.0, 0.95, 0.0];
/// The usual accent of macOS.
const MAC_BLUE: [f32; 3] = [0.0, 0.478, 1.0];

/// Other scenes in that manner, light and dark.
pub(super) const ALL: &[Scene] = &[
    ("windows-list", |app| light(app, "details")),
    ("windows-list-dark", |app| dark(app, "details")),
    ("windows-home", |app| light(app, "home")),
    ("windows-home-dark", |app| dark(app, "home")),
    ("windows-tabs", |app| {
        put_on(app, Scheme::Light, BLUE);
        tabs(app);
    }),
    ("windows-tabs-dark", |app| {
        put_on(app, Scheme::Dark, BLUE);
        tabs(app);
    }),
    // After the keyboard went on without what is chosen.
    ("windows-keys", |app| {
        light(app, "details");
        app.input.by_keys = true;
        app.tab_mut().step(Step::By(2), Reach::Keep);
    }),
    ("windows-keys-dark", |app| {
        dark(app, "details");
        app.input.by_keys = true;
        app.tab_mut().step(Step::By(2), Reach::Keep);
    }),
    ("windows-facts", |app| {
        put_on(app, Scheme::Light, BLUE);
        facts(app, "Pictures", "Lake view.jpg");
    }),
    ("windows-facts-dark", |app| {
        put_on(app, Scheme::Dark, BLUE);
        facts(app, "Pictures", "Lake view.jpg");
    }),
    ("windows-split", |app| light(app, "split")),
    ("windows-split-dark", |app| dark(app, "split")),
    ("windows-menu", |app| light(app, "cmd-menu")),
    ("windows-menu-dark", |app| dark(app, "cmd-menu-dark")),
    ("windows-options", |app| light(app, "cmd-options")),
    ("windows-options-dark", |app| dark(app, "cmd-options")),
    ("windows-themes", |app| light(app, "cmd-themes")),
    ("windows-names", |app| light(app, "names")),
    ("windows-tiles", |app| light(app, "tiles")),
    ("windows-tiles-dark", |app| dark(app, "tiles")),
    ("windows-columns", |app| light(app, "view-columns")),
    ("windows-filter-dark", |app| dark(app, "filter")),
    ("windows-yellow", |app| {
        put_on(app, Scheme::Light, YELLOW);
        play(app, "details");
    }),
    ("windows-yellow-dark", |app| {
        put_on(app, Scheme::Dark, YELLOW);
        play(app, "details");
    }),
    ("mac-home", |app| mac(app, Scheme::Light, "home")),
    ("mac-home-dark", |app| mac(app, Scheme::Dark, "home")),
    ("mac-list", |app| mac(app, Scheme::Light, "details")),
    ("mac-list-dark", |app| mac(app, Scheme::Dark, "details")),
    ("mac-tiles", |app| mac(app, Scheme::Light, "tiles")),
    ("mac-tiles-dark", |app| mac(app, Scheme::Dark, "tiles")),
    ("mac-tiles-far", |app| {
        mac(app, Scheme::Light, "tiles");
        app.tab_mut().glance = Some(Glance::To(70.0));
    }),
    ("mac-tiles-far-dark", |app| {
        mac(app, Scheme::Dark, "tiles");
        app.tab_mut().glance = Some(Glance::To(70.0));
    }),
    ("mac-tree", |app| tree(app, Scheme::Light)),
    ("mac-tree-dark", |app| tree(app, Scheme::Dark)),
    ("mac-keys", |app| keys(app, Scheme::Light, "list-unfolded")),
    ("mac-keys-dark", |app| {
        keys(app, Scheme::Dark, "list-unfolded");
    }),
    ("mac-keys-tiles", |app| keys(app, Scheme::Light, "tiles")),
    ("mac-groups", |app| groups(app, Scheme::Light)),
    ("mac-groups-dark", |app| groups(app, Scheme::Dark)),
    ("mac-split", |app| mac(app, Scheme::Light, "split")),
    ("mac-split-dark", |app| mac(app, Scheme::Dark, "split")),
    ("mac-tabs", |app| {
        put_on_like(app, desktop(Scheme::Light, MAC_BLUE), Style::Mac);
        tabs(app);
    }),
    ("mac-tabs-dark", |app| {
        put_on_like(app, desktop(Scheme::Dark, MAC_BLUE), Style::Mac);
        tabs(app);
    }),
    ("mac-columns", |app| mac(app, Scheme::Light, "view-columns")),
    ("mac-quick-picture", |app| {
        quick(app, Scheme::Light, "look-picture");
    }),
    ("mac-quick-code-dark", |app| {
        quick(app, Scheme::Dark, "look-code");
    }),
    ("mac-quick-folder", |app| {
        quick(app, Scheme::Light, "look-folder");
    }),
    ("mac-quick-folder-dark", |app| {
        quick(app, Scheme::Dark, "look-folder");
    }),
    ("mac-options", |app| mac(app, Scheme::Light, "cmd-options")),
    ("mac-options-dark", |app| {
        mac(app, Scheme::Dark, "cmd-options");
    }),
];

/// Turns the style of macOS on, on a desktop that is light or dark, with more contrast when that is
/// `strong`.
pub fn put_on_mac(app: &mut App, scheme: Scheme, strong: bool) {
    let mut desktop = desktop(scheme, MAC_BLUE);
    desktop.high_contrast = strong;
    put_on_like(app, desktop, Style::Mac);
}

/// The scene called `scene` in the style of macOS.
fn mac(app: &mut App, scheme: Scheme, scene: &str) {
    put_on_mac(app, scheme, false);
    play(app, scene);
    if scene == "tiles" {
        app.set_zoom(MAC_USUAL);
        app.tab_mut().step(Step::By(1), Reach::One);
        app.tab_mut().step(Step::By(1), Reach::Run);
    }
}

/// The tree of the style of macOS with four items chosen that are below each other.
fn tree(app: &mut App, scheme: Scheme) {
    mac(app, scheme, "list-unfolded");
    for _ in 0..3 {
        app.tab_mut().step(Step::By(1), Reach::One);
    }
    app.tab_mut().step(Step::By(3), Reach::Run);
}

/// Three items chosen in the style of macOS, and the keyboard gone back to the second of them.
fn keys(app: &mut App, scheme: Scheme, scene: &str) {
    mac(app, scheme, scene);
    app.tab_mut().step(Step::By(1), Reach::One);
    app.tab_mut().step(Step::By(2), Reach::Run);
    app.tab_mut().step(Step::By(-1), Reach::Keep);
}

/// What `scene` shows beside the list, over the window in the style of macOS.
fn quick(app: &mut App, scheme: Scheme, scene: &str) {
    mac(app, scheme, scene);
    app.panels.now_mut().inspector = false;
    app.quick_look();
    app.settle();
}

/// A folder in groups, in the style of macOS.
fn groups(app: &mut App, scheme: Scheme) {
    mac(app, scheme, "list-kinds");
    app.tab_mut().group_by(GroupBy::Type);
    app.tab_mut().step(Step::By(2), Reach::One);
    app.settle();
}

fn light(app: &mut App, scene: &str) {
    put_on(app, Scheme::Light, BLUE);
    play(app, scene);
}

fn dark(app: &mut App, scene: &str) {
    put_on(app, Scheme::Dark, BLUE);
    play(app, scene);
}

/// Puts a style on for every scene, as the environment variable `MAIA_MANNER` asks.
pub fn as_asked(app: &mut App) {
    if let Ok(asked) = std::env::var("MAIA_MANNER") {
        wear(app, &asked);
    }
}

/// Puts the style on that is `asked` for: `mac` for that
/// of macOS, else it is that of Windows, `light` or `dark`, and after that `strong` for the strongest
/// contrast, `flat` for no transparency, `behind` for a window behind another one, `70%` for the size
/// of everything or an accent like `ffb900`.
pub fn wear(app: &mut App, asked: &str) {
    // The settings may be those of the picture before, which had a size of its own.
    app.settings.font_size = Settings::default().font_size;
    let is_mac = asked.split_whitespace().any(|word| word == "mac");
    let (style, accent) = if is_mac {
        (Style::Mac, MAC_BLUE)
    } else {
        (Style::Windows, BLUE)
    };
    let mut desktop = desktop(Scheme::Light, accent);
    for word in asked.split_whitespace() {
        match word {
            "light" | "mac" => {}
            "dark" => desktop.scheme = Some(Scheme::Dark),
            "strong" => desktop.high_contrast = true,
            "flat" => desktop.translucent = false,
            "behind" => app.ground.posed_behind = true,
            word if word.ends_with('%') => {
                let size: f32 = word.trim_end_matches('%').parse().unwrap_or(100.0);
                app.settings.font_size = size * 0.12;
            }
            _ => {
                let color = u32::from_str_radix(word, 16).unwrap_or_default();
                let [_, parts @ ..] = color.to_be_bytes();
                desktop.accent = Some(parts.map(|part| f32::from(part) / 255.0));
            }
        }
    }
    put_on_like(app, desktop, style);
}

/// Turns the style on as the switch does, on a desktop with this `accent`.
pub fn put_on(app: &mut App, scheme: Scheme, accent: [f32; 3]) {
    put_on_like(app, desktop(scheme, accent), Style::Windows);
}

fn desktop(scheme: Scheme, accent: [f32; 3]) -> Appearance {
    Appearance {
        scheme: Some(scheme),
        accent: Some(accent),
        translucent: true,
        ..Appearance::default()
    }
}

fn put_on_like(app: &mut App, desktop: Appearance, style: Style) {
    manner::play(Some(style));
    app.engines.appearance = Some(Watch::stand_in(desktop));
    // The pictures are as light or dark as that desktop, whatever the settings here say.
    if style == Style::Mac {
        app.settings.mac_style = true;
    } else {
        manner::turn(&mut app.settings, true);
    }
    manner::follow_desktop(&mut app.settings, true);
    app.settings_changed();
    app.poll_appearance();
}

/// Four tabs, the third in front.
fn tabs(app: &mut App) {
    super::go(app, "Documents");
    let (id, home) = (app.panels.active(), app.engines.around.folders.home.clone());
    for name in ["Pictures", "Music", "Downloads"] {
        app.new_tab(id, Moment::new(home.join(name)), name == "Music");
    }
    app.settle();
}

/// The preview of the file `name` in the folder `folder`, with what is known about it.
fn facts(app: &mut App, folder: &str, name: &str) {
    super::go(app, folder);
    app.saved.facts.insert(Kind::Picture, true);
    let path = app.engines.around.folders.home.join(folder).join(name);
    app.tab_mut().choose_path(&path);
    app.panels.now_mut().inspector = true;
    app.settle();
}

fn play(app: &mut App, name: &str) {
    if let Some((_, scene)) = super::ALL.iter().find(|(known, _)| *known == name) {
        scene(app);
    }
}
