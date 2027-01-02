//! Folders as Maia sees them: read quickly, kept small, sorted, grouped, searched and watched.
//!
//! * [`walk`] visits every folder below one, on several threads; [`gather`] reads places with it.
//! * [`listing::Listing`] holds what was read, in a few dozen bytes an item.
//! * [`view`] turns a listing into the rows shown: what is hidden, the filter, the order, groups
//!   and the unfolded tree. It is a pure function, so a big one runs on a worker.
//! * [`query`] is the language of the filter and of smart folders, [`fuzzy`] its matcher.
//! * [`stats`], [`tags`] and [`origin`] learn what costs more than a listing should, off the frame.
//! * [`watch`] says when a folder changed; [`mounts`] what is mounted where.

pub mod facts;
pub mod filled;
pub mod fuzzy;
pub mod gather;
pub mod group;
pub mod kind;
pub mod learn;
pub mod listing;
pub mod look;
pub mod marks;
pub mod mounts;
mod order;
pub mod origin;
pub mod query;
pub mod smart;
pub mod stats;
mod sys;
pub mod tags;
mod unseen;
pub mod view;
pub mod walk;
pub mod watch;
