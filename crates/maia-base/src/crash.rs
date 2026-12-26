//! The crash log: a line for whatever ended the program against its will.

use std::fs::OpenOptions;
use std::io::Write;

/// The crash log starts again when it is this long.
const LONGEST: u64 = 256 << 10;

/// Adds a line with the time to the crash log.
pub fn log(message: &str) {
    let path = crate::sys::log::path();
    let full = std::fs::metadata(&path).is_ok_and(|about| about.len() > LONGEST);
    let _ = path.parent().map(std::fs::create_dir_all);
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .append(!full)
        .truncate(full)
        .open(path);
    if let Ok(mut file) = file {
        // There is nowhere left to say that the log could not be written.
        let _ = writeln!(file, "{} {message}", crate::time::now());
    }
}
