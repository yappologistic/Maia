//! Lists: their sizes, their columns, the tree, and what the pointer does in them.

use maia_config::Command;

use super::Stage;
use crate::list::Mode;

mod aside;
mod bars;
mod boxes;
mod foot;
mod glide;
mod ribbon;
mod sizes;
mod titles;
mod tree;
mod wide;

/// Names that come one after the other: `000.txt` and so on.
fn many(count: usize) -> Vec<String> {
    (0..count).map(|at| format!("{at:03}.txt")).collect()
}

fn stage_of(size: (f32, f32), names: &[String]) -> Stage {
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    Stage::sized(size, &names)
}
