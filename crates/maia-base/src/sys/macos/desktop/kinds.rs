//! What macOS calls the kinds of files, as Finder shows them.
//!
//! It says so in the language of the person, and Maia speaks English. So that no list mixes the two,
//! macOS is asked only where that language is English.

use std::ptr;
use std::sync::OnceLock;

use objc2::msg_send;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyClass;
use objc2_foundation::{NSArray, NSString};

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
/// the word that it has for every file, and where it does not speak English. Asks a service of the system, so it may take a while.
pub fn of_ending(ending: &str) -> Option<String> {
    words(ending).filter(|words| Some(words) != of_any().as_ref())
}

/// The word that macOS has for a file that it knows nothing of. `None` where it does not speak
/// English.
pub fn of_any() -> Option<String> {
    static ANY: OnceLock<Option<String>> = OnceLock::new();
    ANY.get_or_init(|| words(NOBODYS)).clone()
}

/// Whether `language` is English, as macOS writes it: "en", "en-GB".
fn is_english(language: &str) -> bool {
    language.split(['-', '_']).next() == Some("en")
}

/// The language that the person has first. It is read once: macOS, too, has a program in the one that
/// it began with.
fn speaks_english() -> bool {
    static ENGLISH: OnceLock<bool> = OnceLock::new();
    *ENGLISH.get_or_init(|| {
        autoreleasepool(|_| {
            let class = AnyClass::get(c"NSLocale");
            // SAFETY: the class has this method, which takes nothing and gives an array of strings.
            let all: Option<Retained<NSArray<NSString>>> =
                class.and_then(|class| unsafe { msg_send![class, preferredLanguages] });
            let first = all.and_then(|all| all.firstObject());
            first.is_some_and(|first| is_english(&first.to_string()))
        })
    })
}

fn words(ending: &str) -> Option<String> {
    if !speaks_english() {
        return None;
    }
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
    fn only_english_is_asked_for() {
        for (language, is) in [
            ("en", true),
            ("en-US", true),
            ("en-GB", true),
            ("de-DE", false),
            ("enm", false),
            ("zh-Hans-CN", false),
            ("", false),
        ] {
            assert_eq!(is_english(language), is, "{language}");
        }
    }

    #[test]
    fn a_picture_has_a_name_of_its_own_and_an_unknown_file_has_none() {
        if !speaks_english() {
            assert_eq!((of_ending("png"), of_any()), (None, None));
            return;
        }
        let picture = of_ending("png").expect("macOS knows PNG");
        assert!(picture.contains("PNG"), "{picture}");
        assert!(of_any().is_some_and(|any| any != picture));
        assert_eq!(of_ending("maia-also-knows-none"), None);
    }
}
