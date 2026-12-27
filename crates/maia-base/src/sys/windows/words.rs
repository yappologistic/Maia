//! What this system calls things. They are macros, so that `concat!` can make them part of a longer
//! text; [`crate::words`] has them as constants.

/// Where files go that are deleted, as a name.
#[macro_export]
macro_rules! bin {
    () => {
        "Recycle Bin"
    };
}

/// The same within a sentence.
#[macro_export]
macro_rules! the_bin {
    () => {
        "the Recycle Bin"
    };
}

/// That a disk has none, as a sentence without its end.
#[macro_export]
macro_rules! no_bin {
    () => {
        "There is no Recycle Bin there"
    };
}

/// The key that commands are given with, before the one it is held for.
#[macro_export]
macro_rules! command_key {
    () => {
        "Ctrl+"
    };
}

/// The same in a terminal, whose programs want some of these keys for themselves.
#[macro_export]
macro_rules! terminal_key {
    () => {
        "Ctrl+Shift+"
    };
}
