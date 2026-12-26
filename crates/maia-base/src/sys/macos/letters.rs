//! Letters that are written in more than one way. Files of the Finder and of many programs have
//! `ä` as an `a` and a sign to put over it, while nearly everybody else has it as one letter.

use std::borrow::Cow;
use std::ffi::c_void;
use std::ptr::null;

const UTF_8: u32 = 0x0800_0100;
/// Form C of Unicode: letters and their signs are one where there is such a letter.
const COMPOSED: isize = 2;

#[repr(C)]
struct Range {
    from: isize,
    length: isize,
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithBytes(
        allocator: *const c_void,
        bytes: *const u8,
        length: isize,
        encoding: u32,
        is_marked: u8,
    ) -> *const c_void;
    fn CFStringCreateMutableCopy(
        allocator: *const c_void,
        most: isize,
        text: *const c_void,
    ) -> *mut c_void;
    fn CFStringNormalize(text: *mut c_void, form: isize);
    fn CFStringGetLength(text: *const c_void) -> isize;
    fn CFStringGetBytes(
        text: *const c_void,
        range: Range,
        encoding: u32,
        in_place_of_others: u8,
        is_marked: u8,
        into: *mut u8,
        room: isize,
        used: *mut isize,
    ) -> isize;
    fn CFRelease(what: *const c_void);
}

/// `name` with each letter as one, where it can be.
pub(crate) fn composed(name: &[u8]) -> Cow<'_, [u8]> {
    if name.is_ascii() {
        return name.into();
    }
    // SAFETY: the name is as long as is said, and what is made of it is released once and used
    // only before that. Composing makes nothing longer than three times what it was, and no more
    // is written than there is room for. A name that is no text makes nothing.
    unsafe {
        let text = CFStringCreateWithBytes(null(), name.as_ptr(), name.len() as isize, UTF_8, 0);
        if text.is_null() {
            return name.into();
        }
        let copy = CFStringCreateMutableCopy(null(), 0, text);
        CFRelease(text);
        if copy.is_null() {
            return name.into();
        }
        CFStringNormalize(copy, COMPOSED);
        let range = Range {
            from: 0,
            length: CFStringGetLength(copy),
        };
        let whole = range.length;
        let mut bytes = vec![0; name.len() * 3];
        let (into, room) = (bytes.as_mut_ptr(), bytes.len() as isize);
        let mut used = 0;
        let taken = CFStringGetBytes(copy, range, UTF_8, 0, 0, into, room, &raw mut used);
        CFRelease(copy);
        if taken != whole {
            return name.into();
        }
        bytes.truncate(used as usize);
        bytes.into()
    }
}
