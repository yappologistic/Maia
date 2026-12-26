//! Days and months of the calendar everyone uses, counted without a time zone.

use std::fmt;

/// The names of the months.
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// A day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    /// Counted from the first of January 1970.
    day: i64,
}

impl Date {
    /// The day with this number, counted from the first of January 1970.
    pub fn from_day(day: i64) -> Self {
        // Eighty million years either way, so that no sum below overflows.
        const FAR: i64 = 30_000_000_000;
        Self {
            day: day.clamp(-FAR, FAR),
        }
    }

    /// A date by its parts. None when there is no such day.
    pub fn new(year: i64, month: u32, day: u32) -> Option<Self> {
        let first = Month::new(year, month)?.first();
        let date = Self::from_day(first.day + i64::from(day) - 1);
        (date.parts() == (year, month, day)).then_some(date)
    }

    /// Its number, counted from the first of January 1970.
    pub fn day(self) -> i64 {
        self.day
    }

    /// Year, month from 1 to 12, and day from 1 to 31.
    ///
    /// The year is counted from March, which puts the leap day at its end: then the months
    /// before it are of the same lengths every year. (After Howard Hinnant's days algorithms.)
    pub fn parts(self) -> (i64, u32, u32) {
        let day = self.day + 719_468;
        let era = day.div_euclid(146_097);
        let of_era = day.rem_euclid(146_097);
        let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year + year / 4 - year / 100);
        let month = (5 * of_year + 2) / 153;
        let day = of_year - (153 * month + 2) / 5 + 1;
        let month = if month < 10 { month + 3 } else { month - 9 };
        let year = year + era * 400 + i64::from(month <= 2);
        (year, month as u32, day as u32)
    }

    /// The month it is in.
    pub fn month(self) -> Month {
        let (year, month, _) = self.parts();
        Month { year, month }
    }

    /// 0 for Monday to 6 for Sunday.
    pub fn weekday(self) -> u32 {
        (self.day + 3).rem_euclid(7) as u32
    }

    /// So many days later, or earlier.
    #[must_use]
    pub fn moved(self, days: i64) -> Self {
        Self::from_day(self.day.saturating_add(days))
    }
}

/// A month of a year. It is written "October 2026".
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Month {
    year: i64,
    month: u32,
}

impl Month {
    /// A month by its number from 1 to 12.
    pub fn new(year: i64, month: u32) -> Option<Self> {
        let known = (1..=12).contains(&month) && year.abs() < 100_000_000;
        known.then_some(Self { year, month })
    }

    /// Its first day.
    pub fn first(self) -> Date {
        let (year, month) = match self.month {
            1 | 2 => (self.year - 1, i64::from(self.month) + 9),
            _ => (self.year, i64::from(self.month) - 3),
        };
        let (era, of_era) = (year.div_euclid(400), year.rem_euclid(400));
        let of_year = (153 * month + 2) / 5;
        let day = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
        Date { day }
    }

    /// How many days it has.
    pub fn days(self) -> u32 {
        (self.moved(1).first().day - self.first().day) as u32
    }

    /// So many months later, or earlier: at most ten thousand years at once.
    #[must_use]
    pub fn moved(self, months: i64) -> Self {
        let count = self.year * 12 + i64::from(self.month) - 1 + months.clamp(-120_000, 120_000);
        Self {
            year: count.div_euclid(12),
            month: count.rem_euclid(12) as u32 + 1,
        }
    }
}

impl fmt::Display for Month {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = MONTHS.get(self.month as usize - 1).copied();
        write!(f, "{} {}", name.unwrap_or_default(), self.year)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_dates_agree() {
        for day in (-800_000..800_000).step_by(7) {
            let date = Date::from_day(day);
            let (year, month, of_month) = date.parts();
            assert_eq!(Date::new(year, month, of_month), Some(date), "{day}");
            assert!(date.month().first() <= date && date < date.month().moved(1).first());
        }
        let after = |year, month, day| Date::new(year, month, day).unwrap().moved(1).parts();
        assert_eq!(after(2024, 2, 29), (2024, 3, 1));
        assert_eq!(after(1900, 2, 28), (1900, 3, 1), "no leap year");
        assert_eq!(after(2000, 2, 28), (2000, 2, 29), "one");
        assert_eq!(Date::new(2023, 2, 29), None);
        assert_eq!(Date::new(2023, 13, 1), None);
        // As the `date` command says them.
        for (day, parts, weekday) in [
            (0, (1970, 1, 1), 3),
            (-1, (1969, 12, 31), 2),
            (11_016, (2000, 2, 29), 1),
            (20_757, (2026, 10, 31), 5),
        ] {
            let date = Date::from_day(day);
            assert_eq!((date.parts(), date.weekday()), (parts, weekday));
        }
    }

    #[test]
    fn months_go_on_over_the_year() {
        let october = Month::new(2026, 10).unwrap();
        assert_eq!(october.to_string(), "October 2026");
        assert_eq!(october.moved(3), Month::new(2027, 1).unwrap());
        assert_eq!(october.moved(-10), Month::new(2025, 12).unwrap());
        let lengths = [1, 2, 4, 12].map(|month| Month::new(2024, month).unwrap().days());
        assert_eq!(lengths, [31, 29, 30, 31]);
    }

    #[test]
    fn far_away_days_do_no_harm() {
        for day in [i64::MIN, i64::MAX] {
            let date = Date::from_day(day).moved(day);
            assert!(date.parts().1 <= 12 && date.month().days() >= 28);
        }
    }
}
