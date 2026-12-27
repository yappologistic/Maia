//! A tree while it is read: values may still be added anywhere, as TOML does when it comes back
//! to a table.

use std::collections::HashMap;
use std::ops::Range;

use super::{Kind, MOST_VALUES, Name, Node, Tree};

/// Stands for "no value".
const NONE: u32 = u32::MAX;
/// What everything else is in.
pub(super) const ROOT: u32 = 0;

#[derive(Default)]
pub(super) struct Builder {
    /// Every key and value, one after the other.
    pub(super) text: String,
    items: Vec<Item>,
    /// The values that were added by [`Builder::find_or_add`], by map and key.
    known: HashMap<(u32, Box<str>), u32>,
    /// Something was left out for want of room.
    pub(super) is_cut: bool,
}

/// How far reading had come.
pub(super) struct Mark {
    text: usize,
    items: usize,
    last: Option<u32>,
}

struct Item {
    name: Name,
    kind: Kind,
    value: Range<u32>,
    first: u32,
    last: u32,
    next: u32,
    children: u32,
}

impl Builder {
    pub(super) fn new(root: Kind) -> Self {
        let mut builder = Self::default();
        builder.push(Name::Whole, root, 0..0);
        builder
    }

    /// Whether there is no room for another value. Reading ends then, and the tree says so.
    pub(super) fn is_full(&mut self) -> bool {
        self.is_cut |= self.items.len() > MOST_VALUES;
        self.is_cut
    }

    pub(super) fn kind(&self, item: u32) -> Option<Kind> {
        self.items.get(item as usize).map(|item| item.kind)
    }

    pub(super) fn value(&self, item: u32) -> Option<(Kind, Range<u32>)> {
        let item = self.items.get(item as usize)?;
        Some((item.kind, item.value.clone()))
    }

    /// The value in a list that has no other.
    pub(super) fn only_child(&self, list: u32) -> Option<u32> {
        let list = self.items.get(list as usize)?;
        (list.children == 1).then_some(list.first)
    }

    /// The last value of a list.
    pub(super) fn last_of(&self, list: u32) -> Option<u32> {
        let last = self.items.get(list as usize)?.last;
        (last != NONE).then_some(last)
    }

    /// Keeps `text` and says where.
    pub(super) fn keep(&mut self, text: &str) -> Range<u32> {
        let start = self.text.len();
        self.text.push_str(text);
        self.since(start)
    }

    /// The text kept since there were `start` bytes of it.
    pub(super) fn since(&self, start: usize) -> Range<u32> {
        // What is read is a few megabytes at most, and so is what is kept of it.
        start as u32..self.text.len() as u32
    }

    /// Adds a value to a map under `key`, or without one to the end of a list.
    pub(super) fn add(
        &mut self,
        parent: u32,
        key: Option<Range<u32>>,
        kind: Kind,
        value: Range<u32>,
    ) -> u32 {
        let index = self
            .items
            .get(parent as usize)
            .map_or(0, |list| list.children);
        let new = self.push(key.map_or(Name::Item(index), Name::Key), kind, value);
        let Some(holder) = self.items.get_mut(parent as usize) else {
            return new;
        };
        let last = std::mem::replace(&mut holder.last, new);
        holder.children += 1;
        if last == NONE {
            holder.first = new;
        } else if let Some(last) = self.items.get_mut(last as usize) {
            last.next = new;
        }
        new
    }

    fn push(&mut self, name: Name, kind: Kind, value: Range<u32>) -> u32 {
        let new = self.items.len() as u32;
        self.items.push(Item {
            name,
            kind,
            value,
            first: NONE,
            last: NONE,
            next: NONE,
            children: 0,
        });
        new
    }

    /// The value of a map under `key`, and whether it was there already. If not it is added.
    pub(super) fn find_or_add(&mut self, map: u32, key: &str, kind: Kind) -> (u32, bool) {
        let place = (map, Box::from(key));
        if let Some(&item) = self.known.get(&place) {
            return (item, true);
        }
        let name = self.keep(key);
        let item = self.add(map, Some(name), kind, 0..0);
        self.known.insert(place, item);
        (item, false)
    }

    /// Gives an item its value once that was read.
    pub(super) fn set(&mut self, item: u32, kind: Kind, value: Range<u32>) {
        if let Some(item) = self.items.get_mut(item as usize) {
            item.kind = kind;
            item.value = value;
        }
    }

    /// Adds a copy of `item` and everything in it, as far as there is room.
    pub(super) fn copy(&mut self, item: u32, parent: u32, key: Option<Range<u32>>) {
        let mut waiting = vec![(item, parent, key)];
        while let Some((from, parent, key)) = waiting.pop() {
            if self.is_full() {
                return;
            }
            let Some(Item {
                kind, value, first, ..
            }) = self.items.get(from as usize)
            else {
                continue;
            };
            let (kind, value, mut child) = (*kind, value.clone(), *first);
            let copy = self.add(parent, key, kind, value);
            let start = waiting.len();
            while let Some(item) = self.items.get(child as usize) {
                let key = match &item.name {
                    Name::Key(key) => Some(key.clone()),
                    Name::Item(_) | Name::Whole => None,
                };
                waiting.push((child, copy, key));
                child = item.next;
            }
            // The first is to be taken first.
            if let Some(children) = waiting.get_mut(start..) {
                children.reverse();
            }
        }
    }

    /// How far reading has come, for what is to be added to `list`.
    pub(super) fn mark(&self, list: u32) -> Mark {
        Mark {
            text: self.text.len(),
            items: self.items.len(),
            last: self.last_of(list),
        }
    }

    /// Takes the one value back that was added to `list` since the mark, with all it has.
    pub(super) fn take_back(&mut self, list: u32, mark: &Mark) {
        if self.items.len() == mark.items {
            return;
        }
        self.items.truncate(mark.items);
        self.text.truncate(mark.text);
        if let Some(last) = mark.last.and_then(|last| self.items.get_mut(last as usize)) {
            last.next = NONE;
        }
        if let Some(list) = self.items.get_mut(list as usize) {
            list.last = mark.last.unwrap_or(NONE);
            list.children = list.children.saturating_sub(1);
            if mark.last.is_none() {
                list.first = NONE;
            }
        }
    }

    /// The finished tree of `root`, in the order it was written. A map or list around everything
    /// is not a value of its own: what is in it stands at the top.
    pub(super) fn finish(mut self, root: u32) -> Tree {
        let mut next = root;
        if let Some(whole) = self.items.get_mut(root as usize) {
            whole.name = Name::Whole;
            whole.next = NONE;
            if whole.kind.holds() {
                next = whole.first;
            }
        }
        let mut nodes = Vec::<Node>::with_capacity(self.items.len());
        // The containers around the next value: where each is, and what comes after it.
        let mut around: Vec<(u32, u32)> = Vec::new();
        loop {
            let Some(item) = self.items.get(next as usize) else {
                let Some((container, after)) = around.pop() else {
                    break;
                };
                let end = nodes.len() as u32;
                if let Some(container) = nodes.get_mut(container as usize) {
                    container.end = end;
                }
                next = after;
                continue;
            };
            let at = nodes.len() as u32;
            nodes.push(Node {
                name: item.name.clone(),
                kind: item.kind,
                value: item.value.clone(),
                depth: around.len() as u16,
                parent: around.last().map(|(container, _)| *container),
                end: at + 1,
                children: item.children,
            });
            if item.first == NONE {
                next = item.next;
            } else {
                around.push((at, item.next));
                next = item.first;
            }
        }
        Tree::new(self.text, nodes, self.is_cut)
    }
}
