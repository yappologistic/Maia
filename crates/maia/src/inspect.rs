//! What is shown of single files: the panel beside a list, the viewer over the window, and the
//! small pictures in lists.
//!
//! A panel whose inspector is open has an [`Inspector`]. It is told what the keyboard is at, has
//! that read on another thread, and keeps what came of it, a [`Show`]. Each kind of file has a
//! module here with a type of its own.

mod bar;
mod base;
mod book;
mod bytes;
mod canvas;
mod code;
mod contents;
mod edit;
mod facts;
mod film;
mod font;
mod frame;
mod grid;
pub mod hand;
mod kit;
mod leaves;
mod load;
mod options;
mod page;
pub mod paper;
mod picture;
pub mod pictures;
mod quick;
mod readme;
mod shaped;
mod show;
mod sign;
mod signs;
mod subject;
mod text;
mod textures;
mod tree;
mod turn;
mod viewing;
mod wait;

pub use frame::beside;
pub use pictures::time_of;
pub use readme::card as readme;
pub use signs::{ROW, mac_sheet, plain_sign, sign_apart, sign_of, thumbnail};
pub use turn::Inspect;
#[cfg(any(test, feature = "pictures"))]
pub(crate) use viewing::Pointer;
pub use viewing::is_picture;
