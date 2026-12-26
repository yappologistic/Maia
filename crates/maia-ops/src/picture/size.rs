//! The size a copy of a picture gets.

/// The longest side that can be asked for: longer than any screen or print.
pub const MOST_SIDE: u32 = 30_000;
/// The most that can be asked for in percent.
pub const MOST_PERCENT: f32 = 1000.0;

/// How large a copy is to be. It keeps its shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    /// So many percent of the picture.
    Percent(f32),
    /// No larger than this on its longer side: a smaller picture stays as it is.
    AtMost(u32),
    /// This long on its longer side.
    Longer(u32),
    /// As large as fits into this width and height.
    Within(u32, u32),
}

impl Size {
    /// What a person types: "1280", "1280 × 720" (or with an x, a star or a space) or "50%".
    pub fn typed(text: &str) -> Option<Self> {
        let text = text.trim();
        if let Some(percent) = text.strip_suffix('%') {
            let percent: f32 = percent.trim().replace(',', ".").parse().ok()?;
            return (percent > 0.0 && percent <= MOST_PERCENT).then_some(Self::Percent(percent));
        }
        let between = |char: char| matches!(char, 'x' | 'X' | '×' | '*') || char.is_whitespace();
        let sides = text.split(between).filter(|side| !side.is_empty());
        let side = |side: &str| {
            let side = side.parse().ok()?;
            (1..=MOST_SIDE).contains(&side).then_some(side)
        };
        let sides: Option<Vec<u32>> = sides.map(side).collect();
        match *sides?.as_slice() {
            [side] => Some(Self::Longer(side)),
            [width, height] => Some(Self::Within(width, height)),
            _ => None,
        }
    }

    /// What to say when a size could not be read.
    pub const HINT: &'static str = "Type a size such as 1280, 1280 × 720 or 50%";

    /// Width and height of a picture of the size `now` when it is made so; `None` when it is so
    /// already.
    pub fn of(self, now: [u32; 2]) -> Option<[u32; 2]> {
        let [width, height] = now.map(f64::from);
        let longer = width.max(height);
        let by = match self {
            Self::Percent(percent) => f64::from(percent) / 100.0,
            Self::AtMost(side) if longer <= f64::from(side) => return None,
            Self::AtMost(side) | Self::Longer(side) => f64::from(side) / longer,
            Self::Within(most_width, most_height) => {
                (f64::from(most_width) / width).min(f64::from(most_height) / height)
            }
        };
        // Ten times a large picture is more than any program holds in memory.
        let by = by.min(f64::from(MOST_SIDE) / longer).max(0.0);
        let new = [width, height].map(|side| ((side * by).round() as u32).max(1));
        (new != now).then_some(new)
    }

    /// Why nothing was made for so many pictures: "It's already within 1920 px".
    pub fn already(self, pictures: usize) -> String {
        let they = if pictures == 1 { "It's" } else { "They're" };
        match self {
            Self::AtMost(side) => format!("{they} already within {side} px"),
            _ => format!("{they} already that size"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_is_typed_in_many_ways() {
        assert_eq!(Size::typed("1280"), Some(Size::Longer(1280)));
        for text in [
            "1280 × 720",
            "1280x720",
            "1280 X 720",
            "1280*720",
            " 1280 720 ",
        ] {
            assert_eq!(Size::typed(text), Some(Size::Within(1280, 720)), "{text}");
        }
        assert_eq!(Size::typed("50%"), Some(Size::Percent(50.0)));
        assert_eq!(Size::typed("12,5 %"), Some(Size::Percent(12.5)));
        for text in [
            "", "0", "big", "1x2x3", "-5", "40000", "0%", "NaN%", "1e9%", "2000%",
        ] {
            assert_eq!(Size::typed(text), None, "{text}");
        }
    }

    #[test]
    fn a_picture_keeps_its_shape() {
        assert_eq!(Size::AtMost(1920).of([4032, 3024]), Some([1920, 1440]));
        assert_eq!(Size::AtMost(1920).of([1000, 800]), None);
        assert_eq!(Size::Percent(25.0).of([4032, 3024]), Some([1008, 756]));
        assert_eq!(Size::Longer(600).of([300, 200]), Some([600, 400]));
        assert_eq!(Size::Within(100, 100).of([300, 200]), Some([100, 67]));
        assert_eq!(Size::Percent(100.0).of([300, 200]), None);
        assert_eq!(Size::Longer(10).of([9000, 1]), Some([10, 1]));
        let most = Size::Percent(MOST_PERCENT).of([20_000, 10_000]);
        assert_eq!(most, Some([MOST_SIDE, MOST_SIDE / 2]));
        assert_eq!(Size::AtMost(1920).already(1), "It's already within 1920 px");
        assert_eq!(Size::Longer(5).already(2), "They're already that size");
    }
}
