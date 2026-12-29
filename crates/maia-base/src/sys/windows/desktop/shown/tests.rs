//! What becomes of the list when Windows refuses something, with a list that is not that of Windows.
#![expect(
    clippy::inline_always,
    reason = "written out by the macro of the system's objects"
)]

use std::path::Path;

use windows::Win32::Foundation::{E_FAIL, E_NOTIMPL, VARIANT_BOOL};
use windows::Win32::System::Com::{
    DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO, IDispatch, IDispatch_Impl, ITypeInfo,
};
use windows::Win32::UI::Shell::{
    IShellWindows_Impl, ShellWindowFindWindowOptions, ShellWindowTypeConstants,
};
use windows::core::{GUID, IUnknown, PCWSTR, Ref};
use windows_core::implement;

use super::*;

/// What is in the list, and the calls that it refuses, counted from the first that asks for one.
#[derive(Default)]
struct Kept {
    there: Vec<i32>,
    last: i32,
    refused_places: Vec<i32>,
    refused_folders: Vec<i32>,
}

#[implement(IShellWindows)]
struct Fake(Arc<Mutex<Kept>>);

impl IShellWindows_Impl for Fake_Impl {
    fn RegisterPending(
        &self,
        _: i32,
        _: *const VARIANT,
        _: *const VARIANT,
        _: ShellWindowTypeConstants,
    ) -> Answer<i32> {
        let mut kept = lock(&self.0);
        kept.last += 1;
        let number = kept.last;
        if kept.refused_places.contains(&number) {
            return Err(E_FAIL.into());
        }
        kept.there.push(number);
        Ok(number)
    }

    fn Register(&self, _: Ref<'_, IDispatch>, _: i32, _: ShellWindowTypeConstants) -> Answer<i32> {
        Ok(lock(&self.0).last)
    }

    fn Revoke(&self, number: i32) -> Answer<()> {
        lock(&self.0).there.retain(|&one| one != number);
        Ok(())
    }

    fn OnNavigate(&self, number: i32, _: *const VARIANT) -> Answer<()> {
        if lock(&self.0).refused_folders.contains(&number) {
            return Err(E_FAIL.into());
        }
        Ok(())
    }

    fn Count(&self) -> Answer<i32> {
        Err(E_NOTIMPL.into())
    }

    fn Item(&self, _: &VARIANT) -> Answer<IDispatch> {
        Err(E_NOTIMPL.into())
    }

    fn _NewEnum(&self) -> Answer<IUnknown> {
        Err(E_NOTIMPL.into())
    }

    fn OnActivated(&self, _: i32, _: VARIANT_BOOL) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn FindWindowSW(
        &self,
        _: *const VARIANT,
        _: *const VARIANT,
        _: ShellWindowTypeConstants,
        _: *mut i32,
        _: ShellWindowFindWindowOptions,
    ) -> Answer<IDispatch> {
        Err(E_NOTIMPL.into())
    }

    fn OnCreated(&self, _: i32, _: Ref<'_, IUnknown>) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn ProcessAttachDetach(&self, _: VARIANT_BOOL) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }
}

impl IDispatch_Impl for Fake_Impl {
    fn GetTypeInfoCount(&self) -> Answer<u32> {
        Ok(0)
    }

    fn GetTypeInfo(&self, _: u32, _: u32) -> Answer<ITypeInfo> {
        Err(E_NOTIMPL.into())
    }

    fn GetIDsOfNames(
        &self,
        _: *const GUID,
        _: *const PCWSTR,
        _: u32,
        _: u32,
        _: *mut i32,
    ) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn Invoke(
        &self,
        _: i32,
        _: *const GUID,
        _: u32,
        _: DISPATCH_FLAGS,
        _: *const DISPPARAMS,
        _: *mut VARIANT,
        _: *mut EXCEPINFO,
        _: *mut u32,
    ) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }
}

#[test]
fn a_folder_that_windows_refuses_keeps_no_other_out_and_leaves_nothing() {
    let _shell = Apartment::enter().unwrap();
    let folders = [r"C:\one", r"C:\two", r"C:\three"];
    let folders = folders.map(|path| Arc::new(Item::all(Path::new(path)).swap_remove(0)));
    let kept = Arc::new(Mutex::new(Kept::default()));
    let windows: IShellWindows = Fake(Arc::clone(&kept)).into();
    let put = || register(&windows, HWND::default(), &folders, &Arc::default());
    assert_eq!(put().unwrap(), [1, 2, 3]);
    lock(&kept).refused_places = vec![4];
    lock(&kept).refused_folders = vec![5];
    assert_eq!(put().unwrap(), [6]);
    assert_eq!(lock(&kept).there, [1, 2, 3, 6]);
    lock(&kept).refused_folders = vec![7, 8, 9];
    put().unwrap_err();
    assert_eq!(lock(&kept).there, [1, 2, 3, 6]);
}
