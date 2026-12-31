//! What may be done with files and whose they are, changed for several at once and, when asked,
//! for all that is inside.

use std::path::PathBuf;

use maia_base::{folder, people};

use crate::administrator::Errand;
pub(crate) use crate::sys::permissions::{apply, turn};

/// Mode, owner and group.
pub type Rights = [u32; 3];

/// Those of a file, as they are written down.
pub(crate) fn numbers(rights: folder::Rights) -> Rights {
    [rights.mode, rights.user, rights.group]
}

/// Something whose rights changed, from what they were to what they became.
pub type Permitted = (PathBuf, Rights, Rights);

/// How many of them are written down. One change of more than that has no Undo: remembering it
/// would cost more than all other changes together.
pub(crate) const MOST_CHANGED: usize = 100_000;

/// A change: the bits of the mode turned on and off, and a new owner or group.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// Turned on.
    pub set: u32,
    /// Turned off.
    pub clear: u32,
    /// The number of the new owner.
    pub owner: Option<u32>,
    /// The number of the new group.
    pub group: Option<u32>,
}

impl Change {
    /// Whether it changes nothing.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// What the mode `old` becomes. A file inside a folder that is changed as a whole can be run
    /// afterwards only if someone could run it before: documents don't turn into programs.
    pub fn mode(&self, old: u32, file_inside: bool) -> u32 {
        let set = if file_inside && old & 0o111 == 0 {
            self.set & !0o111
        } else {
            self.set
        };
        (old & !self.clear) | set
    }

    /// The same as an administrator does it. `None` when it changes nothing.
    pub fn as_administrator(&self, paths: Vec<PathBuf>, deep: bool) -> Option<Errand> {
        let name = |list, number: Option<u32>| {
            number.map_or_else(String::new, |number| people::name(list, number))
        };
        let owner = (self.owner.is_some() || self.group.is_some()).then(|| {
            let owner = name(people::users(), self.owner);
            let group = name(people::groups(), self.group);
            if group.is_empty() {
                owner
            } else {
                format!("{owner}:{group}")
            }
        });
        let mode = self.symbolic(deep);
        (owner.is_some() || mode.is_some()).then_some(Errand::Permissions {
            paths,
            owner,
            mode,
            deep,
        })
    }

    /// The bits as `chmod` takes them: "u+rwX,g-w,u+s".
    fn symbolic(&self, deep: bool) -> Option<String> {
        let mut parts = Vec::new();
        for (who, shift, special, letter) in [
            ('u', 6, 0o4000, 's'),
            ('g', 3, 0o2000, 's'),
            ('o', 0, 0o1000, 't'),
        ] {
            for (sign, bits) in [('+', self.set), ('-', self.clear)] {
                let run = if deep { 'X' } else { 'x' };
                let ordinary = [(4, 'r'), (2, 'w'), (1, run)];
                let ordinary = ordinary
                    .into_iter()
                    .filter(|(bit, _)| (bits >> shift) & bit != 0);
                let mut letters: String = ordinary.map(|(_, letter)| letter).collect();
                if bits & special != 0 {
                    letters.push(letter);
                }
                if !letters.is_empty() {
                    parts.push(format!("{who}{sign}{letters}"));
                }
            }
        }
        (!parts.is_empty()).then(|| parts.join(","))
    }
}

/// Those a file can be given to: the administrator and the people who log in, by name.
pub fn owners() -> Vec<(u32, String)> {
    let mut people: Vec<_> = people::users()
        .iter()
        .filter(|(number, _)| *number == 0 || (1000..60_000).contains(number))
        .cloned()
        .collect();
    people.sort_by(|a, b| a.1.cmp(&b.1));
    people
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bits_are_turned_on_and_off_but_documents_stay_documents() {
        let change = Change {
            set: 0o4111,
            clear: 0o022,
            ..Change::default()
        };
        assert_eq!(change.mode(0o664, false), 0o4755);
        assert_eq!(change.mode(0o664, true), 0o4644);
        assert_eq!(change.mode(0o700, true), 0o4711);
        let said = |deep| change.symbolic(deep).unwrap();
        assert_eq!(said(false), "u+xs,g+x,g-w,o+x,o-w");
        assert_eq!(said(true), "u+Xs,g+X,g-w,o+X,o-w");
        assert_eq!(Change::default().symbolic(true), None);
    }

    #[cfg(unix)]
    #[test]
    fn an_owner_is_given_by_name() {
        let owner = Change {
            set: 0o100,
            owner: Some(0),
            ..Change::default()
        };
        let Some(Errand::Permissions { owner, mode, .. }) =
            owner.as_administrator(vec!["/x".into()], true)
        else {
            panic!()
        };
        assert_eq!(
            (owner.unwrap(), mode.unwrap()),
            ("root".into(), "u+X".into())
        );
    }
}
