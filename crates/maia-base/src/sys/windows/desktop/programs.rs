//! The programs that open files with some ending, as the shell of Windows lists them.

use std::ffi::OsStr;
use std::io;
use std::path::PathBuf;
use std::ptr::null_mut;

use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    ASSOC_FILTER_RECOMMENDED, ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_FRIENDLYAPPNAME,
    AssocQueryStringW, BHID_DataObject, IAssocHandler, SHAssocEnumHandlers,
    SHCreateShellItemArrayFromIDLists, SHParseDisplayName,
};
use windows::core::{PCWSTR, PWSTR};

use super::open::known;
use super::{Shell, taken};
use crate::sys::system::wide::{error, pointer, text};

/// More programs than this for one ending are not listed.
const MOST: usize = 40;

/// A program that opens files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// What tells it from the others.
    pub id: String,
    /// What it is called.
    pub name: String,
}

/// The programs for files with the ending `ending`, given without its dot, the usual one first.
pub fn programs_for(ending: &OsStr) -> Vec<Program> {
    let _shell = Shell::ready();
    let mut programs: Vec<Program> = handlers(ending)
        .into_iter()
        .map(|(program, _)| program)
        .collect();
    let usual = usual(ending);
    let at = programs
        .iter()
        .position(|program| Some(&program.name) == usual.as_ref());
    if let Some(at) = at {
        let usual = programs.remove(at);
        programs.insert(0, usual);
    }
    programs
}

/// Opens `files` with the program `id`, one of those for the ending of the first.
pub fn open_with(id: &str, files: &[PathBuf]) -> io::Result<()> {
    let _shell = Shell::ready();
    let ending = files
        .first()
        .and_then(|file| file.extension())
        .unwrap_or_default();
    let handler = handlers(ending)
        .into_iter()
        .find(|(program, _)| program.id == id);
    let (_, handler) = handler.ok_or(io::ErrorKind::NotFound)?;
    let files = bundle(files)?;
    // SAFETY: both are objects of this thread, which is ready for them.
    unsafe { handler.Invoke(&files) }.map_err(|why| error(&why))
}

fn handlers(ending: &OsStr) -> Vec<(Program, IAssocHandler)> {
    let mut found = Vec::new();
    let Some(ending) = dotted(ending) else {
        return found;
    };
    // SAFETY: the text lives until the call is back.
    let Ok(list) = (unsafe { SHAssocEnumHandlers(pointer(&ending), ASSOC_FILTER_RECOMMENDED) })
    else {
        return found;
    };
    while found.len() < MOST {
        let mut one = [None];
        // SAFETY: the list writes at most as many as there is room for.
        let answer = unsafe { list.Next(&mut one, None) };
        let [Some(handler)] = one else { break };
        if answer.is_err() {
            break;
        }
        // SAFETY: both give a text that is the caller's to free.
        let (id, name) = unsafe {
            (
                handler.GetName().ok().and_then(|text| taken(text)),
                handler.GetUIName().ok().and_then(|text| taken(text)),
            )
        };
        if let (Some(id), Some(name)) = (id, name) {
            found.push((Program { id, name }, handler));
        }
    }
    found
}

/// The name of the program that opens such files when they are opened.
fn usual(ending: &OsStr) -> Option<String> {
    let ending = dotted(ending)?;
    let mut name = [0_u16; 512];
    let mut length = name.len() as u32;
    // SAFETY: the text lives until the call is back, which writes no more than `length` letters.
    let answer = unsafe {
        AssocQueryStringW(
            ASSOCF_INIT_IGNOREUNKNOWN,
            ASSOCSTR_FRIENDLYAPPNAME,
            pointer(&ending),
            PCWSTR::null(),
            Some(PWSTR(name.as_mut_ptr())),
            &raw mut length,
        )
    };
    // The end that is counted is no letter.
    let letters = name.get(..(length as usize).saturating_sub(1))?;
    answer.is_ok().then(|| String::from_utf16_lossy(letters))
}

fn dotted(ending: &OsStr) -> Option<windows::core::HSTRING> {
    if ending.is_empty() {
        return None;
    }
    let mut dotted = std::ffi::OsString::from(".");
    dotted.push(ending);
    text(&dotted).ok()
}

/// Files as the shell hands them to programs.
fn bundle(files: &[PathBuf]) -> io::Result<IDataObject> {
    /// Items of the shell, freed when it is done with them.
    struct Items(Vec<*const ITEMIDLIST>);

    impl Drop for Items {
        fn drop(&mut self) {
            for item in &self.0 {
                // SAFETY: each came from `SHParseDisplayName` and is freed once.
                unsafe { CoTaskMemFree(Some(item.cast())) };
            }
        }
    }

    let mut items = Items(Vec::new());
    for file in files {
        let path = text(known(file)?.as_os_str())?;
        let mut item: *mut ITEMIDLIST = null_mut();
        // SAFETY: the text lives until the call is back, which sets `item` when it worked.
        unsafe { SHParseDisplayName(pointer(&path), None, &raw mut item, 0, None) }
            .map_err(|why| error(&why))?;
        items.0.push(item);
    }
    // SAFETY: the items are alive until the end of this function; the list copies them.
    let bundle = unsafe {
        SHCreateShellItemArrayFromIDLists(&items.0)
            .and_then(|list| list.BindToHandler(None, &BHID_DataObject))
    };
    bundle.map_err(|why| error(&why))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_opens_a_text_has_a_name() {
        let programs = programs_for(OsStr::new("txt"));
        assert!(
            programs
                .iter()
                .all(|it| !it.id.is_empty() && !it.name.is_empty())
        );
        assert_eq!(programs_for(OsStr::new("")), []);
        let why = open_with("no such program", &["C:\\x.txt".into()]).unwrap_err();
        assert_eq!(why.kind(), io::ErrorKind::NotFound);
    }
}
