//! The applications that open files with some ending, as macOS lists them.

use std::ffi::OsStr;

use objc2::msg_send;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::{NSArray, NSString, NSURL};

use super::{path_of, workspace};

/// More applications than this for one ending are not listed.
const MOST: usize = 40;

/// An application that opens files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// What tells it from the others: the path of its bundle.
    pub id: String,
    /// What it is called.
    pub name: String,
}

impl Program {
    fn at(url: &NSURL) -> Option<Self> {
        let path = path_of(url)?;
        Some(Self {
            name: path.file_stem()?.to_str()?.to_owned(),
            id: path.to_str()?.to_owned(),
        })
    }
}

/// The applications for files with the ending `ending`, given without its dot, the usual one
/// first.
pub fn programs_for(ending: &OsStr) -> Vec<Program> {
    let Some(ending) = ending.to_str().filter(|ending| !ending.is_empty()) else {
        return Vec::new();
    };
    autoreleasepool(|_| listed(&NSString::from_str(ending)).unwrap_or_default())
}

fn listed(ending: &NSString) -> Option<Vec<Program>> {
    let class = AnyClass::get(c"UTType")?;
    // SAFETY: the class has this method, which takes a text and gives an object or nil.
    let kind: Option<Retained<AnyObject>> =
        unsafe { msg_send![class, typeWithFilenameExtension: ending] };
    let (kind, workspace) = (kind?, workspace()?);
    // SAFETY: there since macOS 12, and Maia needs 13. Each takes the kind and gives an address,
    // which may be nil, or a list of them.
    let (usual, all): (Option<Retained<NSURL>>, Option<Retained<NSArray<NSURL>>>) = unsafe {
        (
            msg_send![&*workspace, URLForApplicationToOpenContentType: &*kind],
            msg_send![&*workspace, URLsForApplicationsToOpenContentType: &*kind],
        )
    };
    let mut programs: Vec<Program> = Vec::new();
    for url in usual
        .into_iter()
        .chain(all.iter().flat_map(|all| all.iter()))
    {
        if let Some(program) = Program::at(&url)
            && !programs.contains(&program)
            && programs.len() < MOST
        {
            programs.push(program);
        }
    }
    Some(programs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_has_an_application() {
        let programs = programs_for(OsStr::new("txt"));
        assert!(
            programs.iter().any(|it| it.name == "TextEdit"),
            "{programs:?}"
        );
        assert_eq!(programs_for(OsStr::new("")), []);
    }
}
