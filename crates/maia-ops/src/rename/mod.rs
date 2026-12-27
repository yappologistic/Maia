//! New names for files: [typed](Fields) for one or many at once, or [made by rules](Batch). Both
//! end in the plan of a [`Task::Rename`](crate::Task::Rename).

mod apply;
mod batch;
mod case;
mod fields;
mod problem;
#[cfg(test)]
mod tests;
mod text;

pub(crate) use apply::run;
pub use batch::{Batch, Row, Rules, TAG_WORDS};
pub use case::Case;
pub use fields::{Edit, Field, Fields, Insert};
pub use problem::{Problem, Taken};
