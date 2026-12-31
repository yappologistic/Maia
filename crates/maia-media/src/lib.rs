//! Turns files into pictures and facts: thumbnails, previews, icons, and what a photo, a film,
//! a font or a book says about itself.
//!
//! Nothing here draws. Pictures are handed over as [`Pixels`], everything else as plain values,
//! and settings come in as parameters. What takes a while runs on threads of its own: the
//! interface asks for it with every frame, never waits, and is woken through a
//! [`maia_base::Wake`] when there is something new.
//!
//! - [`thumbnail`], [`icons`], [`facts`] and [`colours`] serve lists of files.
//! - [`preview`], [`viewer`], [`animation`], [`media`] and [`camera`] show one file.
//! - [`calendar`] and [`peek`] arrange pictures by day and show what is in a folder.
//! - [`picture`], [`photo_tools`], [`exif`], [`font`], [`office`] and [`books`] read files, and
//!   block while they do.
//!
//! Files come from anywhere. They are read with limits, a picture is refused by its header
//! before memory is taken for it, and other programs get a time limit, are ended once nobody
//! waits for them, and reach neither the network nor files that are not theirs to write.

pub mod animation;
mod answers;
pub mod books;
pub mod calendar;
pub mod camera;
pub mod colours;
pub mod exif;
pub mod facts;
pub mod font;
#[cfg(test)]
mod hostile;
pub mod icons;
pub mod media;
pub mod office;
pub mod peek;
pub mod photo_tools;
pub mod picture;
mod pixels;
pub mod preview;
mod sys;
#[cfg(test)]
mod testing;
pub mod thumbnail;
pub mod viewer;

pub use pixels::{Pixels, number};
