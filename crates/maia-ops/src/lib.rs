//! The engine that changes files: copying, moving, deleting, the trash, archives, conversions,
//! renaming in numbers, and taking any of it back.
//!
//! Everything goes through an [`Engine`]: a [`Task`] given to it becomes a [`Job`] on a thread of
//! its own, which is watched, paused, answered and cancelled from the outside and ends with an
//! [`Outcome`]. Three rules hold throughout:
//!
//! * Nothing is written over. What a new thing replaces goes to the trash, after the new one is
//!   whole, and the two change places in one step. Only where a disk can have no trash is it
//!   deleted, and the [`Outcome`] says so.
//! * Nothing half done looks finished. Whatever is made has a hidden name until it is whole, and
//!   an interrupted job takes away what it made and nothing else.
//! * An original goes last: after its copy is on the other disk, and read back when asked for.

pub mod administrator;
pub mod archive;
pub mod checksum;
pub mod compare;
pub mod convert;
mod copy;
mod crew;
pub mod destination;
mod ffmpeg;
#[cfg(test)]
mod fixture;
mod job;
mod landing;
mod magick;
mod measure;
pub mod music;
pub mod paste;
pub mod permissions;
pub mod picture;
mod place;
mod remove;
pub mod rename;
mod renew;
pub mod scrub;
mod side_by_side;
mod stage;
mod sys;
pub mod tidy;
mod transfer;
mod trash;
pub mod undo;

pub use job::{
    Answer, Changed, Clash, Conflict, Count, Engine, Job, Label, Locked, Note, Outcome, Phase,
    Problem, Progress, Reason, Remark, Task, Verb, amount, clashes, compared, named, summary,
    time_left,
};
pub use measure::{Size, size_of};
pub use transfer::Transfer;
pub use trash::{Item, NoTrash, Trash};

#[cfg(test)]
mod tests;
