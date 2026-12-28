//! Which applications there are, which of them open what, and starting them, as the desktop's own
//! specifications have it: desktop entries and MIME application lists.

mod applications;
pub(crate) mod before;
mod defaults;
mod entry;
mod exec;
mod launch;
mod terminal;
#[cfg(test)]
mod tests;

pub use applications::{Applications, Catalogue};
pub(crate) use defaults::{current_default, set_default};
pub use entry::Application;
#[cfg(test)]
pub(crate) use entry::Entry;
#[cfg(test)]
pub(crate) use exec::commands;
pub use launch::{Described, Foreign, Launcher};
