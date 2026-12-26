//! The plain formats that tools write to a pipe: PGM, PPM and PAM with one byte a channel.

use super::Raw;
use super::scale::Rows;

/// What stands before the pixels.
struct Head {
    size: [u32; 2],
    channels: usize,
    /// Where the pixels start.
    pixels: usize,
}

/// The longest header that is read. Real ones take a line or a few.
const LONGEST: usize = 4 << 10;

impl Head {
    fn read(bytes: &[u8]) -> Option<Self> {
        let start = bytes.get(..bytes.len().min(LONGEST))?;
        match start.get(..2)? {
            b"P7" => Self::pam(start),
            b"P5" => Self::numbers(start, 1),
            b"P6" => Self::numbers(start, 3),
            _ => None,
        }
    }

    /// `P6 640 480 255`, with comments anywhere, then one white byte.
    fn numbers(start: &[u8], channels: usize) -> Option<Self> {
        let mut at = 2;
        let mut numbers = [0_u32; 3];
        for number in &mut numbers {
            loop {
                match start.get(at)? {
                    b'#' => {
                        let rest = start.get(at..)?;
                        at += rest.iter().position(|&byte| byte == b'\n')?;
                    }
                    byte if byte.is_ascii_whitespace() => at += 1,
                    _ => break,
                }
            }
            while let Some(digit) = start.get(at).filter(|byte| byte.is_ascii_digit()) {
                let digit = u32::from(digit - b'0');
                *number = number.checked_mul(10)?.checked_add(digit)?;
                at += 1;
            }
        }
        let [width, height, most] = numbers;
        (most == 255).then_some(Self {
            size: [width, height],
            channels,
            pixels: at + 1,
        })
    }

    /// Lines of a name and a value, up to `ENDHDR`.
    fn pam(start: &[u8]) -> Option<Self> {
        let end = memchr::memmem::find(start, b"ENDHDR\n")?;
        let text = str::from_utf8(start.get(..end)?).ok()?;
        let value = |name: &str| {
            let line = text.lines().find_map(|line| line.strip_prefix(name))?;
            line.trim().parse::<u32>().ok()
        };
        (value("MAXVAL ")? == 255).then_some(Self {
            size: [value("WIDTH ")?, value("HEIGHT ")?],
            channels: value("DEPTH ")? as usize,
            pixels: end + 7,
        })
    }
}

/// The picture's size.
pub(super) fn size(bytes: &[u8]) -> Option<[u32; 2]> {
    Head::read(bytes).map(|head| head.size)
}

/// Reads a picture so that it fits a square of `most`, with what follows it.
pub(crate) fn decode(bytes: &[u8], most: u32) -> Option<(Raw, &[u8])> {
    let head = Head::read(bytes)?;
    if !super::allowed(head.size) || !(1..=4).contains(&head.channels) {
        return None;
    }
    let [width, height] = head.size.map(|side| side as usize);
    let row = width * head.channels;
    let pixels = bytes.get(head.pixels..)?;
    let (pixels, rest) = pixels.split_at_checked(row * height)?;
    let mut rows = Rows::new(head.size, most);
    let mut out = Vec::with_capacity(width * 4);
    for row in pixels.chunks_exact(row) {
        out.clear();
        for pixel in row.chunks_exact(head.channels) {
            out.extend_from_slice(&match *pixel {
                [grey] => [grey, grey, grey, 255],
                [grey, alpha] => [grey, grey, grey, alpha],
                [red, green, blue] => [red, green, blue, 255],
                [red, green, blue, alpha] => [red, green, blue, alpha],
                _ => return None,
            });
        }
        rows.push(&out);
    }
    let (rgba, size) = rows.finish();
    Some((Raw::plain(rgba, size), rest))
}
