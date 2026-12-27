//! Printing files as they are.

use std::path::PathBuf;

use maia_base::tool::Tools;

use crate::mime::{Shape, Types};
use crate::sys;

/// The printers there are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Printers {
    /// What the system calls them.
    pub names: Vec<String>,
    /// The place in the list of the one that is the default.
    pub default: Option<usize>,
}

/// Whether there is something to print with.
pub fn is_possible(tools: &Tools) -> bool {
    sys::print::is_possible(tools)
}

/// Whether a file of this name can be printed as it is: PDF, PostScript, pictures and text.
pub fn is_printable(types: &Types, name: &str) -> bool {
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
    let known = [
        "pdf", "ps", "eps", "jpg", "jpeg", "png", "gif", "tif", "tiff", "bmp", "pnm", "ppm",
    ];
    known.iter().any(|one| one.eq_ignore_ascii_case(extension))
        || types.is_a(types.of_name(name, Shape::File), "text/plain")
        || types.of_name(name, Shape::File).starts_with("text/")
}

/// Asks for the printers. Blocks; a server on the network may take seconds.
pub fn printers(tools: &Tools) -> Printers {
    sys::print::printers(tools)
}

/// Sends `files`, absolute paths, to `printer` and says how that went. Blocks.
pub fn send(
    tools: &Tools,
    printer: &str,
    copies: u32,
    files: &[PathBuf],
) -> Result<String, String> {
    sys::print::send(tools, printer, copies, files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::Folders;
    use crate::testing::{folder, put};

    #[test]
    fn what_is_printable() {
        let at = folder("printable");
        let folders = Folders::below(&at);
        let table = "50:text/rust:*.rs\n50:text/plain:*.txt\n50:application/x-shellscript:*.sh\n50:application/zip:*.zip\n";
        put(&folders.data.join("mime/globs2"), table);
        put(
            &folders.data.join("mime/subclasses"),
            "application/x-shellscript text/plain\n",
        );
        let types = Types::load(&folders);
        for name in ["a.pdf", "b.PS", "c.jpg", "notes.txt", "main.rs", "run.sh"] {
            assert!(is_printable(&types, name), "{name}");
        }
        for name in ["a.docx", "b.zip", "pdf"] {
            assert!(!is_printable(&types, name), "{name}");
        }
    }
}
