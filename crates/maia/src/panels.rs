//! The panels of the window: how they share it, and which has the keyboard.

use maia_config::session::Node;

use crate::panel::Panel;

/// A panel's own number in the window.
pub type Id = u64;

/// How panels lie.
#[derive(Clone, Debug, PartialEq)]
pub enum Tree {
    /// One panel.
    Leaf(Id),
    /// Two parts.
    Split(Box<Split>),
}

/// Two parts of the window with a line between them.
#[derive(Clone, Debug, PartialEq)]
pub struct Split {
    /// One above the other instead of beside each other.
    pub stacked: bool,
    /// The share of the first.
    pub ratio: f32,
    /// The left or upper one.
    pub first: Tree,
    /// The other.
    pub second: Tree,
}

/// A side of a panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// Its left.
    Left,
    /// Its right.
    Right,
    /// Above it.
    Top,
    /// Below it.
    Bottom,
}

/// The least share of a split a part can be drawn down to.
const LEAST: f32 = 0.15;

impl Tree {
    /// The panels in the order they are read.
    pub fn leaves(&self) -> Vec<Id> {
        match self {
            Self::Leaf(id) => vec![*id],
            Self::Split(split) => {
                let mut leaves = split.first.leaves();
                leaves.extend(split.second.leaves());
                leaves
            }
        }
    }

    /// Puts the panel `new` at the `edge` of the panel `beside`. False when that is not there.
    pub fn split(&mut self, beside: Id, new: Id, edge: Edge) -> bool {
        match self {
            Self::Leaf(id) if *id == beside => {
                let (old, new) = (Self::Leaf(beside), Self::Leaf(new));
                let (first, second) = match edge {
                    Edge::Left | Edge::Top => (new, old),
                    Edge::Right | Edge::Bottom => (old, new),
                };
                let stacked = matches!(edge, Edge::Top | Edge::Bottom);
                *self = Self::Split(Box::new(Split {
                    stacked,
                    ratio: 0.5,
                    first,
                    second,
                }));
                true
            }
            Self::Leaf(_) => false,
            Self::Split(split) => {
                split.first.split(beside, new, edge) || split.second.split(beside, new, edge)
            }
        }
    }

    /// Takes the panel `id` out, whose room goes to what was beside it. False when it is the only
    /// one, or not there.
    pub fn remove(&mut self, id: Id) -> bool {
        let Self::Split(split) = self else {
            return false;
        };
        if split.first == Self::Leaf(id) {
            *self = split.second.clone();
            return true;
        }
        if split.second == Self::Leaf(id) {
            *self = split.first.clone();
            return true;
        }
        split.first.remove(id) || split.second.remove(id)
    }

    /// The split reached by going to the second part for every true in `way`, else to the first.
    pub fn at(&mut self, way: &[bool]) -> Option<&mut Split> {
        let Self::Split(split) = self else {
            return None;
        };
        match way {
            [] => Some(split),
            [second, rest @ ..] => {
                if *second {
                    split.second.at(rest)
                } else {
                    split.first.at(rest)
                }
            }
        }
    }

    /// As it is written down, with places among `ids` in place of numbers.
    pub fn saved(&self, ids: &[Id]) -> Option<Node> {
        Some(match self {
            Self::Leaf(id) => Node::Leaf(ids.iter().position(|known| known == id)?),
            Self::Split(split) => Node::Split {
                vertical: !split.stacked,
                ratio: split.ratio,
                a: Box::new(split.first.saved(ids)?),
                b: Box::new(split.second.saved(ids)?),
            },
        })
    }

    /// What was written down, with the numbers `ids` in place of places.
    pub fn read(node: &Node, ids: &[Id]) -> Option<Self> {
        Some(match node {
            Node::Leaf(at) => Self::Leaf(*ids.get(*at)?),
            Node::Split {
                vertical,
                ratio,
                a,
                b,
            } => Self::Split(Box::new(Split {
                stacked: !vertical,
                ratio: ratio.clamp(LEAST, 1.0 - LEAST),
                first: Self::read(a, ids)?,
                second: Self::read(b, ids)?,
            })),
        })
    }
}

impl Split {
    /// Gives the first part `share` of the room, or as near to it as leaves both of use.
    pub fn set_ratio(&mut self, share: f32) {
        if share.is_finite() {
            self.ratio = share.clamp(LEAST, 1.0 - LEAST);
        }
    }
}

/// All panels. There is always at least one, and one of them has the keyboard.
pub struct Panels {
    /// How they lie.
    pub tree: Tree,
    list: Vec<Panel>,
    active: Id,
    /// The one that had the keyboard before.
    before: Id,
}

impl Panels {
    /// A window with one panel.
    pub fn new(first: Panel) -> Self {
        let id = first.id;
        Self {
            tree: Tree::Leaf(id),
            list: vec![first],
            active: id,
            before: id,
        }
    }

    /// Panels that lie as `tree` says. `None` when that speaks of others than `list`.
    pub fn laid(tree: Tree, list: Vec<Panel>, active: Id) -> Option<Self> {
        let mut leaves = tree.leaves();
        let mut ids: Vec<Id> = list.iter().map(|panel| panel.id).collect();
        leaves.sort_unstable();
        ids.sort_unstable();
        ids.dedup();
        (leaves == ids && ids.contains(&active)).then_some(Self {
            tree,
            list,
            active,
            before: active,
        })
    }

    /// The panel with this number.
    pub fn get(&self, id: Id) -> Option<&Panel> {
        self.list.iter().find(|panel| panel.id == id)
    }

    /// The panel with this number, to change it.
    pub fn get_mut(&mut self, id: Id) -> Option<&mut Panel> {
        self.list.iter_mut().find(|panel| panel.id == id)
    }

    /// All of them.
    pub fn iter(&self) -> impl Iterator<Item = &Panel> {
        self.list.iter()
    }

    /// All of them, to change them.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Panel> {
        self.list.iter_mut()
    }

    /// How many there are.
    pub fn count(&self) -> usize {
        self.list.len()
    }

    /// The number of the one with the keyboard.
    pub fn active(&self) -> Id {
        self.active
    }

    /// The one with the keyboard.
    #[expect(clippy::expect_used, reason = "the last panel is never taken away")]
    pub fn now(&self) -> &Panel {
        self.get(self.active)
            .or(self.list.first())
            .expect("a window has a panel")
    }

    /// The one with the keyboard, to change it.
    #[expect(clippy::expect_used, reason = "the last panel is never taken away")]
    pub fn now_mut(&mut self) -> &mut Panel {
        let at = self
            .list
            .iter()
            .position(|panel| panel.id == self.active)
            .unwrap_or(0);
        self.list.get_mut(at).expect("a window has a panel")
    }

    /// Gives the keyboard to the panel `id`.
    pub fn focus(&mut self, id: Id) {
        if id != self.active && self.get(id).is_some() {
            self.before = self.active;
            self.active = id;
        }
    }

    /// The panel something is copied or moved to: the one used before, or else the next.
    pub fn other(&self) -> Option<Id> {
        let leaves = self.tree.leaves();
        Some(self.before)
            .filter(|id| *id != self.active && leaves.contains(id))
            .or_else(|| self.beside(1).filter(|id| *id != self.active))
    }

    /// The panel `by` places on from the one with the keyboard, round the end.
    pub fn beside(&self, by: isize) -> Option<Id> {
        let leaves = self.tree.leaves();
        let now = leaves.iter().position(|id| *id == self.active)?;
        let count = leaves.len().cast_signed();
        leaves
            .get((now.cast_signed() + by).rem_euclid(count).cast_unsigned())
            .copied()
    }

    /// Puts `panel` at the `edge` of the panel `beside` and gives it the keyboard.
    pub fn split(&mut self, beside: Id, panel: Panel, edge: Edge) -> bool {
        let id = panel.id;
        if self.get(id).is_some() || !self.tree.split(beside, id, edge) {
            return false;
        }
        self.list.push(panel);
        self.focus(id);
        true
    }

    /// Whether the panel `id` is the first from the left and from the top.
    pub fn is_first(&self, id: Id) -> bool {
        self.tree.leaves().first() == Some(&id)
    }

    /// Closes the panel `id`, unless it is the only one.
    pub fn close(&mut self, id: Id) -> Option<Panel> {
        let leaves = self.tree.leaves();
        let at = leaves.iter().position(|leaf| *leaf == id)?;
        if !self.tree.remove(id) {
            return None;
        }
        if self.active == id {
            let next = if self.before != id && self.get(self.before).is_some() {
                self.before
            } else {
                *leaves
                    .get(at + 1)
                    .or_else(|| leaves.get(at.checked_sub(1)?))?
            };
            self.active = next;
        }
        if self.before == id {
            self.before = self.active;
        }
        let at = self.list.iter().position(|panel| panel.id == id)?;
        Some(self.list.remove(at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three() -> Tree {
        let mut tree = Tree::Leaf(1);
        assert!(tree.split(1, 2, Edge::Right));
        assert!(tree.split(2, 3, Edge::Top));
        tree
    }

    fn panels() -> Panels {
        Panels::laid(three(), [1, 2, 3].map(Panel::empty).into(), 1).unwrap()
    }

    #[test]
    fn a_panel_is_put_at_the_side_that_was_asked_for() {
        assert_eq!(three().leaves(), [1, 3, 2]);
        let mut tree = three();
        assert!(!tree.split(9, 4, Edge::Left));
        assert!(tree.at(&[]).is_some_and(|split| !split.stacked));
        assert!(tree.at(&[true]).is_some_and(|split| split.stacked));
        assert!(tree.at(&[false]).is_none());
        assert!(tree.at(&[true, true]).is_none());
    }

    #[test]
    fn the_room_of_a_closed_panel_goes_to_its_neighbour() {
        let mut tree = three();
        assert!(tree.remove(2));
        assert_eq!(tree.leaves(), [1, 3]);
        assert!(!tree.remove(2));
        assert!(tree.remove(1));
        assert_eq!(tree, Tree::Leaf(3));
        assert!(!tree.remove(3), "a window keeps its last panel");
    }

    #[test]
    fn a_layout_comes_back_as_it_was_written() {
        let mut tree = three();
        tree.at(&[]).unwrap().set_ratio(0.7);
        let saved = tree.saved(&[1, 2, 3]).unwrap();
        // As versions before this one read it: beside each other, with a line that stands.
        assert!(matches!(saved, Node::Split { vertical: true, .. }));
        let read = Tree::read(&saved, &[7, 8, 9]).unwrap();
        assert_eq!(read.leaves(), [7, 9, 8]);
        assert_eq!(read.saved(&[7, 8, 9]), Some(saved.clone()));
        assert_eq!(Tree::read(&saved, &[7, 8]), None);
        assert_eq!(tree.saved(&[1, 2]), None);
    }

    #[test]
    fn the_line_between_stays_where_both_parts_can_be_used() {
        let mut tree = three();
        let split = tree.at(&[]).unwrap();
        split.set_ratio(0.0);
        assert_eq!(split.ratio, LEAST);
        split.set_ratio(f32::NAN);
        assert_eq!(split.ratio, LEAST);
        split.set_ratio(3.0);
        assert_eq!(split.ratio, 1.0 - LEAST);
    }

    #[test]
    fn the_keyboard_goes_back_to_where_it_was() {
        let mut panels = panels();
        panels.focus(3);
        assert_eq!(panels.other(), Some(1));
        panels.focus(2);
        assert!(panels.close(2).is_some());
        assert_eq!((panels.active(), panels.other()), (3, Some(1)));
        panels.close(1);
        assert_eq!(
            (panels.active(), panels.other(), panels.beside(1)),
            (3, None, Some(3))
        );
        assert!(panels.close(3).is_none());
        panels.focus(99);
        assert_eq!(panels.now().id, 3);
    }

    #[test]
    fn a_layout_that_does_not_add_up_is_refused() {
        let list = || [1, 2].map(Panel::empty).into();
        assert!(Panels::laid(three(), list(), 1).is_none());
        let two = Tree::read(&three().saved(&[1, 2, 3]).unwrap(), &[1, 2, 1]).unwrap();
        assert!(Panels::laid(two, list(), 1).is_none());
        let mut tree = Tree::Leaf(1);
        tree.split(1, 2, Edge::Bottom);
        assert!(Panels::laid(tree.clone(), list(), 5).is_none());
        assert!(Panels::laid(tree, list(), 2).is_some());
    }
}
