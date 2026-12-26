use std::collections::BTreeMap;
use std::ffi::{CStr, c_char};
use std::sync::{Mutex, PoisonError};

/// The system reads its lists from one place in them, which all of the program shares.
static READING: Mutex<()> = Mutex::new(());

pub(crate) fn users() -> Vec<(u32, String)> {
    let _alone = READING.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: nobody else reads the list now. What is pointed at is valid until the next call.
    let next = || unsafe { libc::getpwent().as_ref() }.map(|one| (one.pw_uid, one.pw_name));
    // SAFETY: the call takes nothing.
    unsafe { libc::setpwent() };
    let all = listed(next);
    // SAFETY: as above.
    unsafe { libc::endpwent() };
    all
}

pub(crate) fn groups() -> Vec<(u32, String)> {
    let _alone = READING.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: nobody else reads the list now. What is pointed at is valid until the next call.
    let next = || unsafe { libc::getgrent().as_ref() }.map(|one| (one.gr_gid, one.gr_name));
    // SAFETY: the call takes nothing.
    unsafe { libc::setgrent() };
    let all = listed(next);
    // SAFETY: as above.
    unsafe { libc::endgrent() };
    all
}

/// Each once, under the first name it has: the list has some twice.
fn listed(mut next: impl FnMut() -> Option<(u32, *mut c_char)>) -> Vec<(u32, String)> {
    /// A list this long is one of a big network, and is not read whole.
    const MOST: usize = 100_000;
    let mut all = BTreeMap::new();
    for _ in 0..MOST {
        let Some((number, name)) = next() else { break };
        // SAFETY: the system gives a text that ends in a nul, valid until the next call.
        let name = unsafe { CStr::from_ptr(name) }.to_string_lossy();
        all.entry(number).or_insert_with(|| name.into_owned());
    }
    all.into_iter().collect()
}
