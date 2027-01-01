//! What differs between the systems that Maia runs on, and everything `unsafe` in Maia.
//!
//! Each system has a folder, and `unix` has what Linux and macOS share. All of them offer the
//! same modules with the same functions, so nothing outside asks which system it is on:
//!
//! - `can`: what the system can do at all
//! - `clock`: the person's time zone and the names of their months and days
//! - `cloud`: files whose content a service keeps
//! - `confine`: takes from a program what it has no use for
//! - `dates`: how programs of the system write dates
//! - `disk`: opening, locking, moving and naming files where the systems differ
//! - `extents`: where a file lies on its disk
//! - `folder`: an open folder, and what is done in it
//! - `icons` (not on Linux): what the system shows for files, folders and drives
//! - `internet`: the mark of what came from there
//! - `known`: the folders everybody has
//! - `listeners` (Windows only): what listens on the network
//! - `memory`: the allocator
//! - `mounts`: where disks are, and how full
//! - `network`: the addresses of this computer
//! - `output`: the program's own output
//! - `people`: who has an account
//! - `pictures` (Windows only): what the system knows of films and photos
//! - `pipes`: listening to a program without waiting for it
//! - `places`: where settings, caches and programs belong
//! - `process`: a program with all it started, as one thing that can be ended
//! - `programs` (not on Linux): what runs, others' programs too
//! - `random`: numbers that nobody can guess
//! - `signals`: being asked to end, and crashing
//! - `trash` (not Linux, where programs do it themselves): the Recycle Bin and the Trash
//! - `watch`: being told what is done in folders
//! - `words`: what a person calls things there
//! - `terminal`: a program on a terminal of its own
#![expect(
    unsafe_code,
    reason = "the one place for it; every block says why it is sound"
)]

#[cfg(not(target_os = "linux"))]
mod aside;
#[cfg(not(target_os = "linux"))]
mod desktop;
pub(crate) mod log;
#[cfg(unix)]
mod unix;

#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "macos/mod.rs"]
mod system;
#[cfg(windows)]
#[path = "windows/mod.rs"]
mod system;

pub use system::can;
pub(crate) use system::clock;
pub(crate) use system::cloud;
pub(crate) use system::confine;
pub(crate) use system::dates;
pub(crate) use system::disk;
pub use system::extents;
pub(crate) use system::folder;
pub(crate) use system::internet;
pub(crate) use system::known;
pub(crate) use system::letters;
#[cfg(all(test, windows))]
pub(crate) use system::links;
pub use system::memory;
pub(crate) use system::mounts;
pub use system::network;
pub(crate) use system::output;
pub(crate) use system::people;
pub use system::pipes;
pub(crate) use system::places;
pub(crate) use system::process;
pub use system::random;
pub use system::signals;
pub use system::terminal;
pub(crate) use system::watch;

/// What only this system has, for the `sys` folders of other crates.
///
/// - `administrator`: changes to files that the system asks a person to allow
/// - `alone`: a turn that the programs of one person take, where files are not what they change
/// - `desktop`: what a system that is its own desktop does for programs, where elsewhere one is
///   asked over D-Bus
/// - `digest`: checksums, which elsewhere are what programs are for
/// - `door`: a named pipe for one person, where sockets do not say who is there
/// - `icons`: the icons that the system shows for files
/// - `peer`: who is at the other end of a socket
/// - `registry`: the few settings of the system that Maia writes when the person asks for it
/// - `streams`: small notes that a disk keeps beside the content of a file
pub mod own {
    #[cfg(windows)]
    pub use super::system::administrator;
    #[cfg(windows)]
    pub use super::system::alone;
    #[cfg(not(target_os = "linux"))]
    pub use super::system::desktop;
    #[cfg(not(target_os = "linux"))]
    pub use super::system::digest;
    #[cfg(windows)]
    pub use super::system::door;
    #[cfg(not(target_os = "linux"))]
    pub use super::system::icons;
    #[cfg(windows)]
    pub use super::system::listeners;
    #[cfg(unix)]
    pub use super::system::peer;
    #[cfg(windows)]
    pub use super::system::pictures;
    #[cfg(not(target_os = "linux"))]
    pub use super::system::programs;
    #[cfg(windows)]
    pub use super::system::registry;
    #[cfg(windows)]
    pub use super::system::streams;
    #[cfg(not(target_os = "linux"))]
    pub use super::system::trash;
}

/// Whom a confined program may still talk to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sockets {
    /// Nobody.
    None,
    /// Its own parts, over sockets it makes itself. It cannot connect to one, which is what it
    /// takes to have the desktop start a program for it. A message to one that takes them from
    /// anybody, such as the log of the system, still gets through.
    Own,
    /// Programs on this computer: one that plays sound or has a window needs them. That goes for
    /// every one that listens at a path, those that start other programs too, so this stops a
    /// program that means harm only from reaching the network.
    Local,
}

/// Who reads what is typed on a [`terminal`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InFront {
    /// The program that was started on it.
    Itself,
    /// One that this has started.
    Another,
    /// One of them. The system does not say which.
    Either,
}
