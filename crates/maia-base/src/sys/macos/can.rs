//! What this system can do, for what is only on the screen where it works.

/// A program that opens a stranger's file can be kept from the network and from changing files.
pub const CONFINE: bool = true;
/// Files have an owner, a group and permission bits.
pub const PERMISSIONS: bool = true;
/// A job can be done again as the administrator.
pub const ADMINISTRATOR: bool = false;
/// All that was written to a disk can be made to reach it at once. Where not, each file is.
pub const FLUSH: bool = true;
/// Maia installs itself among the programs of the desktop and answers for files there.
pub const JOIN: bool = false;
/// The desktop has a set of icons for files that programs take theirs from.
pub const ICON_THEMES: bool = false;
/// A name that begins with a dot is not shown.
pub const DOTS_HIDE: bool = true;
/// Every program has its menus in a bar of the system.
pub const MENU_BAR: bool = true;
/// Snapshots of a disk can be looked into for earlier copies of a file.
pub const SNAPSHOTS: bool = false;
