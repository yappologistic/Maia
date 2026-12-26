//! Printing with the programs that are set for the files, on the printer that Windows is set to.

use std::path::PathBuf;

use maia_base::own::desktop;
use maia_base::say;
use maia_base::tool::Tools;

use crate::send::print::Printers;

pub(crate) fn is_possible(_: &Tools) -> bool {
    true
}

/// The one that Windows is set to.
pub(crate) fn printers(_: &Tools) -> Printers {
    let names: Vec<String> = desktop::printer().into_iter().collect();
    let default = (!names.is_empty()).then_some(0);
    Printers { names, default }
}

/// Has each of `files` printed. How many copies is asked by the program that does it, if at all.
pub(crate) fn send(_: &Tools, printer: &str, _: u32, files: &[PathBuf]) -> Result<String, String> {
    for file in files {
        desktop::print(file).map_err(|why| {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            format!("Couldn't print {name}: {}", say::error(&why))
        })?;
    }
    Ok(format!("Sent to {printer}"))
}
