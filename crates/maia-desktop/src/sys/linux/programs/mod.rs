//! Which applications there are, which of them open what, and starting them, as the desktop's own
//! specifications have it: desktop entries and MIME application lists.

mod applications;
mod defaults;
mod entry;
mod exec;
mod launch;
mod terminal;
#[cfg(test)]
mod tests;

pub use applications::{Applications, Catalogue};
pub use defaults::{current_default, set_default};
pub use entry::Application;
#[cfg(test)]
pub(crate) use entry::Entry;
#[cfg(test)]
pub(crate) use exec::commands;
pub use launch::{Described, Launcher};
pub use terminal::held;
