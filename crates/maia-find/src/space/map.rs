use super::ring::Key;

/// Blocks for single items. More are too small to point at, and share one.
const BLOCKS: usize = 300;

/// A rectangle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    /// Its left edge.
    pub x: f32,
    /// Its upper edge.
    pub y: f32,
    /// How wide it is.
    pub width: f32,
    /// How high it is.
    pub height: f32,
}

/// Lays out `sizes`, the biggest first, in `area`.
pub(super) fn lay_out(sizes: &[(usize, u64)], area: Area) -> Vec<(Key, Area)> {
    let real = sizes.iter().filter(|&&(_, size)| size > 0);
    let mut blocks: Vec<(Key, f64)> = real
        .clone()
        .take(BLOCKS)
        .map(|&(row, size)| (Key::Row(row), size as f64))
        .collect();
    let others: f64 = real.skip(BLOCKS).map(|&(_, size)| size as f64).sum();
    if others > 0.0 {
        blocks.push((Key::Others, others));
    }
    squarify(&blocks, area)
}

/// Fills `area` with a block for each size, in rows along its shorter side. A row is as long as
/// keeps its blocks nearest to squares.
fn squarify(sizes: &[(Key, f64)], area: Area) -> Vec<(Key, Area)> {
    let total: f64 = sizes.iter().map(|&(_, size)| size).sum();
    if total <= 0.0 || area.width < 1.0 || area.height < 1.0 {
        return Vec::new();
    }
    let scale = f64::from(area.width) * f64::from(area.height) / total;
    let mut out = Vec::with_capacity(sizes.len());
    let (mut left, mut rest) = (sizes, area);
    while !left.is_empty() {
        let side = f64::from(rest.width.min(rest.height));
        let (length, sum) = row(left, side, scale);
        let (row, after) = left.split_at(length);
        left = after;
        let across = rest.width >= rest.height;
        let room = if across { rest.width } else { rest.height };
        // The last block of a row and the last row end at the edge, whatever was lost to rounding.
        let thick = if after.is_empty() {
            room
        } else {
            ((sum / side) as f32).min(room)
        };
        let long = if across { rest.height } else { rest.width };
        let mut at = 0.0;
        for (place, &(key, size)) in row.iter().enumerate() {
            let length = if place + 1 == row.len() {
                long - at
            } else {
                ((size * scale / f64::from(thick)) as f32).min(long - at)
            };
            let block = if across {
                Area {
                    x: rest.x,
                    y: rest.y + at,
                    width: thick,
                    height: length,
                }
            } else {
                Area {
                    x: rest.x + at,
                    y: rest.y,
                    width: length,
                    height: thick,
                }
            };
            out.push((key, block));
            at += length;
        }
        if across {
            rest.x += thick;
            rest.width -= thick;
        } else {
            rest.y += thick;
            rest.height -= thick;
        }
    }
    out
}

/// How many of `sizes` go into a row along a side of this length, and the area they take.
fn row(sizes: &[(Key, f64)], side: f64, scale: f64) -> (usize, f64) {
    let areas = || sizes.iter().map(|&(_, size)| size * scale);
    let (mut sum, mut biggest, mut smallest) = (0.0_f64, 0.0_f64, f64::MAX);
    let mut worst = f64::MAX;
    for (length, area) in areas().enumerate() {
        let next = sum + area;
        (biggest, smallest) = (biggest.max(area), smallest.min(area));
        // How far the oddest block would be from a square.
        let odd =
            (side * side * biggest / (next * next)).max(next * next / (side * side * smallest));
        // Rounding can leave no room at all for the smallest: a row has one block even then.
        if length > 0 && odd > worst {
            return (length, sum);
        }
        (sum, worst) = (next, odd);
    }
    (sizes.len(), sum)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Area = Area {
        x: 10.0,
        y: 20.0,
        width: 800.0,
        height: 500.0,
    };

    fn overlap(a: Area, b: Area) -> f32 {
        let wide = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
        let high = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
        wide.max(0.0) * high.max(0.0)
    }

    #[test]
    fn what_is_too_small_to_see_does_not_hold_it_up() {
        let sizes = [2_752_000_000, 2_501_000_000, 388_000_000, 275, 1, 1];
        let rows: Vec<(usize, u64)> = sizes.into_iter().enumerate().collect();
        for width in [900.0, 901.5, 333.3, 12.0, 1.0] {
            let area = Area { width, ..AREA };
            let blocks = lay_out(&rows, area);
            assert_eq!(blocks.len(), rows.len(), "{width}");
            let inside = |block: &Area| {
                [block.x, block.y, block.width, block.height]
                    .iter()
                    .all(|side| side.is_finite())
                    && block.x + block.width <= area.x + area.width + 0.1
                    && block.y + block.height <= area.y + area.height + 0.1
            };
            assert!(blocks.iter().all(|(_, block)| inside(block)), "{blocks:?}");
        }
    }

    #[test]
    fn blocks_fill_the_area_by_their_shares() {
        let squares: Vec<u64> = (1..300).rev().map(|n| n * n).collect();
        for sizes in [
            vec![500, 300, 120, 50, 20, 5, 4, 1],
            vec![1; 37],
            squares,
            vec![42],
        ] {
            let rows: Vec<(usize, u64)> = sizes.iter().copied().enumerate().collect();
            let blocks = lay_out(&rows, AREA);
            assert_eq!(blocks.len(), sizes.len());
            let total: u64 = sizes.iter().sum();
            for (at, &(key, block)) in blocks.iter().enumerate() {
                assert_eq!(key, Key::Row(at));
                assert!(
                    overlap(block, AREA) >= block.width * block.height - 1.0,
                    "{block:?}"
                );
                let share = sizes[at] as f32 / total as f32 * AREA.width * AREA.height;
                let own = block.width * block.height;
                assert!(
                    (own - share).abs() < share * 0.01 + 0.5,
                    "{at}: {own} for {share}"
                );
                let others = blocks[at + 1..].iter();
                assert!(others.map(|&(_, other)| overlap(block, other)).sum::<f32>() < 1.0);
            }
            if sizes.len() == 8 {
                let odd = |area: Area| (area.width / area.height).max(area.height / area.width);
                assert!(blocks.iter().take(4).all(|&(_, block)| odd(block) < 3.0));
            }
        }
    }

    #[test]
    fn nothing_beside_something_huge_ends_too() {
        let blocks = lay_out(&[(0, 1 << 62), (1, 3), (2, 1), (3, 1)], AREA);
        assert_eq!(blocks.len(), 4);
        let sound = |area: Area| area.width.is_finite() && area.height.is_finite();
        assert!(blocks.iter().all(|&(_, block)| sound(block)));
    }

    #[test]
    fn many_small_ones_share_a_block() {
        let rows: Vec<(usize, u64)> = (0..1000).map(|row| (row, 10)).collect();
        let blocks = lay_out(&rows, AREA);
        assert_eq!(blocks.len(), BLOCKS + 1);
        let (key, others) = blocks[BLOCKS];
        assert_eq!(key, Key::Others);
        let share = others.width * others.height / (AREA.width * AREA.height);
        assert!((share - 0.7).abs() < 0.01);
    }

    #[test]
    fn nothing_makes_no_blocks() {
        assert_eq!(lay_out(&[], AREA), []);
        assert_eq!(lay_out(&[(0, 0)], AREA), []);
        let thin = Area { width: 0.5, ..AREA };
        assert_eq!(lay_out(&[(0, 1)], thin), []);
    }
}
