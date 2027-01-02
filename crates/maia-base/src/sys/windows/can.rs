//! What this system can do, for what is only on the screen where it works.

/// A program that opens a stranger's file can be kept from the network and from changing files.
pub const CONFINE: bool = false;
/// Files have an owner, a group and permission bits.
pub const PERMISSIONS: bool = false;
/// A job can be done again as the administrator.
pub const ADMINISTRATOR: bool = true;
/// All that was written to a disk can be made to reach it at once. Where not, each file is.
pub const FLUSH: bool = false;
/// Maia installs itself among the programs of the desktop and answers for files there.
pub const JOIN: bool = false;
/// Folders that other programs open can open in Maia, once the person wants that.
pub const OPEN_FOLDERS: bool = true;
/// What is to be opened comes to the window as an event of the system, and not as an argument.
pub const OPENED_BY_EVENT: bool = false;
/// Maia can have the file manager that came with the system show a file.
pub const SHOW_IN_SYSTEM: bool = true;
/// A drive is mounted and unlocked when Maia asks for it. Elsewhere the system does that itself.
pub const MOUNT: bool = false;
/// A disk can be erased and made ready for files.
pub const FORMAT: bool = false;
/// Maia opens shares, phones and cameras itself. Elsewhere they are drives or paths.
pub const NETWORK_PLACES: bool = false;
/// A new mail can be opened with files attached.
pub const MAIL_FILES: bool = false;
/// Printers have names, and one of them can be chosen.
pub const PRINTERS: bool = false;
/// Maia may choose which program always opens a kind of file.
pub const SET_PROGRAMS: bool = false;
/// The system has a list of programs of its own to open a file with.
pub const LIST_OF_PROGRAMS: bool = true;
/// The desktop has a set of icons for files that programs take theirs from.
pub const ICON_THEMES: bool = false;
/// A name that begins with a dot is not shown.
pub const DOTS_HIDE: bool = false;
/// A folder may have a list of names that are not shown in it, in a file called `.hidden`.
pub const LISTS_HIDE: bool = false;
/// The system has materials that it draws behind a window, such as Mica.
pub const MATERIALS: bool = true;
/// The desktop may blur what is behind a window.
pub const BLUR: bool = false;
/// Every program has its menus in a bar of the system.
pub const MENU_BAR: bool = false;
/// Snapshots of a disk can be looked into for earlier copies of a file.
pub const SNAPSHOTS: bool = false;
/// What is in the trash can be listed. Where not, the system shows it, empties it and puts things
/// back, and Maia only throws away and undoes that.
pub const TRASH: bool = true;
/// To look for a file of another computer is to sign in there, so what comes from a stranger may not
/// name one.
pub const LOOKING_SIGNS_IN: bool = true;
/// The system has icons for files, a font and signs for buttons that its own programs wear, and
/// that Maia can wear too.
pub const OWN_LOOK: bool = true;
/// Maia can take on the look of Windows 11.
pub const WINDOWS_STYLE: bool = true;
/// Maia can take on the look of macOS.
pub const MAC_STYLE: bool = false;
/// The system has a dialog of its own that says who may do what with a file.
pub const SYSTEM_PROPERTIES: bool = true;
/// The system starts a program with the rights of an administrator when it is asked to, after a
/// question of its own.
pub const RUN_AS_ADMINISTRATOR: bool = true;
/// The newer version is put in place only when Maia has closed.
pub const UPDATE_ON_LEAVING: bool = true;
/// The system takes every version of Maia for another program, and can ask again for what the one
/// before was allowed.
pub const ASKS_AFTER_UPDATE: bool = false;
/// The window can be changed with the keys in the midst of a drag, which only one of the system's
/// own outlives.
pub const SWITCH_IN_DRAG: bool = true;
/// Tab always leads from button to button. Where not, it does so only once the person has chosen that
/// for the whole system.
pub const TAB_TO_BUTTONS: bool = true;
/// Files are carried by their signs, as everywhere in the system, also where a box to choose them by
/// takes the place of the sign. Where not, a drag from a box goes over others.
pub const CARRY_BY_BOX: bool = false;
/// The note on the clipboard in which the system's file manager says whether files were cut.
pub const CUT_NOTE: Option<&str> = Some("Preferred DropEffect");
/// The system draws the pages of office documents by itself.
pub const DRAWS_DOCUMENTS: bool = false;
