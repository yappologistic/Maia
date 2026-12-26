//! One place of the grid: a character and how it looks.

/// A colour as a program asked for it. What the first sixteen look like is the theme's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Colour {
    /// The theme's own text or background colour.
    #[default]
    Default,
    /// One of xterm's 256.
    Palette(u8),
    /// Red, green and blue.
    Rgb(u8, u8, u8),
}

/// What text looks like besides its colours, and what kind of cell holds it: a set of flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Looks(u16);

impl Looks {
    /// Nothing special.
    pub const PLAIN: Self = Self(0);
    /// Bold.
    pub const BOLD: Self = Self(1);
    /// Fainter than the rest.
    pub const DIM: Self = Self(1 << 1);
    /// Italic.
    pub const ITALIC: Self = Self(1 << 2);
    /// Underlined, in any of the ways a program can ask for.
    pub const UNDERLINE: Self = Self(1 << 3);
    /// Text and background colour swapped.
    pub const INVERSE: Self = Self(1 << 4);
    /// Struck through.
    pub const STRIKE: Self = Self(1 << 5);
    /// Not to be seen.
    pub const HIDDEN: Self = Self(1 << 6);
    /// The left half of a wide character.
    pub const WIDE: Self = Self(1 << 7);
    /// The right half of a wide character. It has no text of its own.
    pub const SPACER: Self = Self(1 << 8);
    /// Part of a hyperlink.
    pub const LINKED: Self = Self(1 << 9);
    /// Combining marks are drawn with its character.
    pub const MARKED: Self = Self(1 << 10);

    /// What a program chooses, without what the grid adds.
    pub(crate) const CHOSEN: Self = Self(0x7f);
    /// What makes even a space visible.
    const SEEN_ON_SPACE: Self = Self(Self::INVERSE.0 | Self::UNDERLINE.0 | Self::STRIKE.0);

    /// Whether any flag of `other` is set.
    pub const fn has(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// With the flags of `other` as well.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Without the flags of `other`.
    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// Only the flags that are in `other` too.
    #[must_use]
    pub const fn only(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }
}

/// How text is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    /// The text's colour.
    pub ink: Colour,
    /// The background's.
    pub paper: Colour,
    /// The rest.
    pub looks: Looks,
}

impl Style {
    /// The theme's colours and nothing special.
    pub const PLAIN: Self = Self {
        ink: Colour::Default,
        paper: Colour::Default,
        looks: Looks::PLAIN,
    };

    /// Only what a program chose, without what the grid added.
    pub(crate) fn chosen(self) -> Self {
        Self {
            looks: self.looks.only(Looks::CHOSEN),
            ..self
        }
    }
}

/// One place of the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    /// Its character; a space when it is empty or the right half of a wide one.
    pub character: char,
    /// How it is drawn.
    pub style: Style,
}

impl Cell {
    /// Never written to.
    pub const BLANK: Self = Self {
        character: ' ',
        style: Style::PLAIN,
    };

    /// An erased cell keeps the background colour in use, as xterm does.
    pub(crate) const fn erased(paper: Colour) -> Self {
        Self {
            character: ' ',
            style: Style {
                paper,
                ..Style::PLAIN
            },
        }
    }

    /// Whether there is nothing to see: a space with no background and no line through it.
    pub(crate) fn is_empty(self) -> bool {
        self.character == ' '
            && self.style.paper == Colour::Default
            && !self
                .style
                .looks
                .has(Looks::SEEN_ON_SPACE.with(Looks::MARKED))
    }

    /// Columns it takes: two for a wide character, none for the half that follows it.
    pub(crate) fn columns(self) -> usize {
        if self.style.looks.has(Looks::WIDE) {
            2
        } else {
            usize::from(!self.style.looks.has(Looks::SPACER))
        }
    }

    /// Left as a blank where half of a wide character was written over.
    pub(crate) fn halved(self) -> Self {
        Self {
            character: ' ',
            style: self.style.chosen(),
        }
    }
}
