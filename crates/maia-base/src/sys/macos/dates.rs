//! How macOS writes dates: in the order and with the clock that are set in System Settings. The words
//! are English whatever the language is, as all of Maia's are.

use objc2::msg_send;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::{NSArray, NSString};

use crate::time::{self, Form, Names, Near, Way};

/// How long a date or a time is, as macOS counts it.
const NONE: usize = 0;
const SHORT: usize = 1;
const MEDIUM: usize = 2;
/// The date and the time of day in the lists of the Finder, from wide columns to narrow ones.
const FORMS: [[usize; 2]; 3] = [[MEDIUM, SHORT], [SHORT, SHORT], [SHORT, NONE]];
/// Days that may have a word of their own, such as yesterday.
const NEAR: std::ops::RangeInclusive<i64> = -2..=2;
const DAY: i64 = 86_400;

/// One that writes dates.
struct Writer(Retained<AnyObject>);

#[derive(Clone, Copy)]
enum Which {
    Months,
    ShortMonths,
    Days,
    ShortDays,
}

impl Writer {
    fn new(region: &AnyObject, [date, clock]: [usize; 2], near: bool) -> Option<Self> {
        let class = AnyClass::get(c"NSDateFormatter")?;
        // SAFETY: the class has these methods, with the types that are written here. The new object
        // is this thread's alone.
        unsafe {
            let writer: Retained<AnyObject> = msg_send![class, new];
            let _: () = msg_send![&*writer, setLocale: region];
            let _: () = msg_send![&*writer, setDateStyle: date];
            let _: () = msg_send![&*writer, setTimeStyle: clock];
            let _: () = msg_send![&*writer, setDoesRelativeDateFormatting: near];
            Some(Self(writer))
        }
    }

    fn pattern(&self) -> Option<String> {
        // SAFETY: the object has this method, which gives a text or nil.
        let pattern: Option<Retained<NSString>> = unsafe { msg_send![&*self.0, dateFormat] };
        Some(pattern?.to_string())
    }

    fn write(&self, seconds: i64) -> Option<String> {
        let class = AnyClass::get(c"NSDate")?;
        // SAFETY: the class and the object have these methods, with the types that are written here.
        let written: Option<Retained<NSString>> = unsafe {
            let at: Retained<AnyObject> =
                msg_send![class, dateWithTimeIntervalSince1970: seconds as f64];
            msg_send![&*self.0, stringFromDate: &*at]
        };
        Some(written?.to_string())
    }

    fn names(&self, which: Which) -> Option<Vec<String>> {
        // SAFETY: the object has all of these, and each gives a list of texts or nil.
        let names: Option<Retained<NSArray<NSString>>> = unsafe {
            match which {
                Which::Months => msg_send![&*self.0, monthSymbols],
                Which::ShortMonths => msg_send![&*self.0, shortMonthSymbols],
                Which::Days => msg_send![&*self.0, weekdaySymbols],
                Which::ShortDays => msg_send![&*self.0, shortWeekdaySymbols],
            }
        };
        Some(names?.iter().map(|name| name.to_string()).collect())
    }

    fn halves(&self) -> Option<Vec<String>> {
        // SAFETY: the object has both, and each gives a text or nil.
        let (before, after): (Option<Retained<NSString>>, Option<Retained<NSString>>) =
            unsafe { (msg_send![&*self.0, AMSymbol], msg_send![&*self.0, PMSymbol]) };
        Some(vec![before?.to_string(), after?.to_string()])
    }
}

/// How dates are written now. `None` when that is more than Maia can write itself, such as other
/// digits or another calendar.
pub(crate) fn way() -> Option<Way> {
    autoreleasepool(|_| {
        let class = AnyClass::get(c"NSLocale")?;
        // SAFETY: the class has this method, which gives an object or nil.
        let region: Option<Retained<AnyObject>> = unsafe { msg_send![class, currentLocale] };
        read(&*in_english(region?)?, time::now())
    })
}

/// `region` with its order and its clock, but with English words.
fn in_english(region: Retained<AnyObject>) -> Option<Retained<AnyObject>> {
    let hour = NSString::from_str("j");
    // SAFETY: the classes and the objects have these methods, with the types that are written here.
    let (name, clock): (Retained<NSString>, Option<Retained<NSString>>) = unsafe {
        let class = AnyClass::get(c"NSDateFormatter")?;
        (
            msg_send![&*region, localeIdentifier],
            msg_send![class, dateFormatFromTemplate: &*hour, options: 0_usize, locale: &*region],
        )
    };
    let Some(name) = english(&name.to_string(), clock?.to_string().contains('a')) else {
        return Some(region);
    };
    let class = AnyClass::get(c"NSLocale")?;
    // SAFETY: as above.
    unsafe { msg_send![class, localeWithLocaleIdentifier: &*NSString::from_str(&name)] }
}

/// The name of an English region that is otherwise like the one called `name`. `None` when that is
/// English. Whether the clock has two halves can be set apart from the region.
fn english(name: &str, halves: bool) -> Option<String> {
    let (place, _) = name.split_once('@').unwrap_or((name, ""));
    let mut parts = place.split(['_', '-']);
    if parts.next() == Some("en") {
        return None;
    }
    // Between the language and the country may be the writing, which has four letters.
    let country = parts.find(|part| matches!(part.len(), 2 | 3));
    let country = country.map(|country| format!("_{country}"));
    let hours = if halves { "h12" } else { "h23" };
    Some(format!("en{}@hours={hours}", country.unwrap_or_default()))
}

fn read(region: &AnyObject, now: i64) -> Option<Way> {
    let any = Writer::new(region, [MEDIUM, SHORT], false)?;
    // macOS begins with Sunday.
    let from_monday = |which| {
        let mut days = any.names(which)?;
        (days.len() == 7).then(|| days.rotate_left(1))?;
        Some(days)
    };
    let names = Names {
        months: [any.names(Which::ShortMonths)?, any.names(Which::Months)?],
        days: [from_monday(Which::ShortDays)?, from_monday(Which::Days)?],
        halves: any.halves()?,
    };
    let forms = FORMS.into_iter().map(|form| read_form(region, form, now));
    let forms = forms.collect::<Option<_>>()?;
    let way = Way {
        forms,
        names,
        point: point()?,
    };
    is_right(region, &way, now)?.then_some(way)
}

/// What stands before the tenths of a number.
fn point() -> Option<String> {
    let class = AnyClass::get(c"NSNumberFormatter")?;
    // SAFETY: the class and its objects have these methods; the new one is this thread's alone.
    let point: Option<Retained<NSString>> = unsafe {
        let numbers: Retained<AnyObject> = msg_send![class, new];
        msg_send![&*numbers, decimalSeparator]
    };
    Some(point?.to_string())
}

fn read_form(region: &AnyObject, [date, clock]: [usize; 2], now: i64) -> Option<Form> {
    let plain = Writer::new(region, [date, clock], false)?;
    let near = Writer::new(region, [date, clock], true)?;
    let of_day = Writer::new(region, [NONE, clock], false)?;
    let mut words = vec![];
    for ago in NEAR {
        let at = now - ago * DAY;
        let written = near.write(at)?;
        // What has no word of its own is a date like any other.
        if written == plain.write(at)? {
            continue;
        }
        let (before, after) = if clock == NONE {
            (written.as_str(), "")
        } else {
            written.split_once(&*of_day.write(at)?)?
        };
        words.push(Near {
            ago: time::local_day(now) - time::local_day(at),
            before: before.to_owned(),
            after: after.to_owned(),
        });
    }
    let of_day = if clock == NONE {
        String::new()
    } else {
        of_day.pattern()?
    };
    Form::new(&plain.pattern()?, &of_day, words)
}

/// Whether `way` writes moments of a whole year and the days around `now` as macOS does.
fn is_right(region: &AnyObject, way: &Way, now: i64) -> Option<bool> {
    for (place, form) in FORMS.into_iter().enumerate() {
        let writer = Writer::new(region, form, true)?;
        let months = (1..=13).map(|month| now - month * 30 * DAY - month * 7_000);
        for at in NEAR.map(|ago| now - ago * DAY).chain(months) {
            if writer.write(at)? != way.say(place, at, now) {
                return Some(false);
            }
        }
    }
    Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_written_as_macos_writes_them() {
        let way = way().unwrap();
        let class = AnyClass::get(c"NSByteCountFormatter").unwrap();
        let theirs = |bytes: u64| {
            let bytes = i64::try_from(bytes).unwrap();
            // SAFETY: the class has this method, which takes a number and one of four styles, of
            // which 0 is that for files, and gives a text.
            let said: Retained<NSString> =
                unsafe { msg_send![class, stringFromByteCount: bytes, countStyle: 0_isize] };
            said.to_string().replace('\u{a0}', " ")
        };
        let mut wrong = vec![];
        // For nothing Finder writes "Zero bytes", and this here "Zero KB".
        let mut bytes = 4_u64;
        while bytes < 1 << 62 {
            for bytes in [
                bytes,
                bytes + 1,
                bytes / 4 * 5,
                bytes / 1_000_000 * 999_499 + 1,
            ] {
                let (ours, theirs) = (way.size(bytes), theirs(bytes));
                if ours != theirs {
                    wrong.push((bytes, ours, theirs));
                }
            }
            bytes += bytes / 9 * 4 + 1;
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn dates_are_written_as_macos_writes_them() {
        // It is compared with what macOS writes before it is given. The machines of CI are set to a
        // region that Maia can write.
        let way = way().unwrap();
        let now = time::now();
        assert_eq!(way.forms.len(), FORMS.len());
        assert!(way.say(0, now, now).len() > way.say(2, now, now).len());
    }

    #[test]
    fn another_language_keeps_its_order_and_clock_and_gets_english_words() {
        assert_eq!(english("en_US", true), None);
        assert_eq!(english("en", false), None);
        assert_eq!(english("de_DE", false), Some("en_DE@hours=h23".into()));
        let chinese = english("zh_Hant_TW@calendar=gregorian", true);
        assert_eq!(chinese, Some("en_TW@hours=h12".into()));
        assert_eq!(english("eo", false), Some("en@hours=h23".into()));
        let region = |name: &str| -> Retained<AnyObject> {
            let class = AnyClass::get(c"NSLocale").unwrap();
            // SAFETY: the class has this method, which takes a text and gives an object.
            unsafe { msg_send![class, localeWithLocaleIdentifier: &*NSString::from_str(name)] }
        };
        let way = read(&in_english(region("de_DE")).unwrap(), 1_767_222_000).unwrap();
        let june = way.say(0, 1_749_996_000, 1_767_222_000);
        // Older ones have no point after the day.
        let june = june.replace("15.", "15");
        assert!(june.starts_with("15 Jun 2025"), "{june}");
        assert!(!june.contains('M'), "a clock of 24 hours: {june}");
        // macOS says so of the day that it is.
        let now = time::now();
        let way = read(&in_english(region("de_DE")).unwrap(), now).unwrap();
        assert!(way.say(0, now, now).starts_with("Today"));
    }
}
