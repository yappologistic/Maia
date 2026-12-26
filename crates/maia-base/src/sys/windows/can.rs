//! What this system can do, for what is only on the screen where it works.

/// A program that opens a stranger's file can be kept from the network and from changing files.
pub const CONFINE: bool = false;
/// Files have an owner, a group and permission bits.
pub const PERMISSIONS: bool = false;
/// Maia can put itself among the applications of the person, and open folders for the others. Where
/// it can't, an installer does it, and nothing opens folders but the system.
pub const INSTALL_ITSELF: bool = false;
/// A job can be done again as the administrator.
pub const ADMINISTRATOR: bool = false;
/// All that was written to a disk can be made to reach it at once. Where not, each file is.
pub const FLUSH: bool = false;
/// Maia installs itself among the programs of the desktop and answers for files there.
pub const JOIN: bool = false;
