//! Numbers in a sheet as they are read there: a date is a number of days, and only its format says
//! that it is one.

use maia_base::time;

/// What the format of a cell makes of a number, as far as it changes what is read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Format {
    #[default]
    Plain,
    Percent,
    Date,
    Time,
    Both,
    /// Hours that go on after the day has ended.
    Hours,
    /// A date or a time: which of them it is differs between Chinese, Japanese and Korean.
    Eastern,
}

impl Format {
    /// One of those that every program knows, by its number.
    pub(super) fn built_in(number: u32) -> Self {
        match number {
            9 | 10 => Self::Percent,
            14..=17 => Self::Date,
            18..=21 | 45 | 47 => Self::Time,
            22 => Self::Both,
            46 => Self::Hours,
            27..=36 | 50..=58 => Self::Eastern,
            _ => Self::Plain,
        }
    }

    /// One that is written out, such as `dd/mm/yyyy;@`.
    pub(super) fn of(code: &str) -> Self {
        let mut letters = String::new();
        let mut rest = code.chars();
        // Colours, conditions and languages are in brackets, words in quotes, single letters
        // behind a stroke.
        while let Some(letter) = rest.next() {
            match letter {
                ';' => break,
                '"' => drop(rest.by_ref().find(|letter| *letter == '"')),
                '\\' | '_' | '*' => drop(rest.next()),
                '[' => {
                    let inside: String =
                        rest.by_ref().take_while(|letter| *letter != ']').collect();
                    if matches!(
                        inside.to_ascii_lowercase().as_str(),
                        "h" | "hh" | "m" | "mm"
                    ) {
                        return Self::Hours;
                    }
                }
                letter => letters.push(letter.to_ascii_lowercase()),
            }
        }
        if letters.contains("general") {
            return Self::Plain;
        }
        let has = |wanted: [char; 2]| letters.contains(wanted);
        match (has(['y', 'd']), has(['h', 's'])) {
            (true, true) => Self::Both,
            (true, false) => Self::Date,
            (false, true) => Self::Time,
            (false, false) if letters.contains('m') => Self::Date,
            (false, false) if letters.contains('%') => Self::Percent,
            (false, false) => Self::Plain,
        }
    }

    /// The number `written` in this format. What is no number stays as it is. `since_1904` is how
    /// some sheets count their days.
    pub(super) fn say(self, written: &str, since_1904: bool) -> String {
        /// The last day of the year 9999.
        const LAST: f64 = 2_958_466.0;
        let Some(number) = written
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|it| it.is_finite())
        else {
            return written.trim().to_owned();
        };
        let is_day = (0.0..LAST).contains(&number);
        let format = match self {
            Self::Eastern if number < 1.0 => Self::Time,
            Self::Eastern if number.fract() == 0.0 => Self::Date,
            Self::Eastern => Self::Both,
            _ => self,
        };
        match format {
            Self::Percent => format!("{}%", rounded(number * 100.0)),
            Self::Date | Self::Time | Self::Both | Self::Hours if is_day => {
                let seconds = (number * 86_400.0).round() as i64;
                let (day, second) = (seconds / 86_400, seconds % 86_400);
                let clock = |hours: i64| match (second / 60 % 60, second % 60) {
                    (minutes, 0) => format!("{hours}:{minutes:02}"),
                    (minutes, seconds) => format!("{hours}:{minutes:02}:{seconds:02}"),
                };
                match format {
                    Self::Hours => clock(seconds / 3600),
                    Self::Time => clock(second / 3600),
                    Self::Date => date(day, since_1904),
                    _ => format!("{} {}", date(day, since_1904), clock(second / 3600)),
                }
            }
            _ => rounded(number),
        }
    }
}

/// Without what computers leave behind their last true digit: 0.3 and not 0.30000000000000004.
fn rounded(number: f64) -> String {
    let short = format!("{number:.14e}").parse::<f64>().unwrap_or(number);
    if short != 0.0 && !(1e-7..1e16).contains(&short.abs()) {
        return format!("{short:e}");
    }
    format!("{short}")
}

/// The day of a sheet as year, month and day.
fn date(day: i64, since_1904: bool) -> String {
    // The sheets that count from 1900 have a 29th of February in it, which never was.
    let first = match (since_1904, day) {
        (true, _) => 24_107,
        (false, ..60) => 25_568,
        (false, _) => 25_569,
    };
    let (year, month, day) = time::from_day(day - first);
    format!("{year:04}-{month:02}-{day:02}")
}
