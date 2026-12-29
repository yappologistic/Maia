//! Places are made and compared for folders that are there, and for those that nobody can reach.

use std::time::{Duration, Instant};

use windows::Win32::System::Com::IBindCtx;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Downloads, ILIsEqual, SHGetKnownFolderPath,
};

use super::*;
use crate::sys::system::apartment::Apartment;

/// The folder at `path`, at the place that programs get for it.
fn item(path: &Path) -> Item {
    Item::all(path).swap_remove(0)
}

#[test]
fn a_folder_of_a_computer_that_does_not_answer_keeps_nobody() {
    let _shell = Apartment::enter().unwrap();
    let began = Instant::now();
    // An address that is kept for documentation: nothing is there.
    let path = PathBuf::from(r"\\192.0.2.1\share\folder");
    let folder = item(&path);
    let file = item(&folder.path.join("a.txt"));
    let last = unsafe { windows::Win32::UI::Shell::ILFindLastID(file.list.as_ptr().cast()) };
    let found = unsafe { folder.path_in(last) }.unwrap();
    assert_eq!(found, folder.path.join("a.txt"));
    folder.place().unwrap();
    assert!(
        began.elapsed() < Duration::from_secs(3),
        "{:?}",
        began.elapsed()
    );
}

#[test]
fn a_file_at_the_top_of_a_drive_is_in_it() {
    let _shell = Apartment::enter().unwrap();
    let top = item(Path::new(r"C:\"));
    let file = item(Path::new(r"C:\a.txt"));
    let last = unsafe { windows::Win32::UI::Shell::ILFindLastID(file.list.as_ptr().cast()) };
    assert_eq!(
        unsafe { top.path_in(last) }.unwrap(),
        Path::new(r"C:\a.txt")
    );
}

#[test]
fn what_is_deeper_or_nothing_is_not_in_the_folder() {
    let _shell = Apartment::enter().unwrap();
    let top = item(Path::new(r"C:\"));
    let deep = item(Path::new(r"C:\one"));
    let file = item(Path::new(r"C:\one\a.txt"));
    // The last two items of the three behind the drive: what "one\a.txt" is below "C:\".
    let above = unsafe { ILGetSize(Some(top.list.as_ptr().cast())) } as usize - 2;
    let below = file.list[above..].to_vec();
    assert!(unsafe { top.path_in(below.as_ptr().cast()) }.is_err());
    assert!(unsafe { deep.path_in(std::ptr::null()) }.is_err());
}

#[test]
fn a_program_finds_the_folder_by_every_place_that_windows_has_for_it() {
    let _shell = Apartment::enter().unwrap();
    let mut paths = vec![PathBuf::from(r"C:\Windows")];
    for folder in [FOLDERID_Desktop, FOLDERID_Downloads] {
        let path = unsafe { SHGetKnownFolderPath(&raw const folder, KF_FLAG_DONT_VERIFY, None) };
        paths.push(unsafe { path.unwrap().to_hstring() }.to_os_string().into());
    }
    for path in paths.into_iter().filter(|path| path.is_dir()) {
        let place = HSTRING::from(path.as_os_str());
        let asked = |context: Option<&IBindCtx>| unsafe {
            let mut item = null_mut();
            SHParseDisplayName(&place, context, &raw mut item, 0, None).unwrap();
            item
        };
        let ours = Item::all(&path);
        let bare = unsafe { CreateBindCtx(0) }.unwrap();
        for item in [asked(None), asked(Some(&bare))]
            .into_iter()
            .chain(known(&place))
        {
            let same = |our: &Item| unsafe { ILIsEqual(our.list.as_ptr().cast(), item) }.as_bool();
            assert!(ours.iter().any(same), "{}", path.display());
            unsafe { CoTaskMemFree(Some(item.cast())) };
        }
        assert!(
            ours.iter()
                .all(|our| our.path == path && our.written == path)
        );
    }
}
