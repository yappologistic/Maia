//! How macOS writes dates: in the order, with the clock and with the words that are set in System
//! Settings.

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
    fn new([date, clock]: [usize; 2], near: bool) -> Option<Self> {
        let class = AnyClass::get(c"NSDateFormatter")?;
        // SAFETY: the class has these methods, with the types that are written here. The new object
        // is this thread's alone.
        unsafe {
            let writer: Retained<AnyObject> = msg_send![class, new];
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
    autoreleasepool(|_| read(time::now()))
}

fn read(now: i64) -> Option<Way> {
    let any = Writer::new([MEDIUM, SHORT], false)?;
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
    let forms = FORMS.into_iter().map(|form| read_form(form, now));
    let forms = forms.collect::<Option<_>>()?;
    let way = Way {
        forms,
        names,
        point: point()?,
    };
    is_right(&way, now)?.then_some(way)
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

fn read_form([date, clock]: [usize; 2], now: i64) -> Option<Form> {
    let plain = Writer::new([date, clock], false)?;
    let near = Writer::new([date, clock], true)?;
    let of_day = Writer::new([NONE, clock], false)?;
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
fn is_right(way: &Way, now: i64) -> Option<bool> {
    for (place, form) in FORMS.into_iter().enumerate() {
        let writer = Writer::new(form, true)?;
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
            // which 1 is that for files, and gives a text.
            let said: Retained<NSString> =
                unsafe { msg_send![class, stringFromByteCount: bytes, countStyle: 1_isize] };
            said.to_string().replace('\u{a0}', " ")
        };
        let mut wrong = vec![];
        let mut bytes = 1_u64;
        while bytes < 1 << 62 {
            for bytes in [
                bytes,
                bytes + 1,
                bytes * 5 / 4,
                bytes * 999_499 / 1_000_000 + 1,
            ] {
                let (ours, theirs) = (way.size(bytes), theirs(bytes));
                if ours != theirs {
                    wrong.push((bytes, ours, theirs));
                }
            }
            bytes = bytes * 13 / 9 + 1;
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
}
