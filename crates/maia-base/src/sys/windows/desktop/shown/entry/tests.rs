//! What Windows and scripts ask of an entry, asked here. None of it is in the list of Windows.

use std::path::Path;

use windows::Win32::System::Com::{CoTaskMemFree, DISPATCH_PROPERTYGET};
use windows::Win32::UI::Shell::{SHParseDisplayName, SVSI_FOCUSED};
use windows::core::{HSTRING, w};

use super::*;
use crate::sys::system::apartment::Apartment;

/// An entry for `folder`, and where its files go.
fn entry(folder: &Path) -> (IWebBrowserApp, Arc<Mutex<Chosen>>) {
    let chosen = Arc::default();
    let entry = Entry::new(
        Arc::new(Item::all(folder).swap_remove(0)),
        0,
        Arc::clone(&chosen),
    );
    (ComObject::new(entry).to_interface(), chosen)
}

/// The view in which a program chooses files.
fn view(entry: &IWebBrowserApp) -> Answer<IShellView> {
    unsafe {
        let services: IServiceProvider = entry.Document()?.cast()?;
        services.QueryService(&IFolderView::IID)
    }
}

/// Asks it to choose `file`, the way a program does that wants it shown.
fn choose(entry: &IWebBrowserApp, file: &Path, how: i32) -> Answer<()> {
    let mut whole: *mut ITEMIDLIST = null_mut();
    unsafe {
        SHParseDisplayName(
            &HSTRING::from(file.as_os_str()),
            None,
            &raw mut whole,
            0,
            None,
        )?;
        let last = windows::Win32::UI::Shell::ILFindLastID(whole);
        let answer = view(entry)?.SelectItem(last, how as u32);
        CoTaskMemFree(Some(whole.cast()));
        answer
    }
}

#[test]
fn a_program_chooses_files_in_the_folder_that_is_shown() {
    let _shell = Apartment::enter().unwrap();
    let dir = maia_testkit::TempFolder::new();
    let folder = dir.path().canonicalize().unwrap().join("Letters");
    let folder = crate::sys::system::wide::plain(&folder);
    std::fs::create_dir(&folder).unwrap();
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(folder.join(name), "").unwrap();
    }
    // Maia may have been told of the folder in other letters than it is written with.
    let known = folder.with_file_name("LETTERS");
    let (entry, chosen) = entry(&known);
    let first = SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0 | SVSI_FOCUSED.0;
    choose(&entry, &folder.join("a.txt"), first).unwrap();
    choose(&entry, &folder.join("b.txt"), SVSI_SELECT.0).unwrap();
    assert_eq!(
        lock(&chosen).files,
        ["a.txt", "b.txt"].map(|name| known.join(name))
    );
    assert!(lock(&chosen).last.is_some());
    // What is no file changes nothing, and what another program chose elsewhere stays.
    let elsewhere = PathBuf::from(r"C:\Windows\a.txt");
    let nothing = ITEMIDLIST::default();
    unsafe {
        view(&entry)
            .unwrap()
            .SelectItem(&raw const nothing, first as u32)
    }
    .unwrap_err();
    assert_eq!(lock(&chosen).files.len(), 2);
    lock(&chosen).files.push(elsewhere.clone());
    choose(&entry, &folder.join("c.txt"), first).unwrap();
    assert_eq!(lock(&chosen).files, [elsewhere, known.join("c.txt")]);
}

#[test]
fn no_other_service_is_there() {
    let _shell = Apartment::enter().unwrap();
    let (entry, _) = entry(Path::new(r"C:\"));
    unsafe {
        let services: IServiceProvider = entry.Document().unwrap().cast().unwrap();
        let other = services.QueryService::<IShellBrowser>(&IShellBrowser::IID);
        assert_eq!(other.unwrap_err().code(), E_NOINTERFACE);
        assert_eq!(entry.Quit().unwrap_err().code(), E_NOTIMPL);
    }
}

#[test]
fn a_script_that_goes_through_all_windows_gets_the_folder_by_name() {
    let _shell = Apartment::enter().unwrap();
    let dir = maia_testkit::TempFolder::new();
    let (entry, _) = entry(dir.path());
    let script: IDispatch = entry.into();
    let (mut number, mut answer) = (0, VARIANT::default());
    let nothing = DISPPARAMS::default();
    unsafe {
        let name = w!("LocationURL");
        script
            .GetIDsOfNames(&GUID::zeroed(), &raw const name, 1, 0, &raw mut number)
            .unwrap();
        script
            .Invoke(
                number,
                &GUID::zeroed(),
                0,
                DISPATCH_PROPERTYGET,
                &raw const nothing,
                Some(&raw mut answer),
                None,
                None,
            )
            .unwrap();
    }
    // Text is what an address is given as.
    let address =
        unsafe { String::from_utf16_lossy(&answer.Anonymous.Anonymous.Anonymous.bstrVal) };
    assert_eq!(uri::to_path(&address).unwrap(), dir.path());
}
