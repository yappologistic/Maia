//! Buttons.

use rune::{Color, El, Icon, IntoPressHandler, TxHandler};

use crate::look::Look;
use crate::mac::Ground;
use crate::show::{dot, keys_at_end, line, spinner};
use crate::style;

/// How much of the ink is left on a button of macOS that can do nothing now.
const OFF: f32 = 0.3;

/// How much a button asks for attention.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// The one thing to do here.
    Main,
    /// Something else to do.
    #[default]
    Quiet,
    /// Beside a stronger one, or in a bar.
    Plain,
    /// Something is lost by it.
    Danger,
}

impl Kind {
    fn paint(self, look: &Look) -> (Option<Color>, Color) {
        let c = &look.colors;
        match self {
            Self::Main => (Some(c.accent), c.on_accent),
            Self::Quiet => (Some(look.standard()), c.ink),
            Self::Plain => (None, c.ink),
            Self::Danger => {
                let light = maia_theme::contrast(c.danger, Color::WHITE);
                let dark = maia_theme::contrast(c.danger, Color::BLACK);
                (
                    Some(c.danger),
                    if light > dark {
                        Color::WHITE
                    } else {
                        Color::BLACK
                    },
                )
            }
        }
    }

    /// Its ground and ink in every state in the manner of macOS. One in a bar has none of its own.
    fn mac(self, look: &Look) -> Option<Ground> {
        match self {
            Self::Main => Some(look.mac_main()),
            Self::Quiet => Some(look.mac_control()),
            Self::Danger => Some(look.mac_harm()),
            Self::Plain => None,
        }
    }

    /// `button` with the line that goes around one of this kind.
    fn edged(self, look: &Look, button: El) -> El {
        match self {
            Self::Main | Self::Danger => look.standing_strong(button),
            Self::Quiet => look.standing(button),
            Self::Plain => button,
        }
    }
}

/// A button with words on it.
pub struct Button<'a> {
    look: &'a Look,
    key: String,
    label: String,
    kind: Kind,
    icon: Option<&'static Icon>,
    keys: Vec<String>,
    help: Option<String>,
    caps: Vec<String>,
    off: bool,
    busy: bool,
    press: Option<TxHandler>,
}

impl<'a> Button<'a> {
    /// A button that says `label`. `key` is its own in the window.
    pub fn new(look: &'a Look, key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            look,
            key: key.into(),
            label: label.into(),
            kind: Kind::default(),
            icon: None,
            keys: Vec::new(),
            help: None,
            caps: Vec::new(),
            off: false,
            busy: false,
            press: None,
        }
    }

    /// How much it asks for attention.
    #[must_use]
    pub fn kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }

    /// A sign before its words.
    #[must_use]
    pub fn icon(mut self, icon: &'static Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// What more there is to say about it, and its keys, once the pointer rests on it.
    #[must_use]
    pub fn help(mut self, what: impl Into<String>, keys: Vec<String>) -> Self {
        self.help = Some(what.into());
        self.keys = keys;
        self
    }

    /// The keys that do the same, on the button after its words.
    #[must_use]
    pub fn caps(mut self, keys: Vec<String>) -> Self {
        self.caps = keys;
        self
    }

    /// Whether there is nothing it could do now.
    #[must_use]
    pub fn off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }

    /// Whether what it does is being done.
    #[must_use]
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// What it does.
    #[must_use]
    pub fn on_press<M>(mut self, press: impl IntoPressHandler<M>) -> Self {
        self.press = Some(press.into_tx_handler());
        self
    }

    /// The element.
    pub fn el(self) -> El {
        let look = self.look;
        let still = self.off || self.busy;
        let mac = self.kind.mac(look).filter(|_| look.is_mac());
        let (ground, ink) = match mac {
            // The words fade here, and the ground has a colour of its own for it.
            Some(it) => (
                None,
                it.ink
                    .alpha(it.ink.a * if self.off { it.faded[0] } else { 1.0 }),
            ),
            None => self.kind.paint(look),
        };
        let sign = if self.busy {
            Some(spinner(look, 15.0, ink))
        } else {
            self.icon.map(|icon| rune::icon(icon, 15.0).color(ink))
        };
        let words = rune::text(self.label.clone())
            .font(look.label())
            .color(ink)
            .nowrap();
        let mut button = rune::row()
            .key(self.key)
            .h(look.high())
            .px(if look.is_mac() { 12.5 } else { 12.0 })
            .gap(6.0)
            .center()
            .radius(look.corner(style::CONTROL))
            .role("button")
            .label(self.label)
            .busy(self.busy)
            .disabled(still)
            .children(sign)
            .child(words)
            .children(
                (!self.caps.is_empty())
                    .then(|| keys_at_end(look, &self.caps, mac.map(|it| it.ink))),
            );
        if !look.is_mac() {
            button = self.kind.edged(look, button);
        }
        if let Some(help) = self.help {
            button = look.helped_with(button, help, &self.keys);
        }
        match (self.press, mac) {
            (Some(press), Some(ground)) if !still => look.pushes(button, ground).on_press(press),
            (Some(press), None) if !still => {
                let button = look.answers(button, ground);
                // While one of Windows is held, its words step back.
                let fades = look.is_windows() && matches!(self.kind, Kind::Quiet);
                let button = if fades {
                    button.press_color(look.colors.quiet)
                } else {
                    button
                };
                button.on_press(press)
            }
            (_, Some(ground)) => {
                let [_, line] = ground.faded;
                look.mac_outlined_as(button.fill(ground.off), ground.off, line)
            }
            _ => {
                let button = match ground {
                    Some(ground) => button.fill(ground),
                    None => button,
                };
                if self.off {
                    button.opacity(0.45)
                } else {
                    button
                }
            }
        }
    }
}

/// A button with only a sign. What it does is said by its tooltip and to screen readers.
pub struct IconButton<'a> {
    look: &'a Look,
    key: String,
    icon: &'static Icon,
    label: String,
    help: Option<String>,
    keys: Vec<String>,
    on: Option<bool>,
    open: Option<bool>,
    dotted: bool,
    off: bool,
    size: f32,
    word: Option<String>,
    ink: Option<Color>,
    press: Option<TxHandler>,
}

impl<'a> IconButton<'a> {
    /// How much higher one with its name under the sign is.
    pub const WORD: f32 = 14.0;

    /// A button with `icon` that does what `label` says. `key` is its own in the window.
    pub fn new(
        look: &'a Look,
        key: impl Into<String>,
        icon: &'static Icon,
        label: impl Into<String>,
    ) -> Self {
        Self {
            look,
            key: key.into(),
            icon,
            label: label.into(),
            help: None,
            keys: Vec::new(),
            on: None,
            open: None,
            dotted: false,
            off: false,
            size: 28.0,
            word: None,
            ink: None,
            press: None,
        }
    }

    /// The keys that do the same.
    #[must_use]
    pub fn keys(mut self, keys: Vec<String>) -> Self {
        self.keys = keys;
        self
    }

    /// What there is to say in place of its name, once the pointer rests on it.
    #[must_use]
    pub fn help(mut self, what: impl Into<String>) -> Self {
        self.help = Some(what.into());
        self
    }

    /// A dot at its corner when there is more to it than usual, which its help should tell.
    #[must_use]
    pub fn dotted(mut self, dotted: bool) -> Self {
        self.dotted = dotted;
        self
    }

    /// It stays in when it is on.
    #[must_use]
    pub fn on(mut self, on: bool) -> Self {
        self.on = Some(on);
        self
    }

    /// Whether the menu that it opens is open, where it is to say so.
    #[must_use]
    pub fn open(mut self, open: Option<bool>) -> Self {
        self.open = open;
        self
    }

    /// Whether there is nothing it could do now.
    #[must_use]
    pub fn off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }

    /// The length of its sides, 28 without this.
    #[must_use]
    pub fn size(mut self, points: f32) -> Self {
        self.size = points;
        self
    }

    /// A word under the sign, for which it is higher by [`Self::WORD`] and as much wider as it
    /// takes.
    #[must_use]
    pub fn word(mut self, word: Option<String>) -> Self {
        self.word = word;
        self
    }

    /// The colour of its sign.
    #[must_use]
    pub fn ink(mut self, ink: Color) -> Self {
        self.ink = Some(ink);
        self
    }

    /// What it does.
    #[must_use]
    pub fn on_press<M>(mut self, press: impl IntoPressHandler<M>) -> Self {
        self.press = Some(press.into_tx_handler());
        self
    }

    /// The element.
    pub fn el(self) -> El {
        let look = self.look;
        let c = &look.colors;
        let lit = self.on == Some(true);
        // On macOS the ground says that it is on, and its sign is as dark as text.
        let ink = self.ink.unwrap_or(match (look.is_mac(), lit) {
            (true, _) => c.ink,
            (false, true) => c.accent_text,
            (false, false) => c.quiet,
        });
        let sign = (self.size * 0.58).round().clamp(12.0, 18.0);
        let sign = if look.is_windows() && sign >= 15.0 {
            // Those of the system are drawn for this size.
            look.seen(16.0)
        } else {
            sign
        };
        let is_named = self.word.is_some();
        let word = self.word.map(|word| {
            let ink = if self.off { c.quiet } else { c.ink };
            line(word, style::SMALL, ink).a11y_hidden()
        });
        let button = if is_named {
            rune::col()
                .h(self.size + Self::WORD)
                .min_w(self.size)
                .px(5.0)
                .gap(3.0)
        } else {
            rune::row().size(self.size, self.size)
        };
        let mut button = button
            .key(self.key)
            .center()
            .radius(if look.is_mac() && !is_named {
                look.within(self.size / 2.0, 0.0)
            } else {
                look.corner(style::CONTROL.min(self.size * 0.3))
            })
            .role("button")
            .disabled(self.off)
            .child(rune::icon(self.icon, sign).color(ink))
            .children(word)
            .children(
                self.dotted
                    .then(|| dot(c.accent, 6.0).pin(None, Some(3.0), Some(3.0), None)),
            );
        if let Some(on) = self.on {
            button = button.checked(on);
        }
        if let Some(open) = self.open {
            button = button.expanded(open);
        }
        let help = self.help.as_ref().unwrap_or(&self.label);
        let button = look.told(button, help, &self.keys).label(self.label);
        match self.press {
            Some(press) if !self.off => {
                let is_grounded = lit || look.grounded;
                let ground = is_grounded.then_some(if look.is_mac() && lit {
                    c.press
                } else {
                    c.hover
                });
                let ground = (self.open == Some(true)).then_some(c.press).or(ground);
                look.answers(button, ground).on_press(press)
            }
            _ if self.off => button.opacity(if look.is_mac() { OFF } else { 0.4 }),
            _ => button,
        }
    }
}
