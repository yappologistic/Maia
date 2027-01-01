//! Which items are chosen, and where the keyboard is among them.

use std::cell::RefCell;
use std::ops::Range;

use maia_fs::marks::Marks;
use maia_fs::view::View;

use super::added::Last;

/// The items chosen in a list, by their numbers in its listing.
#[derive(Clone, Debug, Default)]
pub struct Choice {
    /// The ones that are chosen. To be changed only by what is here, which counts it.
    pub marks: Marks,
    /// Where the keyboard is.
    pub cursor: Option<u32>,
    /// Where a run that Shift extends begins.
    anchor: Option<u32>,
    /// Where the keyboard was when everything was let go. Nothing there is chosen or marked, but
    /// the keys go on from it.
    left: Option<u32>,
    /// Whether the keys begin at the first item, as in a folder that was just opened.
    at_first: bool,
    /// Whether the keys brought the keyboard to where it is and left the choice alone.
    is_apart: bool,
    /// How often the person chose or let go of something, whatever is chosen by now. It never
    /// goes back: with a number that was there before, something could be chosen again that the
    /// person let go of, and the next command would be about it.
    acts: u64,
    /// The sum of them.
    pub(super) added: Last,
    /// The chosen ones in the order they are listed, for as long as [`Self::held`] runs.
    held: RefCell<Option<Vec<u32>>>,
}

#[cfg(test)]
thread_local! {
    /// How often the chosen items were looked for and put in order.
    static LOOKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How far a key moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// So many places on, or back.
    By(isize),
    /// To the first.
    First,
    /// To the last.
    Last,
}

/// What a move does besides moving.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reach {
    /// Only the item it ends at is chosen.
    #[default]
    One,
    /// Everything between where the run began and there.
    Run,
    /// The choice stays as it is.
    Keep,
}

impl Choice {
    /// How often the chosen items were looked for and put in order so far.
    #[cfg(test)]
    pub fn looks() -> usize {
        LOOKS.get()
    }

    /// Whether `id` has to be marked as the one the keyboard is at. What is chosen alone says it
    /// by itself.
    pub fn shows_cursor(&self, view: &View, id: u32) -> bool {
        match self.cursor {
            Some(at) => at == id && !(self.marks.len() == 1 && self.marks.has(id)),
            None => self.first(view) == Some(id),
        }
    }

    /// Whether the keyboard went to `id` without choosing anything, so that what is chosen does not
    /// say where it is.
    pub fn is_apart_at(&self, id: u32) -> bool {
        self.is_apart && self.cursor == Some(id)
    }

    /// The keyboard is at `id`, one of those that are chosen.
    pub fn is_now_at(&mut self, id: u32) {
        self.cursor = Some(id);
        self.is_apart = false;
    }

    /// The keyboard begins at the first item when `on`. That one is not chosen: only what opens
    /// it takes it for the one that is meant.
    pub fn start_at_first(&mut self, on: bool) {
        self.at_first = on;
        self.left = self.left.filter(|_| !on);
    }

    /// The first item, while the keyboard is there and nobody has chosen anything.
    pub fn first(&self, view: &View) -> Option<u32> {
        let is_new = self.cursor.or(self.left).is_none() && self.marks.is_empty();
        let is_at = self.at_first && is_new;
        view.items.first().copied().filter(|_| is_at)
    }

    /// Where the keys go on from: where the keyboard is, or was when everything was let go.
    pub fn from(&self) -> Option<u32> {
        self.cursor.or(self.left)
    }

    /// The keys go on from `id` while the keyboard is nowhere.
    pub fn go_on_from(&mut self, id: Option<u32>) {
        self.left = id;
    }

    /// Goes on to what stays when `gone` is taken away: the next item, or the last one before.
    pub fn pass_over(&mut self, view: &View, gone: &[u32]) -> bool {
        let places = || gone.iter().filter_map(|id| view.place(*id));
        let (Some(from), Some(to)) = (places().min(), places().max()) else {
            return false;
        };
        let mut after = view.items.get(to + 1..).into_iter().flatten();
        let next = after.next().or_else(|| {
            let before = view.items.get(..from)?;
            before.last()
        });
        next.copied().map(|id| self.only(id)).is_some()
    }

    /// Nothing is chosen, and the keyboard is nowhere until a key brings it back.
    pub fn clear(&mut self) {
        *self = Self {
            left: self.from(),
            acts: self.acts + 1,
            ..Self::default()
        };
    }

    /// Nothing is chosen in another folder, and the keyboard was nowhere in it.
    pub fn leave(&mut self) {
        *self = Self {
            acts: self.acts + 1,
            ..Self::default()
        };
    }

    /// The person has `marks` chosen, and nothing else.
    pub fn choose(&mut self, marks: Marks) {
        self.acts += 1;
        self.marks = marks;
    }

    /// Another number each time after the person chose or let go of something, also when the same
    /// is chosen in the end, or went on to something else with the keyboard alone.
    pub fn acts(&self) -> u64 {
        self.acts
    }

    /// Chooses `id` alone.
    pub fn only(&mut self, id: u32) {
        self.acts += 1;
        self.marks.clear();
        self.marks.add(id);
        self.is_now_at(id);
        self.anchor = Some(id);
    }

    /// Chooses `id` too, or no longer.
    pub fn toggle(&mut self, id: u32) {
        self.acts += 1;
        let on = !self.marks.has(id);
        self.marks.set(id, on);
        self.is_now_at(id);
        self.anchor = Some(id);
    }

    /// Chooses everything from where the run began to `id`; what was chosen before stays when
    /// `keep`.
    pub fn run_to(&mut self, view: &View, id: u32, keep: bool) {
        let from = self.anchor.or(self.from()).and_then(|id| view.place(id));
        let (Some(to), from) = (view.place(id), from.unwrap_or(0)) else {
            return;
        };
        if !keep {
            self.marks.clear();
        }
        self.add(view, from.min(to)..from.max(to) + 1);
        self.anchor = view.items.get(from).copied();
        self.is_now_at(id);
    }

    /// Chooses the items at `places` too.
    pub fn add(&mut self, view: &View, places: Range<usize>) {
        self.acts += 1;
        for id in view.items.get(places).unwrap_or_default() {
            self.marks.add(*id);
        }
    }

    /// Chooses the items at `places` too, or no longer.
    pub fn set(&mut self, view: &View, places: Range<usize>, on: bool) {
        self.acts += 1;
        for id in view.items.get(places).unwrap_or_default() {
            self.marks.set(*id, on);
        }
    }

    /// Moves the keyboard. True when it is somewhere then.
    pub fn go(&mut self, view: &View, step: Step, reach: Reach) -> bool {
        let Some(last) = view.items.len().checked_sub(1) else {
            return false;
        };
        let now = self.from().and_then(|id| view.place(id));
        let to = match (step, now) {
            (Step::Last, _) => last,
            (Step::By(by), Some(now)) => now.saturating_add_signed(by).min(last),
            // The first key only shows where the keyboard is.
            (Step::By(by), None) if by < 0 => last,
            (Step::First, _) | (Step::By(_), None) => 0,
        };
        let Some(id) = view.items.get(to).copied() else {
            return false;
        };
        match reach {
            Reach::One => self.only(id),
            Reach::Run => self.run_to(view, id, false),
            Reach::Keep => {
                // Where nothing is chosen, the next command is about this one now.
                self.acts += u64::from(self.marks.is_empty());
                self.cursor = Some(id);
                self.anchor = Some(id);
                self.is_apart = true;
            }
        }
        true
    }

    /// Turns the choice round among what is listed.
    pub fn invert(&mut self, view: &View) {
        self.acts += 1;
        let mut marks = Marks::new();
        for id in &view.items {
            if !self.marks.has(*id) {
                marks.add(*id);
            }
        }
        self.marks = marks;
    }

    /// Drops what is no longer listed: nothing may be deleted that cannot be seen.
    pub fn keep_listed(&mut self, view: &View) {
        if self.marks.iter().any(|id| !view.has(id)) {
            // It is there, and the person hid it.
            self.acts += 1;
            let mut marks = Marks::new();
            for id in self.marks.iter().filter(|id| view.has(*id)) {
                marks.add(id);
            }
            self.marks = marks;
        }
        self.cursor = self.cursor.filter(|id| view.has(*id));
        self.anchor = self.anchor.filter(|id| view.has(*id));
        self.left = self.left.filter(|id| view.has(*id));
    }

    /// What `look` says, which asks for the chosen items again and again: they are put in order once
    /// for all of it. Nothing can be chosen or let go of meanwhile, and nothing is kept after it.
    pub fn held<T>(&self, view: &View, look: impl FnOnce() -> T) -> T {
        /// Forgets them, however `look` ends.
        struct Held<'a>(&'a Choice);
        impl Drop for Held<'_> {
            fn drop(&mut self) {
                self.0.held.take();
            }
        }
        let chosen = self.targets(view);
        let _held = Held(self);
        self.held.replace(Some(chosen));
        look()
    }

    /// The items something is done to, in the order they are listed: the ones chosen, or else
    /// the one the keyboard is at.
    pub fn targets(&self, view: &View) -> Vec<u32> {
        self.first_targets(view, usize::MAX).0
    }

    /// The first `most` of them, and how many there are.
    pub fn first_targets(&self, view: &View, most: usize) -> (Vec<u32>, usize) {
        /// Finding the place of one takes as long as going past so many.
        const FEW: usize = 16;
        if let Some(held) = self.held.borrow().as_deref() {
            return (held.iter().take(most).copied().collect(), held.len());
        }
        #[cfg(test)]
        LOOKS.set(LOOKS.get() + 1);
        let count = self.marks.len();
        if count == 0 {
            let at: Vec<u32> = self.cursor.filter(|id| view.has(*id)).into_iter().collect();
            let count = at.len();
            return (at.into_iter().take(most).collect(), count);
        }
        if count > view.items.len() / FEW {
            let chosen = view.items.iter().filter(|id| self.marks.has(**id));
            return (chosen.take(most).copied().collect(), count);
        }
        let mut chosen: Vec<u32> = self.marks.iter().filter(|id| view.has(*id)).collect();
        chosen.sort_by_key(|id| view.place(*id));
        let count = chosen.len();
        chosen.truncate(most);
        (chosen, count)
    }

    /// The items at the places given, chosen again after a listing was read anew.
    pub fn put_back(&mut self, chosen: impl IntoIterator<Item = u32>, cursor: Option<u32>) {
        self.marks.clear();
        for id in chosen {
            self.marks.add(id);
        }
        self.cursor = cursor;
        self.anchor = cursor;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use maia_base::work::Cancel;
    use maia_fs::listing::{About, Builder, Listing};
    use maia_fs::view::{Ask, build};
    use std::path::Path;

    fn view(names: &[&str]) -> View {
        let mut batch = Builder::top();
        for name in names {
            batch.item(name.as_bytes(), &About::made_up(false, 1, None));
        }
        let mut listing = Listing::new(Path::new("/x"));
        listing.push(batch.finish());
        build(&Ask::new(listing), &Cancel::new()).unwrap()
    }

    fn chosen(choice: &Choice) -> Vec<u32> {
        choice.marks.iter().collect()
    }

    #[test]
    fn shift_extends_from_where_the_run_began() {
        // Listed by name: c (2), then the others.
        let view = view(&["b", "d", "a", "c"]);
        assert_eq!(view.items, [2, 0, 3, 1]);
        let mut choice = Choice::default();
        choice.only(0);
        assert!(choice.go(&view, Step::By(2), Reach::Run));
        assert_eq!((chosen(&choice), choice.cursor), (vec![0, 1, 3], Some(1)));
        assert!(choice.go(&view, Step::First, Reach::Run));
        assert_eq!((chosen(&choice), choice.cursor), (vec![0, 2], Some(2)));
        assert_eq!(choice.targets(&view), [2, 0]);
    }

    #[test]
    fn the_first_that_are_meant_are_the_first_listed() {
        let names: Vec<String> = (0..100).rev().map(|n| format!("{n:02}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let view = view(&names);
        let mut choice = Choice::default();
        assert_eq!(choice.first_targets(&view, 2), (vec![], 0));
        choice.cursor = Some(7);
        assert_eq!(choice.first_targets(&view, 2), (vec![7], 1));
        // The names go down as the numbers go up, for a few and for many.
        for count in [3, 50] {
            (0..count).for_each(|id| _ = choice.marks.add(id));
            let first = choice.first_targets(&view, 2);
            assert_eq!(first, (vec![count - 1, count - 2], count as usize));
        }
    }

    #[test]
    fn what_is_held_is_the_same_and_is_forgotten() {
        let view = view(&["a", "b", "c", "d"]);
        let mut choice = Choice::default();
        for id in [3, 0, 2] {
            choice.marks.add(id);
        }
        let asked = |choice: &Choice| {
            let few = [0, 1, 2, 9].map(|most| choice.first_targets(&view, most));
            (few, choice.targets(&view))
        };
        let (plain, before) = (asked(&choice), LOOKS.get());
        assert_eq!(choice.held(&view, || asked(&choice)), plain);
        assert_eq!(LOOKS.get(), before + 1, "once for all of it");
        choice.only(1);
        assert_eq!(choice.targets(&view), [1], "nothing old is left");
    }

    #[test]
    fn keys_stop_at_the_ends() {
        let view = view(&["a", "b", "c"]);
        let mut choice = Choice::default();
        assert!(choice.go(&view, Step::By(1), Reach::One));
        assert_eq!(choice.cursor, Some(0));
        choice.go(&view, Step::By(-5), Reach::One);
        assert_eq!(choice.cursor, Some(0));
        choice.go(&view, Step::By(99), Reach::Keep);
        assert_eq!((chosen(&choice), choice.cursor), (vec![0], Some(2)));
        assert!(!Choice::default().go(&View::default(), Step::Last, Reach::One));
    }

    #[test]
    fn what_goes_away_hands_on_to_the_next() {
        let view = view(&["a", "b", "c", "d"]);
        let after = |gone: &[u32]| {
            let mut choice = Choice::default();
            let went = choice.pass_over(&view, gone);
            went.then(|| (chosen(&choice), choice.cursor))
        };
        assert_eq!(after(&[1]), Some((vec![2], Some(2))));
        assert_eq!(after(&[0, 2]), Some((vec![3], Some(3))));
        assert_eq!(after(&[3, 2]), Some((vec![1], Some(1))));
        assert_eq!((after(&[0, 1, 2, 3]), after(&[9])), (None, None));
    }

    #[test]
    fn the_keyboard_begins_at_the_first_item_and_chooses_nothing() {
        let view = view(&["a", "b"]);
        let mut choice = Choice::default();
        assert!(!choice.shows_cursor(&view, 0));
        choice.start_at_first(true);
        assert!(choice.shows_cursor(&view, 0) && !choice.shows_cursor(&view, 1));
        assert_eq!(choice.first(&view), Some(0));
        assert_eq!(choice.targets(&view), [] as [u32; 0]);
        choice.go(&view, Step::By(1), Reach::One);
        assert_eq!((chosen(&choice), choice.first(&view)), (vec![0], None));
        assert!(!choice.shows_cursor(&view, 0), "it is chosen");
        choice.clear();
        assert!(!choice.shows_cursor(&view, 0));
    }

    #[test]
    fn the_keys_go_on_from_where_everything_was_let_go() {
        let view = view(&["a", "b", "c", "d"]);
        let mut choice = Choice::default();
        choice.only(1);
        choice.clear();
        assert_eq!((choice.targets(&view), choice.cursor), (vec![], None));
        choice.clear();
        choice.go(&view, Step::By(1), Reach::One);
        assert_eq!(chosen(&choice), [2]);
        choice.clear();
        choice.go(&view, Step::By(1), Reach::Run);
        assert_eq!(chosen(&choice), [2, 3]);
    }

    #[test]
    fn what_is_no_longer_listed_is_not_chosen() {
        let all = view(&["a", "b", "c"]);
        let mut choice = Choice::default();
        choice.add(&all, 0..3);
        choice.cursor = Some(2);
        let fewer = view(&["a", "b"]);
        choice.keep_listed(&fewer);
        assert_eq!((chosen(&choice), choice.cursor), (vec![0, 1], None));
        choice.invert(&fewer);
        assert!(choice.marks.is_empty());
        assert_eq!(choice.targets(&fewer), [] as [u32; 0]);
    }
}
