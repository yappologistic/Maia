//! Everything Maia knows and does with git and GitHub: marks for changed files, the history,
//! diffs, commits, branches, what is sent and fetched, and what of it can be shared.
//!
//! Nothing here draws. Questions block and belong on a worker; [`job::Job`] is one, and the
//! models that a page is drawn from ([`status::Statuses`]) bring their own.
//!
//! A repository may come from anywhere, so none of the programs its settings name run unless
//! the person agreed to them. Nothing is pushed, discarded or reset but by the call that says so.

mod absorbed;
pub mod act;
pub mod blame;
pub mod branches;
pub mod changed;
pub mod commit;
pub mod compare;
pub mod diff;
mod git;
pub mod github;
mod guard;
mod hash;
pub mod history;
mod hooks;
pub mod job;
mod locks;
mod paths;
pub mod people;
mod reach;
mod repository;
pub mod share;
pub mod status;
#[cfg(test)]
mod testing;
pub mod tree;
mod versions;
mod words;
pub mod work;

pub use guard::{OwnProgram, Runs};
pub use locks::OldLock;
pub use repository::Repository;
pub use versions::Versions;
