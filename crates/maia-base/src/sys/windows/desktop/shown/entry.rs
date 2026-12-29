//! A folder that Maia shows, as the objects that Windows has for a window of Explorer.
//!
//! It answers what `SHOpenFolderAndSelectItems` asks: the window, its document, the view behind that,
//! and there the files to choose. Programs that go through all windows get the place of the folder
//! too. All else is refused, as a window that shows no folder would.
#![expect(
    clippy::inline_always,
    reason = "written out by the macro of the system's objects"
)]

use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use windows::Win32::Foundation::{
    E_NOINTERFACE, E_NOTIMPL, E_POINTER, HWND, LPARAM, RECT, S_FALSE, SHANDLE_PTR, VARIANT_BOOL,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO, IDispatch,
    IDispatch_Impl, IServiceProvider, IServiceProvider_Impl, ITypeInfo,
};
use windows::Win32::System::Ole::{IOleWindow_Impl, LoadRegTypeLib};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Controls::LPFNSVADDPROPSHEETPAGE;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    _SVGIO, FOLDERSETTINGS, Folder, FolderItem, FolderItems, IFolderView, IShellBrowser,
    IShellDispatch, IShellFolderViewDual, IShellFolderViewDual_Impl, IShellView, IShellView_Impl,
    IWebBrowser_Impl, IWebBrowserApp, IWebBrowserApp_Impl, SVSI_DESELECTOTHERS, SVSI_SELECT, Shell,
};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsWindowVisible, MSG};
use windows::core::{
    BOOL, BSTR, ComObject, ComObjectInterface, GUID, HRESULT, Interface, PCWSTR, Ref,
    Result as Answer,
};
use windows_core::implement;

use super::Chosen;
use super::item::Item;
use crate::uri;
use crate::work::lock;

/// The descriptions of the objects that a script asks for by name, as their makers number them:
/// those of a window, and those of a folder in it.
const WINDOWS: (GUID, u16, u16) = (
    GUID::from_u128(0xeab22ac0_30c1_11cf_a7eb_0000c05bae0b),
    1,
    1,
);
const FOLDERS: (GUID, u16, u16) = (
    GUID::from_u128(0x50a7e9b0_70ef_11d1_b75a_00a0c90564fe),
    1,
    0,
);
/// The most files that are chosen at once. The caller names one after the other, and could go on.
const MOST: usize = 10_000;

/// What `library` says of the object `which`.
fn about(library: (GUID, u16, u16), which: &GUID) -> Answer<ITypeInfo> {
    let (id, major, minor) = library;
    // SAFETY: both numbers live until the calls are back.
    unsafe { LoadRegTypeLib(&raw const id, major, minor, 0)?.GetTypeInfoOfGuid(which) }
}

/// A folder in the window of Maia.
#[derive(Clone)]
struct Place {
    folder: Arc<Item>,
    /// Its number.
    window: i32,
    chosen: Arc<Mutex<Chosen>>,
}

impl Place {
    fn window(&self) -> HWND {
        HWND(self.window as isize as *mut c_void)
    }
}

/// The window.
#[implement(IWebBrowserApp)]
pub(super) struct Entry(Place);

impl Entry {
    /// One whose files go to `chosen`.
    pub(super) fn new(folder: Arc<Item>, window: i32, chosen: Arc<Mutex<Chosen>>) -> Self {
        Self(Place {
            folder,
            window,
            chosen,
        })
    }

    fn rectangle(&self) -> Answer<RECT> {
        let mut room = RECT::default();
        // SAFETY: it writes into a live local. A window that is gone is an error.
        unsafe { GetWindowRect(self.0.window(), &raw mut room) }?;
        Ok(room)
    }
}

impl IDispatch_Impl for Entry_Impl {
    fn GetTypeInfoCount(&self) -> Answer<u32> {
        Ok(1)
    }

    fn GetTypeInfo(&self, _: u32, _: u32) -> Answer<ITypeInfo> {
        about(WINDOWS, &IWebBrowserApp::IID)
    }

    fn GetIDsOfNames(
        &self,
        _: *const GUID,
        names: *const PCWSTR,
        count: u32,
        _: u32,
        numbers: *mut i32,
    ) -> Answer<()> {
        // SAFETY: the caller gives `count` names and room for as many numbers.
        unsafe { about(WINDOWS, &IWebBrowserApp::IID)?.GetIDsOfNames(names, count, numbers) }
    }

    fn Invoke(
        &self,
        member: i32,
        _: *const GUID,
        _: u32,
        how: DISPATCH_FLAGS,
        given: *const DISPPARAMS,
        answer: *mut VARIANT,
        failure: *mut EXCEPINFO,
        wrong: *mut u32,
    ) -> Answer<()> {
        let own = ComObjectInterface::<IWebBrowserApp>::as_interface_ref(self).as_raw();
        // SAFETY: this object is what the description is of, and all else is passed on as the
        // caller gave it. What is given is read, not written.
        unsafe {
            about(WINDOWS, &IWebBrowserApp::IID)?.Invoke(
                own,
                member,
                how,
                given.cast_mut(),
                answer,
                failure,
                wrong,
            )
        }
    }
}

impl IWebBrowser_Impl for Entry_Impl {
    fn Application(&self) -> Answer<IDispatch> {
        Ok(ComObjectInterface::<IWebBrowserApp>::as_interface_ref(self)
            .to_owned()
            .into())
    }

    fn Document(&self) -> Answer<IDispatch> {
        let document: IShellFolderViewDual =
            ComObject::new(Document(self.0.clone())).to_interface();
        Ok(document.into())
    }

    fn Left(&self) -> Answer<i32> {
        Ok(self.rectangle()?.left)
    }

    fn Top(&self) -> Answer<i32> {
        Ok(self.rectangle()?.top)
    }

    fn Width(&self) -> Answer<i32> {
        self.rectangle().map(|room| room.right - room.left)
    }

    fn Height(&self) -> Answer<i32> {
        self.rectangle().map(|room| room.bottom - room.top)
    }

    fn LocationName(&self) -> Answer<BSTR> {
        let folder = &self.0.folder.path;
        let name = folder.file_name().unwrap_or(folder.as_os_str());
        Ok(name.to_string_lossy().as_ref().into())
    }

    fn LocationURL(&self) -> Answer<BSTR> {
        Ok(uri::from_path(&self.0.folder.path).into())
    }

    fn Busy(&self) -> Answer<VARIANT_BOOL> {
        Ok(false.into())
    }

    fn GoBack(&self) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn GoForward(&self) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn GoHome(&self) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn GoSearch(&self) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn Navigate(
        &self,
        _: &BSTR,
        _: *const VARIANT,
        _: *const VARIANT,
        _: *const VARIANT,
        _: *const VARIANT,
    ) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn Refresh(&self) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn Refresh2(&self, _: *const VARIANT) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn Stop(&self) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn Parent(&self) -> Answer<IDispatch> {
        Err(E_NOTIMPL.into())
    }

    fn Container(&self) -> Answer<IDispatch> {
        Err(E_NOTIMPL.into())
    }

    fn TopLevelContainer(&self) -> Answer<VARIANT_BOOL> {
        Err(E_NOTIMPL.into())
    }

    fn Type(&self) -> Answer<BSTR> {
        Err(E_NOTIMPL.into())
    }

    fn SetLeft(&self, _: i32) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetTop(&self, _: i32) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetWidth(&self, _: i32) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetHeight(&self, _: i32) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }
}

impl IWebBrowserApp_Impl for Entry_Impl {
    fn Name(&self) -> Answer<BSTR> {
        Ok("Maia".into())
    }

    fn HWND(&self) -> Answer<SHANDLE_PTR> {
        Ok(SHANDLE_PTR(self.0.window as isize))
    }

    fn FullName(&self) -> Answer<BSTR> {
        let program = std::env::current_exe().map_err(|_| E_NOTIMPL)?;
        Ok(program.to_string_lossy().as_ref().into())
    }

    fn Path(&self) -> Answer<BSTR> {
        let program = std::env::current_exe().map_err(|_| E_NOTIMPL)?;
        let folder = program.parent().unwrap_or(&program);
        Ok(folder.to_string_lossy().as_ref().into())
    }

    fn Visible(&self) -> Answer<VARIANT_BOOL> {
        // SAFETY: it takes the number of a window, which may be gone.
        Ok(unsafe { IsWindowVisible(self.0.window()) }.as_bool().into())
    }

    fn Quit(&self) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn ClientToWindow(&self, _: *mut i32, _: *mut i32) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn PutProperty(&self, _: &BSTR, _: &VARIANT) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetProperty(&self, _: &BSTR) -> Answer<VARIANT> {
        Err(E_NOTIMPL.into())
    }

    fn SetVisible(&self, _: VARIANT_BOOL) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn StatusBar(&self) -> Answer<VARIANT_BOOL> {
        Err(E_NOTIMPL.into())
    }

    fn SetStatusBar(&self, _: VARIANT_BOOL) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn StatusText(&self) -> Answer<BSTR> {
        Err(E_NOTIMPL.into())
    }

    fn SetStatusText(&self, _: &BSTR) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn ToolBar(&self) -> Answer<i32> {
        Err(E_NOTIMPL.into())
    }

    fn SetToolBar(&self, _: i32) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn MenuBar(&self) -> Answer<VARIANT_BOOL> {
        Err(E_NOTIMPL.into())
    }

    fn SetMenuBar(&self, _: VARIANT_BOOL) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn FullScreen(&self) -> Answer<VARIANT_BOOL> {
        Err(E_NOTIMPL.into())
    }

    fn SetFullScreen(&self, _: VARIANT_BOOL) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }
}

/// What is in the window.
#[implement(IShellFolderViewDual, IServiceProvider)]
struct Document(Place);

impl IDispatch_Impl for Document_Impl {
    fn GetTypeInfoCount(&self) -> Answer<u32> {
        Ok(1)
    }

    fn GetTypeInfo(&self, _: u32, _: u32) -> Answer<ITypeInfo> {
        about(FOLDERS, &IShellFolderViewDual::IID)
    }

    fn GetIDsOfNames(
        &self,
        _: *const GUID,
        names: *const PCWSTR,
        count: u32,
        _: u32,
        numbers: *mut i32,
    ) -> Answer<()> {
        // SAFETY: the caller gives `count` names and room for as many numbers.
        unsafe { about(FOLDERS, &IShellFolderViewDual::IID)?.GetIDsOfNames(names, count, numbers) }
    }

    fn Invoke(
        &self,
        member: i32,
        _: *const GUID,
        _: u32,
        how: DISPATCH_FLAGS,
        given: *const DISPPARAMS,
        answer: *mut VARIANT,
        failure: *mut EXCEPINFO,
        wrong: *mut u32,
    ) -> Answer<()> {
        let own = ComObjectInterface::<IShellFolderViewDual>::as_interface_ref(self).as_raw();
        // SAFETY: this object is what the description is of, and all else is passed on as the
        // caller gave it. What is given is read, not written.
        unsafe {
            about(FOLDERS, &IShellFolderViewDual::IID)?.Invoke(
                own,
                member,
                how,
                given.cast_mut(),
                answer,
                failure,
                wrong,
            )
        }
    }
}

impl IShellFolderViewDual_Impl for Document_Impl {
    fn Folder(&self) -> Answer<Folder> {
        // SAFETY: the shell is ready on the thread that answers here, and the text lives until the
        // call is back.
        unsafe {
            let shell: IShellDispatch = CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER)?;
            shell.NameSpace(&VARIANT::from(BSTR::from(
                self.0.folder.path.to_string_lossy().as_ref(),
            )))
        }
    }

    fn ViewOptions(&self) -> Answer<i32> {
        Ok(0)
    }

    fn Application(&self) -> Answer<IDispatch> {
        Err(E_NOTIMPL.into())
    }

    fn Parent(&self) -> Answer<IDispatch> {
        Err(E_NOTIMPL.into())
    }

    fn SelectedItems(&self) -> Answer<FolderItems> {
        Err(E_NOTIMPL.into())
    }

    fn FocusedItem(&self) -> Answer<FolderItem> {
        Err(E_NOTIMPL.into())
    }

    fn SelectItem(&self, _: *const VARIANT, _: i32) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn PopupItemMenu(&self, _: Ref<'_, FolderItem>, _: &VARIANT, _: &VARIANT) -> Answer<BSTR> {
        Err(E_NOTIMPL.into())
    }

    fn Script(&self) -> Answer<IDispatch> {
        Err(E_NOTIMPL.into())
    }
}

impl IServiceProvider_Impl for Document_Impl {
    fn QueryService(
        &self,
        service: *const GUID,
        kind: *const GUID,
        answer: *mut *mut c_void,
    ) -> Answer<()> {
        if service.is_null() || kind.is_null() || answer.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: none of them is null, and the caller has them live until this is back.
        unsafe {
            *answer = null_mut();
            // The service is numbered like the first thing that was ever asked of it.
            if *service != IFolderView::IID {
                return Err(E_NOINTERFACE.into());
            }
            let view: IShellView = ComObject::new(View(self.0.clone())).to_interface();
            view.query(kind, answer).ok()
        }
    }
}

/// The view of the folder, in which files are chosen.
#[implement(IShellView)]
struct View(Place);

impl IOleWindow_Impl for View_Impl {
    fn GetWindow(&self) -> Answer<HWND> {
        Ok(self.0.window())
    }

    fn ContextSensitiveHelp(&self, _: BOOL) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }
}

impl IShellView_Impl for View_Impl {
    fn SelectItem(&self, item: *const ITEMIDLIST, how: u32) -> Answer<()> {
        let has = |flag: i32| how & flag as u32 != 0;
        let folder = &self.0.folder;
        let file = if item.is_null() || !has(SVSI_SELECT.0) {
            None
        } else {
            // SAFETY: it is whole until this is back, for it came as a copy of its own.
            Some(unsafe { folder.path_in(item) }?)
        };
        // Not before: Windows may let another caller in while it is asked something.
        let mut chosen = lock(&self.0.chosen);
        if has(SVSI_DESELECTOTHERS.0) {
            // Another program may be choosing in another folder.
            let is_here = |file: &PathBuf| file.parent() == Some(&folder.path);
            chosen.files.retain(|file| !is_here(file));
        }
        let Some(file) = file else {
            return Ok(());
        };
        if chosen.files.len() < MOST && !chosen.files.contains(&file) {
            chosen.files.push(file);
        }
        chosen.last = Some(Instant::now());
        Ok(())
    }

    fn TranslateAccelerator(&self, _: *const MSG) -> HRESULT {
        S_FALSE
    }

    fn UIActivate(&self, _: u32) -> Answer<()> {
        Ok(())
    }

    fn EnableModeless(&self, _: BOOL) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn Refresh(&self) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn CreateViewWindow(
        &self,
        _: Ref<'_, IShellView>,
        _: *const FOLDERSETTINGS,
        _: Ref<'_, IShellBrowser>,
        _: *const RECT,
    ) -> Answer<HWND> {
        Err(E_NOTIMPL.into())
    }

    fn DestroyViewWindow(&self) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetCurrentInfo(&self) -> Answer<FOLDERSETTINGS> {
        Err(E_NOTIMPL.into())
    }

    fn AddPropertySheetPages(&self, _: u32, _: LPFNSVADDPROPSHEETPAGE, _: LPARAM) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn SaveViewState(&self) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetItemObject(&self, _: &_SVGIO, _: *const GUID, _: *mut *mut c_void) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }
}

#[cfg(test)]
mod tests;
