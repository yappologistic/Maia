//! Maia's place in the desktop of the system it runs on.
//!
//! The modules here are the same everywhere. What differs is in `sys`: a folder for each system,
//! all with the same functions.

pub mod action;
pub mod appearance;
pub mod devices;
pub mod drives;
pub mod editor;
mod glob;
pub mod join;
pub mod mime;
pub mod needs;
pub mod network;
pub mod phone;
pub mod picker;
pub mod place;
pub mod portal;
pub mod program;
pub mod secret;
pub mod send;
pub mod single;
mod sys;
#[cfg(test)]
mod testing;
pub mod update;
pub mod wallpaper;
pub mod window;
