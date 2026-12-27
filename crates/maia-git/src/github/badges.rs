//! The achievements on a public profile. No question to GitHub gives them, so they are read
//! from the page itself, and there are none when the page changes shape.

use serde_json::{Value, json};

/// Badges that are read. GitHub has fewer.
const MOST: usize = 16;

/// How far an achievement has got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tier {
    /// Without one yet.
    #[default]
    Plain,
    /// The first.
    Bronze,
    /// The second.
    Silver,
    /// The third.
    Gold,
}

/// An achievement on GitHub.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Badge {
    /// GitHub's word for it in addresses: "pull-shark".
    pub id: String,
    /// "Pull Shark"
    pub name: String,
    /// What its ring shows.
    pub tier: Tier,
    /// The "x2" on it; 1 without.
    pub count: u8,
}

impl Badge {
    /// "Pull Shark ×2"
    pub fn label(&self) -> String {
        if self.count > 1 {
            format!("{} \u{d7}{}", self.name, self.count)
        } else {
            self.name.clone()
        }
    }

    /// The red, green and blue of its disc.
    pub fn colour(&self) -> [u8; 3] {
        match &*self.id {
            "pull-shark" => [0x2a, 0x5a, 0x8a],
            "starstruck" => [0x8a, 0x5a, 0x1a],
            "quickdraw" => [0x6a, 0x3a, 0x8a],
            "yolo" => [0x8a, 0x2a, 0x3a],
            "pair-extraordinaire" => [0x2a, 0x6a, 0x5a],
            "galaxy-brain" => [0x3a, 0x3a, 0x7a],
            "public-sponsor" | "heart-on-your-sleeve" => [0x8a, 0x2a, 0x5a],
            "open-sourcerer" => [0x2a, 0x6a, 0x3a],
            "arctic-code-vault-contributor" => [0x2a, 0x5a, 0x6a],
            // One that is newer than this list has a colour of its own as well.
            other => {
                let sum = other.bytes().fold(7_u32, |sum, byte| {
                    sum.wrapping_mul(31).wrapping_add(byte.into())
                });
                let shade = |from: u8, of: u32, most: u32| from + (sum / of % most) as u8;
                [
                    shade(0x30, 1, 0x50),
                    shade(0x30, 7, 0x50),
                    shade(0x50, 49, 0x40),
                ]
            }
        }
    }

    pub(super) fn to_json(&self) -> Value {
        let tier = match self.tier {
            Tier::Plain => 0,
            Tier::Bronze => 1,
            Tier::Silver => 2,
            Tier::Gold => 3,
        };
        json!([self.id, self.name, tier, self.count])
    }

    pub(super) fn from_json(value: &Value) -> Option<Self> {
        Some(Self {
            id: value.get(0)?.as_str()?.to_owned(),
            name: value.get(1)?.as_str()?.to_owned(),
            tier: match value.get(2)?.as_u64()? {
                1 => Tier::Bronze,
                2 => Tier::Silver,
                3 => Tier::Gold,
                _ => Tier::Plain,
            },
            count: value.get(3)?.as_u64()?.try_into().ok()?,
        })
    }
}

impl Tier {
    /// The red, green and blue of the ring.
    pub fn colour(self) -> [u8; 3] {
        match self {
            Self::Plain => [0x70, 0x70, 0x70],
            Self::Bronze => [0xc2, 0x7a, 0x3a],
            Self::Silver => [0xa8, 0xb0, 0xb8],
            Self::Gold => [0xe8, 0xc0, 0x60],
        }
    }
}

/// The badges on a profile page: name and id from each picture, the tier from the name of its
/// file, the count from the label beside it. Each is there more than once; the first counts.
pub(super) fn read(page: &str) -> Vec<Badge> {
    let mut found: Vec<Badge> = Vec::new();
    // The picture's address comes before its text, and the count after it.
    let mark = "alt=\"Achievement: ";
    for (before, piece) in page.split(mark).zip(page.split(mark).skip(1)) {
        let tag = before.rsplit('<').next().unwrap_or_default();
        let Some((name, after)) = piece.split_once('"') else {
            break;
        };
        let after = after.split("</a>").next().unwrap_or_default();
        let id = tag
            .split_once("/achievements/")
            .and_then(|(_, rest)| rest.split('/').next())
            .unwrap_or_default();
        let is_id = !id.is_empty()
            && id.len() <= 60
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        let name = name.trim();
        if !is_id || name.is_empty() || name.len() > 40 || found.iter().any(|b| b.id == id) {
            continue;
        }
        let tier = [
            ("-gold-", Tier::Gold),
            ("-silver-", Tier::Silver),
            ("-bronze-", Tier::Bronze),
        ];
        let count = after
            .split_once(">x")
            .and_then(|(_, rest)| rest.split('<').next());
        found.push(Badge {
            id: id.to_owned(),
            name: name.to_owned(),
            tier: tier
                .into_iter()
                .find(|(word, _)| tag.contains(word))
                .map_or(Tier::Plain, |(_, tier)| tier),
            count: count.and_then(|n| n.trim().parse().ok()).unwrap_or(1),
        });
        if found.len() == MOST {
            break;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::github::tests::BADGES;

    #[test]
    fn badges_are_read_from_the_page() {
        let found = read(BADGES);
        let told: Vec<_> = found.iter().map(|b| (&*b.id, b.label(), b.tier)).collect();
        assert_eq!(
            told,
            [
                ("starstruck", "Starstruck \u{d7}4".to_owned(), Tier::Bronze),
                ("quickdraw", "Quickdraw".to_owned(), Tier::Plain),
                ("pull-shark", "Pull Shark \u{d7}2".to_owned(), Tier::Gold),
            ]
        );
        assert_eq!(read(&format!("{BADGES}{BADGES}")), found, "each once");
        for badge in &found {
            assert_eq!(Badge::from_json(&badge.to_json()).as_ref(), Some(badge));
        }
    }

    #[test]
    fn a_page_of_another_shape_has_none() {
        for page in [
            "<html><body>Profile</body></html>",
            "alt=\"Achievement: Broken",
            "alt=\"Achievement: \"",
            "<img /achievements/\u{e9}/ alt=\"Achievement: X\">",
        ] {
            assert!(read(page).is_empty(), "{page}");
        }
    }
}
