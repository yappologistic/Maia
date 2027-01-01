//! What is around the lists: the bar at the top, the sidebar, and each panel's own bars.

mod commands;
mod dock;
mod foot;
mod kinds;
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
