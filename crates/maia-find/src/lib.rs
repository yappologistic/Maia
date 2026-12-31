//! Everything in Maia that looks through many files: names, text, meaning, copies, sizes, and
//! what a project or a snapshot holds.
//!
//! Nothing here draws. A search is started with plain values and a [`maia_base::Wake`], runs on
//! threads of its own, and is asked for what is new whenever the wake was called; dropping it
//! ends it. The rest are plain functions that read the disk, for a worker of the caller.

#![cfg_attr(
    test,
    expect(
        clippy::string_slice,
        reason = "a test that cuts a letter in two fails, as it should"
    )
)]

pub mod builds;
pub mod code;
pub mod contents;
pub mod disks;
pub mod dupes;
pub mod free_up;
mod gather;
pub mod growth;
pub mod holders;
#[cfg(test)]
mod hostile;
pub mod jump;
pub mod meaning;
pub mod names;
mod parallel;
pub mod pattern;
pub mod project;
pub mod projects;
pub mod quick;
mod read;
pub mod rules;
mod sized;
pub mod space;
mod sys;
pub mod tasks;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
pub mod versions;
