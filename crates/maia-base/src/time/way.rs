//! Dates as the system writes them in its own programs, such as "Today at 5:10 PM".
//!
//! The system is asked once for its patterns and its words, and again when they change. From then on
//! a date is written here, without a call to the system for each row of a list.

use super::{Local, local, local_day};

/// A part of a pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Piece {
    Text(String),
    /// With the two last digits alone, or all.
    Year(bool),
    /// So many digits at least.
    Month(usize),
    MonthName(Length),
    Day(usize),
    Weekday(Length),
    /// Which half of the day it is.
    Half,
    /// From 1 to 12, or from 0 to 23, with so many digits at least.
    Hour(bool, usize),
    Minute(usize),
    Second(usize),
}

/// How long a name is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Length {
    Short,
    Long,
}

/// The names in dates.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    /// From January, short and long.
    pub months: [Vec<String>; 2],
    /// From Monday, short and long.
    pub days: [Vec<String>; 2],
    /// Before noon and after it.
    pub halves: Vec<String>,
}

/// What is written for a day near today.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Near {
    /// How many days ago it is, less than 0 for one to come.
    pub ago: i64,
    /// Before the time of day.
    pub before: String,
    /// After it.
    pub after: String,
}

/// One way to write a date, longer or shorter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    whole: Vec<Piece>,
    clock: Vec<Piece>,
    near: Vec<Near>,
}

impl Form {
    /// `whole` and `clock`, the time of day alone, are patterns as Unicode describes them (TR 35).
    /// `None` for what is not known here.
    pub fn new(whole: &str, clock: &str, near: Vec<Near>) -> Option<Self> {
        Some(Self {
            whole: pieces(whole)?,
            clock: pieces(clock)?,
            near,
        })
    }
}

/// How the system writes dates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Way {
    /// One for each [`Room`](super::Room): the day with the name of its month and the time of day, as
    /// in "Dec 24, 2026 at 9:04 AM", the same in figures, and the day in figures alone.
    pub forms: Vec<Form>,
    /// The names in them.
    pub names: Names,
    /// What stands before the tenths of a number.
    pub point: String,
}

impl Way {
    /// The moment `seconds` after 1970 seen from `now`, in the form with this number. Empty when
    /// there is none.
    pub fn say(&self, form: usize, seconds: i64, now: i64) -> String {
        let Some(form) = self.forms.get(form) else {
            return String::new();
        };
        let ago = local_day(now) - local_day(seconds);
        let at = local(seconds);
        let Some(near) = form.near.iter().find(|near| near.ago == ago) else {
            return self.write(&form.whole, &at);
        };
        let clock = self.write(&form.clock, &at);
        format!("{}{clock}{}", near.before, near.after)
    }

    /// A size on the disk as the lists of the Finder write it: "Zero bytes", "12 KB", "4.2 MB",
    /// "1.25 GB".
    pub fn size(&self, bytes: u64) -> String {
        /// Units, each a thousand times the one before, and how finely they are written.
        const UNITS: [(&str, u128); 6] = [
            ("KB", 1),
            ("MB", 10),
            ("GB", 100),
            ("TB", 100),
            ("PB", 100),
            ("EB", 100),
        ];
        match bytes {
            0 => return "Zero bytes".to_owned(),
            1 => return "1 byte".to_owned(),
            2..1000 => return format!("{bytes} bytes"),
            _ => {}
        }
        let mut of_unit = 1_000_u128;
        let mut written = String::new();
        for (unit, fine) in UNITS {
            // In whole numbers: a float would round some of them the other way.
            let parts = (u128::from(bytes) * fine + of_unit / 2) / of_unit;
            let (whole, rest) = (parts / fine, parts % fine);
            let digits = if fine == 100 { 2 } else { 1 };
            let rest = format!("{rest:0digits$}");
            let rest = rest.trim_end_matches('0');
            written = if rest.is_empty() {
                format!("{whole} {unit}")
            } else {
                format!("{whole}{}{rest} {unit}", self.point)
            };
            if whole < 1000 {
                break;
            }
            of_unit *= 1000;
        }
        written
    }

    fn write(&self, pieces: &[Piece], at: &Local) -> String {
        let name = |names: &[Vec<String>; 2], length: Length, place: u32| {
            let [short, long] = names;
            let names = if length == Length::Short { short } else { long };
            let name = names.get(place as usize);
            name.cloned().unwrap_or_default()
        };
        let number = |number: u32, digits: usize| format!("{number:0digits$}");
        let one = |piece: &Piece| match piece {
            Piece::Text(text) => text.clone(),
            Piece::Year(true) => format!("{:02}", at.year.rem_euclid(100)),
            Piece::Year(false) => at.year.to_string(),
            Piece::Month(digits) => number(at.month, *digits),
            Piece::MonthName(length) => name(&self.names.months, *length, at.month - 1),
            Piece::Day(digits) => number(at.day, *digits),
            Piece::Weekday(length) => name(&self.names.days, *length, at.weekday),
            Piece::Half => {
                let half = self.names.halves.get(usize::from(at.hour >= 12));
                half.cloned().unwrap_or_default()
            }
            Piece::Hour(true, digits) => number((at.hour + 11) % 12 + 1, *digits),
            Piece::Hour(false, digits) => number(at.hour, *digits),
            Piece::Minute(digits) => number(at.minute, *digits),
            Piece::Second(digits) => number(at.second, *digits),
        };
        pieces.iter().map(one).collect()
    }
}

/// The parts of `pattern`. `None` when something in it is not known here.
fn pieces(pattern: &str) -> Option<Vec<Piece>> {
    let mut pieces = vec![];
    let mut text = String::new();
    let mut letters = pattern.chars().peekable();
    while let Some(letter) = letters.next() {
        if letter == '\'' {
            // Words stand between quotes; two of them are one that is meant.
            if letters.next_if_eq(&'\'').is_some() {
                text.push('\'');
                continue;
            }
            loop {
                match letters.next()? {
                    '\'' if letters.next_if_eq(&'\'').is_some() => text.push('\''),
                    '\'' => break,
                    other => text.push(other),
                }
            }
            continue;
        }
        if !letter.is_ascii_alphabetic() {
            text.push(letter);
            continue;
        }
        let mut count = 1;
        while letters.next_if_eq(&letter).is_some() {
            count += 1;
        }
        if !text.is_empty() {
            pieces.push(Piece::Text(std::mem::take(&mut text)));
        }
        pieces.push(match (letter, count) {
            ('y' | 'u', 2) => Piece::Year(true),
            ('y' | 'u', 1 | 4) => Piece::Year(false),
            ('M' | 'L', 1 | 2) => Piece::Month(count),
            ('M' | 'L', 3) => Piece::MonthName(Length::Short),
            ('M' | 'L', 4) => Piece::MonthName(Length::Long),
            ('d', 1 | 2) => Piece::Day(count),
            ('E', 1..=3) => Piece::Weekday(Length::Short),
            ('E', 4) => Piece::Weekday(Length::Long),
            ('a', 1..=3) => Piece::Half,
            ('h', 1 | 2) => Piece::Hour(true, count),
            ('H', 1 | 2) => Piece::Hour(false, count),
            ('m', 1 | 2) => Piece::Minute(count),
            ('s', 1 | 2) => Piece::Second(count),
            _ => return None,
        });
    }
    if !text.is_empty() {
        pieces.push(Piece::Text(text));
    }
    Some(pieces)
}

#[cfg(test)]
mod tests {
    use super::super::from_local;
    use super::*;

    fn names() -> Names {
        let all = |names: &str| names.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let short = |names: &Vec<String>| {
            names
                .iter()
                .map(|it| it.chars().take(3).collect())
                .collect()
        };
        let months = "January February March April May June July August September October \
                      November December";
        let months = all(months);
        let days = all("Monday Tuesday Wednesday Thursday Friday Saturday Sunday");
        Names {
            months: [short(&months), months],
            days: [short(&days), days],
            halves: all("AM PM"),
        }
    }

    /// Seen from half past midnight on the first of January 2027.
    fn said(whole: &str, clock: &str, at: [i32; 5]) -> Option<String> {
        let near = |ago, before: &str| Near {
            ago,
            before: before.to_owned(),
            after: String::new(),
        };
        let near = vec![near(0, "Today at "), near(1, "Yesterday at ")];
        let way = Way {
            forms: vec![Form::new(whole, clock, near)?],
            names: names(),
            point: ".".to_owned(),
        };
        let [year, month, day, hour, minute] = at;
        let now = from_local(2027, 1, 1, 0, 30, 0)?;
        Some(way.say(0, from_local(year, month, day, hour, minute, 7)?, now))
    }

    #[test]
    fn a_date_is_written_by_the_pattern_of_the_region() {
        let american = |at| said("MMM d, y 'at' h:mm a", "h:mm a", at).unwrap();
        assert_eq!(american([2026, 3, 5, 0, 4]), "Mar 5, 2026 at 12:04 AM");
        assert_eq!(american([2026, 3, 5, 12, 4]), "Mar 5, 2026 at 12:04 PM");
        assert_eq!(american([2026, 3, 5, 23, 4]), "Mar 5, 2026 at 11:04 PM");
        let german = |at| said("dd.MM.yy, HH:mm", "HH:mm", at).unwrap();
        assert_eq!(german([2026, 3, 5, 9, 4]), "05.03.26, 09:04");
        let long = |at| said("EEEE, d MMMM yyyy 'o''clock' H:mm:ss", "H:mm", at).unwrap();
        assert_eq!(
            long([2026, 3, 5, 9, 4]),
            "Thursday, 5 March 2026 o'clock 9:04:07"
        );
    }

    #[test]
    fn a_day_near_today_is_named_by_the_calendar_and_not_by_the_hours_between() {
        let said = |at| said("y-MM-dd h:mm a", "h:mm a", at).unwrap();
        assert_eq!(said([2027, 1, 1, 0, 1]), "Today at 12:01 AM");
        assert_eq!(said([2027, 1, 1, 23, 59]), "Today at 11:59 PM");
        assert_eq!(said([2026, 12, 31, 0, 0]), "Yesterday at 12:00 AM");
        assert_eq!(said([2026, 12, 30, 23, 59]), "2026-12-30 11:59 PM");
        assert_eq!(said([2027, 1, 2, 0, 0]), "2027-01-02 12:00 AM");
    }

    #[test]
    fn a_size_has_as_many_digits_as_its_unit() {
        let way = Way {
            forms: vec![],
            names: Names::default(),
            point: ",".to_owned(),
        };
        for (bytes, said) in [
            (0, "Zero bytes"),
            (1, "1 byte"),
            (999, "999 bytes"),
            (1_000, "1 KB"),
            (12_499, "12 KB"),
            (999_499, "999 KB"),
            (999_500, "1 MB"),
            (4_240_000, "4,2 MB"),
            (999_960_000, "1 GB"),
            (1_250_000_000, "1,25 GB"),
            (1_200_000_000, "1,2 GB"),
            (1_050_000_000_000, "1,05 TB"),
            (u64::MAX, "18,45 EB"),
        ] {
            assert_eq!(way.size(bytes), said);
        }
    }

    #[test]
    fn a_pattern_with_something_unknown_is_none() {
        let at = [2026, 3, 5, 9, 4];
        for pattern in ["G y", "h:mm B", "w", "MMMMM", "'never ends", "yyyyy"] {
            assert_eq!(said(pattern, "H", at), None, "{pattern}");
        }
        assert_eq!(said("", "", at).as_deref(), Some(""));
        assert_eq!(said("'a''b' ''", "", at).as_deref(), Some("a'b '"));
    }
}
