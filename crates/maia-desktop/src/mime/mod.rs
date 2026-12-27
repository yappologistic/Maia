//! What a file is, which programs open it, and starting them.

mod known;
mod magic;
mod types;

use std::collections::HashMap;

pub use crate::sys::programs::{
    Application, Applications, Catalogue, Described, Foreign, Launcher,
};
pub use types::{Shape, Types, short_kind};

/// Where each of `programs` comes from when another has the same name, which tells them apart.
pub fn origins(programs: &[&Application]) -> Vec<Option<String>> {
    let mut many: HashMap<&str, usize> = HashMap::new();
    for program in programs {
        *many.entry(&program.name).or_default() += 1;
    }
    let is_shared = |name: &str| many.get(name).is_some_and(|&many| many > 1);
    let origin = |it: &&Application| is_shared(&it.name).then(|| it.origin());
    programs.iter().map(origin).collect()
}

/// The type of folders.
pub const FOLDER: &str = "inode/directory";
/// The type of what nothing is known about.
pub const UNKNOWN: &str = "application/octet-stream";
