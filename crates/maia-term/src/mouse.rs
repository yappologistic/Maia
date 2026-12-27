//! Telling programs of the mouse, when they ask to hear of it.

/// Which events a program wants to be told of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tracking {
    /// None: the mouse selects text.
    #[default]
    Off,
    /// Presses alone, and nothing about the keys held.
    Presses,
    /// Presses, releases and the wheel.
    Clicks,
    /// Those, and moving with a button held.
    Drags,
    /// Every movement.
    Motion,
}

impl Tracking {
    /// The one a private mode of xterm stands for.
    pub(crate) fn of_mode(mode: u16) -> Option<Self> {
        Some(match mode {
            9 => Self::Presses,
            1000 => Self::Clicks,
            1002 => Self::Drags,
            1003 => Self::Motion,
            _ => return None,
        })
    }

    fn wants(self, event: MouseEvent) -> bool {
        match self {
            Self::Off => false,
            Self::Presses => matches!(event, MouseEvent::Press(_)),
            Self::Clicks => !matches!(event, MouseEvent::Move(_)),
            Self::Drags => event != MouseEvent::Move(None),
            Self::Motion => true,
        }
    }
}

/// How a report is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Encoding {
    /// A byte a number, which reaches to column 223.
    #[default]
    Bytes,
    /// A character a number.
    Utf8,
    /// Decimal numbers, with an ending of its own for a release.
    Sgr,
    /// Decimal numbers.
    Urxvt,
}

impl Encoding {
    /// The one a private mode of xterm stands for.
    pub(crate) fn of_mode(mode: u16) -> Option<Self> {
        Some(match mode {
            1005 => Self::Utf8,
            1006 => Self::Sgr,
            1015 => Self::Urxvt,
            _ => return None,
        })
    }
}

/// Something the mouse did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseEvent {
    /// A button went down.
    Press(Button),
    /// A button was let go.
    Release(Button),
    /// The pointer went to another cell, with a button held or none.
    Move(Option<Button>),
    /// The wheel turned a notch up.
    WheelUp,
    /// The wheel turned a notch down.
    WheelDown,
}

/// A mouse button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// The left one.
    Left,
    /// The middle one.
    Middle,
    /// The right one.
    Right,
}

/// Keys held while something else happens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    /// Shift.
    pub shift: bool,
    /// Alt.
    pub alt: bool,
    /// Ctrl.
    pub ctrl: bool,
}

/// What a program asked for: which events, and how to write them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mouse {
    /// Which events.
    pub tracking: Tracking,
    /// How they are written.
    pub encoding: Encoding,
}

impl Mouse {
    /// Whether the program wants the mouse at all.
    pub fn is_wanted(self) -> bool {
        self.tracking != Tracking::Off
    }

    /// What to send for an event at a column and row of the screen, counted from zero; `None`
    /// when the program did not ask for it.
    pub fn report(
        self,
        event: MouseEvent,
        column: usize,
        row: usize,
        held: Modifiers,
    ) -> Option<Vec<u8>> {
        if !self.tracking.wants(event) {
            return None;
        }
        let mut code = match event {
            MouseEvent::Press(button) => button as u32,
            MouseEvent::Release(button) if self.encoding == Encoding::Sgr => button as u32,
            MouseEvent::Release(_) => 3,
            MouseEvent::Move(button) => 32 + button.map_or(3, |button| button as u32),
            MouseEvent::WheelUp => 64,
            MouseEvent::WheelDown => 65,
        };
        if self.tracking != Tracking::Presses {
            code += 4 * u32::from(held.shift) + 8 * u32::from(held.alt) + 16 * u32::from(held.ctrl);
        }
        let (x, y) = (column as u32 + 1, row as u32 + 1);
        Some(match self.encoding {
            Encoding::Sgr => {
                let end = if matches!(event, MouseEvent::Release(_)) {
                    'm'
                } else {
                    'M'
                };
                format!("\x1b[<{code};{x};{y}{end}").into_bytes()
            }
            Encoding::Urxvt => format!("\x1b[{};{x};{y}M", code + 32).into_bytes(),
            Encoding::Utf8 => {
                let mut report = String::from("\x1b[M");
                // Two bytes a character is as far as this one goes.
                report.extend(
                    [code, x, y]
                        .iter()
                        .filter_map(|number| char::from_u32((number + 32).min(0x7ff))),
                );
                report.into_bytes()
            }
            Encoding::Bytes => {
                let mut report = b"\x1b[M".to_vec();
                for number in [code, x, y] {
                    // Further than a byte tells, there is no way to say where.
                    report.push(u8::try_from(number + 32).ok()?);
                }
                report
            }
        })
    }
}
