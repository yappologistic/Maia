//! The part of Windows by which programs use the objects of others, set up for one thread.

use std::marker::PhantomData;

use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};

/// It is ready on this thread until this is dropped, which has to come after all that was made
/// with it. It cannot be sent to another thread.
pub(super) struct Apartment {
    is_ours: bool,
    _stays_here: PhantomData<*const ()>,
}

impl Apartment {
    pub(super) fn enter() -> Option<Self> {
        // SAFETY: it takes no pointer. Each success is undone by `drop`, on the same thread.
        let entered =
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        let is_ours = entered.is_ok();
        // It may be ready already, in another way that does as well.
        (is_ours || entered == RPC_E_CHANGED_MODE).then_some(Self {
            is_ours,
            _stays_here: PhantomData,
        })
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.is_ours {
            // SAFETY: once for each time it was entered, on the same thread.
            unsafe { CoUninitialize() }
        }
    }
}
