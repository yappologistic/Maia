//! The sizes of type, corners and spaces.

use rune::{Family, Spring, TextStyle};

/// Numbers all as wide as each other, so that columns of them line up.
const EVEN: &str = "'tnum' 1";

/// The first words of all.
pub const HERO: TextStyle = TextStyle::new(40.0, 650.0).lh(46.0);
/// The heading of a page that fills the window.
pub const LARGE: TextStyle = TextStyle::new(28.0, 600.0).lh(34.0);
/// The heading of a page or a dialog.
pub const TITLE: TextStyle = TextStyle::new(17.0, 600.0).lh(24.0);
/// The heading of a part.
pub const SECTION: TextStyle = TextStyle::new(13.0, 600.0).lh(18.0);
/// What is pressed or chosen.
pub const LABEL: TextStyle = TextStyle::new(13.0, 500.0).lh(18.0);
/// What is read.
pub const TEXT: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0);
/// What is read under a large heading.
pub const READ: TextStyle = TextStyle::new(15.0, 400.0).lh(23.0);
/// What is typed where finding something is all there is to do.
pub const TYPED: TextStyle = TextStyle::new(15.0, 400.0).lh(20.0);
/// Sizes, dates and counts, and what only has to be found.
pub const META: TextStyle = TextStyle::new(12.0, 400.0).lh(16.0).features(EVEN);
/// Key caps, badges, the names of groups.
pub const SMALL: TextStyle = TextStyle::new(11.0, 500.0).lh(14.0).features(EVEN);
/// The names of the parts of a sidebar.
pub const HEAD: TextStyle = TextStyle::new(11.0, 600.0).lh(14.0);
/// Code, paths and what a program said.
pub const CODE: TextStyle = TextStyle::new(12.5, 400.0).lh(18.0).family(Family::Mono);

/// Key caps, chips, thumbnails in a row.
pub const TINY: f32 = 5.0;
/// Rows, buttons, fields.
pub const CONTROL: f32 = 7.0;
/// Menus, cards.
pub const MENU: f32 = 11.0;
/// Sheets and dialogs.
pub const SHEET: f32 = 13.0;

/// The bar at the top with the tabs.
pub const BAR: f32 = 42.0;
/// The bar with the path.
pub const TOOLS: f32 = 44.0;
/// The line at the foot of a panel.
pub const FOOT: f32 = 30.0;
/// Between sheets, and between them and the edge of the window.
pub const GAP: f32 = 8.0;
/// The height of a button and a field.
pub const HIGH: f32 = 30.0;

/// What answers the hand: hover, a switch, a selection.
pub const QUICK: Spring = Spring::new(0.14, 0.0);
/// What comes and goes: menus, dialogs, panels.
pub const CALM: Spring = Spring::new(0.22, 0.0);
