//! What a file is, which programs open it, and starting them.

mod known;
mod magic;
mod types;

use std::collections::HashMap;

pub use crate::sys::programs::{
    Application, Applications, Catalogue, Described, Foreign, Launcher,
};
pub use types::{Shape, Types};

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

/// What the system calls a file with this `ending`, which goes without its dot; without one, a file
/// that it knows nothing of. `None` where it has no words of its own for that. Only macOS is asked,
/// and that may take a while.
pub fn words_of_system(ending: &str) -> Option<String> {
    if ending.is_empty() {
        crate::sys::kinds::of_any()
    } else {
        crate::sys::kinds::of_ending(ending)
    }
}

/// The type of folders.
pub const FOLDER: &str = "inode/directory";
/// The type of what nothing is known about.
pub const UNKNOWN: &str = "application/octet-stream";
