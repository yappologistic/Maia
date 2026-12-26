use std::path::PathBuf;

pub(crate) use super::system::program::*;

/// The file of a program that runs stays where it is.
pub(crate) fn at_its_path(file: PathBuf) -> PathBuf {
    file
}
