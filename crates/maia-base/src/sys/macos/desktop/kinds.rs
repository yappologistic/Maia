//! What macOS calls the kinds of files. A list of Finder has other words for a few of them, and some
//! endings are told apart there by more than their letters.
//!
//! A program that has its texts in English alone is answered in English, whatever language the person
//! has: seen on macOS 15 and 26 with German first.

use std::ptr;
use std::sync::OnceLock;

use objc2::rc::{Retained, autoreleasepool};
use objc2_foundation::NSString;

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn LSCopyKindStringForTypeInfo(
        file_type: u32,
        creator: u32,
        ending: *const NSString,
        words: *mut *mut NSString,
    ) -> i32;
}

/// An ending that no program gives its files.
const NOBODYS: &str = "maia-knows-none";

/// What macOS calls a file with this `ending`, which goes without its dot. `None` where it has only
/// the word that it has for every file. Asks a service of the system, so it may take a while.
pub fn of_ending(ending: &str) -> Option<String> {
    words(ending).filter(|words| Some(words) != of_any().as_ref())
}

/// The word that macOS has for a file that it knows nothing of.
pub fn of_any() -> Option<String> {
    static ANY: OnceLock<Option<String>> = OnceLock::new();
    ANY.get_or_init(|| words(NOBODYS)).clone()
}

fn words(ending: &str) -> Option<String> {
    autoreleasepool(|_| {
        let ending = NSString::from_str(ending);
        let mut words = ptr::null_mut();
        // SAFETY: the ending is a string that lives through the call, and `words` has room for one.
        // Nought stands for no type and no creator.
        let failed =
            unsafe { LSCopyKindStringForTypeInfo(0, 0, Retained::as_ptr(&ending), &raw mut words) };
        // SAFETY: a function with "Copy" in its name hands over a string that is ours to let go, or
        // none, which this takes too.
        let words = unsafe { Retained::from_raw(words) }?;
        Some(words.to_string()).filter(|words| failed == 0 && !words.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_has_a_name_of_its_own_and_an_unknown_file_has_none() {
        let picture = of_ending("png").expect("macOS knows PNG");
        assert!(picture.contains("PNG"), "{picture}");
        assert!(of_any().is_some_and(|any| any != picture));
        assert_eq!(of_ending("maia-also-knows-none"), None);
    }
}
