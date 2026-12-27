//! The bits between two markers.

/// Reads bits from the coded part of a scan, where a zero byte follows every 0xFF that is data.
pub(super) struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
    /// The next bits, from the highest down.
    held: u64,
    /// How many of `held` are bits of the file or `padding`.
    count: u32,
    /// Zeros put behind the last bits of the file.
    padding: u32,
}

impl<'a> Bits<'a> {
    pub(super) fn new(bytes: &'a [u8], at: usize) -> Self {
        Self {
            bytes,
            at,
            held: 0,
            count: 0,
            padding: 0,
        }
    }

    /// Has at least 32 bits ready, enough for any code and the number behind it.
    #[inline]
    pub(super) fn ready(&mut self) {
        if self.count < 32 {
            self.fill();
        }
    }

    fn fill(&mut self) {
        const ONES: u64 = 0x0101_0101_0101_0101;
        if let Some(next) = self.bytes.get(self.at..).and_then(<[u8]>::first_chunk::<8>) {
            let word = u64::from_be_bytes(*next);
            let has_marker = (!word).wrapping_sub(ONES) & word & (ONES << 7) != 0;
            if !has_marker {
                self.held |= word >> self.count;
                let whole = (64 - self.count) / 8;
                self.at += whole as usize;
                self.count += whole * 8;
                return;
            }
        }
        while self.count <= 56 {
            let next = |ahead: usize| self.bytes.get(self.at + ahead).copied();
            let byte = match (next(0), next(1)) {
                (Some(0xFF), Some(0)) => {
                    self.at += 2;
                    0xFF
                }
                // A marker, or the end of the file.
                (Some(0xFF) | None, _) => {
                    self.padding += 8;
                    0
                }
                (Some(byte), _) => {
                    self.at += 1;
                    byte
                }
            };
            self.held |= u64::from(byte) << (56 - self.count);
            self.count += 8;
        }
    }

    /// Whether more was read than the file has.
    #[inline]
    pub(super) fn exhausted(&self) -> bool {
        self.count < self.padding
    }

    /// The next 16 bits, left where they are.
    #[inline]
    pub(super) fn peek(&self) -> u16 {
        (self.held >> 48) as u16
    }

    /// Leaves out `count` bits, at most 32 between two calls of `ready`.
    #[inline]
    pub(super) fn skip(&mut self, count: u32) {
        self.held <<= count;
        self.count = self.count.saturating_sub(count);
    }

    /// The next `count` bits as a number, for `count` up to 16.
    #[inline]
    pub(super) fn take(&mut self, count: u32) -> u32 {
        let value = (self.held >> 32 >> (32 - count)) as u32;
        self.skip(count);
        value
    }

    /// The next bit.
    #[inline]
    pub(super) fn bit(&mut self) -> bool {
        self.ready();
        self.take(1) == 1
    }

    /// A number of `size` bits whose first bit says whether it is negative.
    #[inline]
    pub(super) fn signed(&mut self, size: u32) -> i32 {
        extend(self.take(size), size)
    }

    /// Goes to the next marker. True when it is a restart, which is then behind us.
    pub(super) fn restart(&mut self) -> bool {
        self.held = 0;
        self.count = 0;
        self.padding = 0;
        self.at = next_marker(self.bytes, self.at);
        let restart = matches!(self.bytes.get(self.at + 1), Some(0xD0..=0xD7));
        if restart {
            self.at += 2;
        }
        restart
    }

    /// Where the bits stand in the file; markers follow somewhere after it.
    pub(super) fn position(&self) -> usize {
        self.at
    }
}

/// The value of `size` bits read as JPEG writes them: a first bit of zero means negative.
#[inline]
pub(super) fn extend(bits: u32, size: u32) -> i32 {
    let bits = bits as i32;
    if size == 0 || bits >> (size - 1) != 0 {
        bits
    } else {
        bits - (1 << size) + 1
    }
}

/// Where the first marker at or after `at` starts, or the end of the file.
pub(super) fn next_marker(bytes: &[u8], mut at: usize) -> usize {
    loop {
        let rest = bytes.get(at..).unwrap_or_default();
        let Some(found) = memchr::memchr(0xFF, rest) else {
            return bytes.len();
        };
        at += found;
        match bytes.get(at + 1) {
            Some(0x00) => at += 2,
            // Any number of 0xFF may come before a marker.
            Some(0xFF) => at += 1,
            Some(_) => return at,
            None => return bytes.len(),
        }
    }
}
