//! What files say: reading, searching, changing and saving text, and the previews made of it.

pub mod count;
pub mod database;
pub mod diff;
pub mod edit;
pub mod encoding;
pub mod environment;
pub mod find;
pub mod follow;
pub mod language;
pub mod large;
pub mod lines;
pub mod markdown;
pub mod preview;
pub mod readme;
pub mod select;
pub mod stamp;
mod sys;
pub mod table;
pub mod tree;
pub mod wrap;

#[cfg(test)]
mod hostile;
#[cfg(test)]
mod testing;
