//! GitHub: a person's profile with what they did lately, and people's pictures.
//!
//! The profile comes through GitHub's own `gh`, signed in by the person; Maia never sees the
//! token, and asks only questions that change nothing. Pictures and the badges, which no such
//! question gives, are fetched with `curl` like any visitor would, without settings or
//! passwords of the person's.

mod address;
mod badges;
mod page;
mod pictures;
mod profile;
#[cfg(test)]
mod tests;
mod web;

pub use badges::{Badge, Tier};
pub use page::{ItemFile, Page, Trouble};
pub use pictures::Pictures;
pub use profile::{Day, Item, ItemKind, Language, Person, Profile};
