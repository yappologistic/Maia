//! What is around the lists: the bar at the top, the sidebar, and each panel's own bars.

mod dock;
mod foot;
mod kinds;
mod path;
mod side;
mod tabs;
mod title;
mod tools;

pub use dock::{Docking, docking};
pub use foot::foot;
pub use kinds::Kinds;
pub use side::{FILTER as SIDE_FILTER, side};
pub use tabs::{Held, Revealed, strip_at};
pub use title::{menus, title, titlebar};
pub use tools::{TINY, filter_key, path_key, tools};
