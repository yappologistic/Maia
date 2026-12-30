//! The folders everybody has, such as the one for documents: people move them, and services
//! that keep a copy of them do.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures,
    FOLDERID_Public, FOLDERID_Templates, FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
};
use windows::core::GUID;

use crate::paths::{self, Known};

/// What the folder for films is called.
pub(crate) const FILMS: &str = "Videos";

/// Where `known` is. The system knows it of its own person only, whose home folder `home` has to
/// be.
pub(crate) fn folder(known: Known, home: &Path, _: &Path) -> Option<PathBuf> {
    if home != paths::home() {
        return None;
    }
    // SAFETY: the number of the folder lives through the call, which answers with a text of its
    // own that ends in a nul.
    let answer = unsafe { SHGetKnownFolderPath(id(known), KF_FLAG_DEFAULT, None) }.ok()?;
    // SAFETY: as above; it is read before it is given back, which is ours to do, once.
    let path = unsafe {
        let path = OsString::from_wide(answer.as_wide());
        CoTaskMemFree(Some(answer.as_ptr().cast()));
        path
    };
    Some(path.into())
}

/// The number that Windows has for `known`.
pub(super) fn id(known: Known) -> &'static GUID {
    match known {
        Known::Desktop => &FOLDERID_Desktop,
        Known::Downloads => &FOLDERID_Downloads,
        Known::Documents => &FOLDERID_Documents,
        Known::Music => &FOLDERID_Music,
        Known::Pictures => &FOLDERID_Pictures,
        Known::Videos => &FOLDERID_Videos,
        Known::Templates => &FOLDERID_Templates,
        Known::Public => &FOLDERID_Public,
    }
}
