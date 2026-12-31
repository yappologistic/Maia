//! How large everything is drawn: the setting `font_size`, which people see as a share of the usual
//! size. The setting is in points for the files that older versions wrote.

/// The size that everything is drawn for, which is 100 %.
const USUAL: f32 = 12.0;

/// The smallest and the largest that can be chosen: 70 % and 200 %.
pub const ENDS: [f32; 2] = [8.4, 24.0];

/// What lies between two that can be chosen: 5 %.
pub const STEP: f32 = 0.6;

/// What the keys for a larger and a smaller font change it by, as a share.
const BY: f32 = 0.1;

/// How large `size` is next to the usual size, which is 1.
pub fn share(size: f32) -> f32 {
    size / USUAL
}

/// The size that is `share` of the usual one.
pub fn of(share: f32) -> f32 {
    share * USUAL
}

/// `size` in words: "80 %".
pub fn says(size: f32) -> String {
    format!("{:.0} %", share(size) * 100.0)
}

/// The next larger or smaller whole tenth after `size`. At an end it stays there.
pub fn next(size: f32, larger: bool) -> f32 {
    // What is a tenth but for how numbers are kept counts as one.
    const NEAR: f32 = 0.01;
    let tenths = share(size) / BY;
    let next = if larger {
        (tenths + NEAR).floor() + 1.0
    } else {
        (tenths - NEAR).ceil() - 1.0
    };
    of(next * BY).clamp(ENDS[0], ENDS[1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_lead_through_every_tenth_and_back() {
        let mut size = of(1.0);
        let mut seen = Vec::new();
        for larger in [[false; 5].as_slice(), &[true; 15], &[false; 15]].concat() {
            size = next(size, larger);
            seen.push(says(size));
        }
        let down = (7..=9).rev().chain([7, 7]);
        let up = (8..=20).chain([20, 20]);
        let back = (7..=19).rev().chain([7, 7]);
        let all = down.chain(up).chain(back);
        let all: Vec<String> = all.map(|tenth| format!("{tenth}0 %")).collect();
        assert_eq!(seen, all);
    }

    /// Sizes that older versions let people choose are between the tenths.
    #[test]
    fn from_any_size_a_key_goes_the_way_it_says_and_no_further_than_a_tenth() {
        for at in 80..=280_u16 {
            let size = f32::from(at) / 10.0;
            for larger in [true, false] {
                let to = next(size, larger);
                assert!((ENDS[0]..=ENDS[1]).contains(&to), "{size}");
                if (ENDS[0]..=ENDS[1]).contains(&size) {
                    let by = if larger { to - size } else { size - to };
                    assert!((0.0..=1.33).contains(&by), "{size} to {to}");
                    let is_at_end = to <= ENDS[0] || to >= ENDS[1];
                    assert!(by > 0.0 || is_at_end, "{size}");
                }
            }
        }
    }
}
