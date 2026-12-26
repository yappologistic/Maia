//! What this system can do, for what is only on the screen where it works.

/// A program that opens a stranger's file can be kept from the network and from changing files.
pub const CONFINE: bool = false;
/// Files have an owner, a group and permission bits.
pub const PERMISSIONS: bool = false;
/// A job can be done again as the administrator.
pub const ADMINISTRATOR: bool = false;
/// Maia installs itself among the programs of the desktop and answers for files there.
pub const JOIN: bool = false;
/// A disk can be erased and made ready for files.
pub const FORMAT: bool = false;
/// Maia opens shares of other computers, phones and cameras itself. Elsewhere the system does, and
/// they are drives or paths.
pub const NETWORK_PLACES: bool = false;
/// A new mail can be opened with files attached.
pub const MAIL_FILES: bool = false;
/// Printers have names, and one of them can be chosen.
pub const PRINTERS: bool = false;
/// Maia may choose which program opens a kind of file from now on. Elsewhere only the person
/// does, in the settings of the system.
pub const SET_PROGRAMS: bool = false;
/// Maia puts a newer version in its own place. Elsewhere it says where that is.
pub const UPDATE_ITSELF: bool = false;
/// The system has a list of programs of its own to open a file with.
pub const LIST_OF_PROGRAMS: bool = true;
