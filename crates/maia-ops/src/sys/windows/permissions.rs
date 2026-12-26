//! Files have no permission bits here, and changing them is not offered.

use std::io;
use std::path::Path;

use crate::job::state::State;
use crate::permissions::{Change, Permitted};

pub(crate) fn apply(
    top: &Path,
    _change: &Change,
    _deep: bool,
    _state: &State,
    _changed: &mut Vec<Permitted>,
    mut failed: impl FnMut(&Path, io::Error),
) {
    failed(top, io::ErrorKind::Unsupported.into());
}

pub(crate) fn turn(changed: &[Permitted], _again: bool, state: &State) -> Vec<Permitted> {
    for (path, ..) in changed {
        state.problem(path, &io::ErrorKind::Unsupported.into());
        state.item_done();
    }
    Vec::new()
}
