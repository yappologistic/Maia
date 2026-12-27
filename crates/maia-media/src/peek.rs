//! A look into a folder: while the pointer rests on it, its first pictures come out above it
//! like a hand of cards, and go back when it moves on.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::names::{extension_at, natural};
use maia_base::work::{Pool, lock};

use crate::calendar::Shot;
use crate::picture;

/// How long the pointer rests before the cards come out.
const REST: Duration = Duration::from_millis(450);
/// How long they take to come out, and to go back.
const OPENS: Duration = Duration::from_millis(120);
const CLOSES: Duration = Duration::from_millis(80);
/// Cards in a hand.
const CARDS: usize = 3;
/// What is looked at in a folder: a huge one is not read through for this.
const LOOKED_AT: usize = 600;
/// Folders remembered. After that they are read again.
const MOST_KNOWN: usize = 256;

/// The cards that are out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hand {
    /// The folder they are in.
    pub folder: Arc<Path>,
    /// Its first pictures by name, one to three.
    pub pictures: Arc<[Shot]>,
}

/// Looks into the folder that the pointer rests on.
#[derive(Debug)]
pub struct Peek {
    shared: Arc<Shared>,
    pool: Pool,
    /// The folder under the pointer, and since when.
    at: Option<(Arc<Path>, Instant)>,
    /// What is out. It stays while it goes back.
    hand: Option<Hand>,
    /// How far, from 0 to 1, when it was last asked, and when that was.
    open: f32,
    last: Option<Instant>,
}

#[derive(Debug)]
struct Shared {
    wake: Wake,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    known: HashMap<Arc<Path>, Arc<[Shot]>>,
    asked: Option<Arc<Path>>,
    /// Counts what was forgotten: a folder read before that is not remembered after it.
    forgotten: u64,
}

impl Peek {
    /// `wake` is called when a folder was read.
    pub fn new(wake: Wake) -> Self {
        Self {
            shared: Arc::new(Shared {
                wake,
                state: Mutex::default(),
            }),
            // Two: one folder can be on a disk that does not answer.
            pool: Pool::new("peek", 2),
            at: None,
            hand: None,
            open: 0.0,
            last: None,
        }
    }

    /// Forgets what is in `folder`: something in it changed.
    pub fn forget(&self, folder: &Path) {
        let mut state = lock(&self.shared.state);
        state.known.remove(folder);
        state.asked = None;
        state.forgotten += 1;
    }

    /// To be called for every frame with the folder under the pointer. There is none while a
    /// button is held. Gives the cards that are out and how far, from 0 to 1; `animated` is
    /// false when they shall come and go at once.
    pub fn frame(
        &mut self,
        folder: Option<&Path>,
        now: Instant,
        animated: bool,
    ) -> Option<(&Hand, f32)> {
        let same = self.at.as_ref().map(|(folder, _)| &**folder) == folder;
        if !same {
            self.at = folder.map(|folder| (folder.into(), now));
        }
        let rested = self.at.clone().and_then(|(folder, since)| {
            let pictures = self.pictures(&folder)?;
            let out = now.saturating_duration_since(since) >= REST && !pictures.is_empty();
            out.then_some(Hand { folder, pictures })
        });
        let wanted = rested.is_some();
        // The wait before they begin is not a part of their way, and after a pause of the
        // interface they do not jump.
        let last = self.last.replace(now).filter(|_| self.hand.is_some());
        self.hand = rested.or(self.hand.take());
        let passed = last.map_or(0.0, |last| {
            let passed = now.saturating_duration_since(last);
            passed.min(Duration::from_millis(50)).as_secs_f32()
        });
        self.open = match (wanted, animated) {
            (true, true) => (self.open + passed / OPENS.as_secs_f32()).min(1.0),
            (false, true) => (self.open - passed / CLOSES.as_secs_f32()).max(0.0),
            (wanted, false) => f32::from(u8::from(wanted)),
        };
        if !wanted && self.open <= 0.0 {
            self.hand = None;
        }
        self.hand.as_ref().map(|hand| (hand, self.open))
    }

    /// After what time `frame` has something new to say: zero while the cards move. None when
    /// nothing is going on.
    pub fn next_in(&self, now: Instant) -> Option<Duration> {
        let resting = self.at.as_ref().map(|(_, since)| *since + REST);
        let left = resting.map(|end| end.saturating_duration_since(now));
        match (&self.hand, left) {
            (Some(_), Some(left)) if left.is_zero() && self.open >= 1.0 => None,
            (Some(_), _) => Some(Duration::ZERO),
            // Rested, with nothing out: the folder has no pictures, or is still read.
            (None, left) => left.filter(|left| !left.is_zero()),
        }
    }

    /// The first pictures in `folder`, None while it is read.
    fn pictures(&self, folder: &Arc<Path>) -> Option<Arc<[Shot]>> {
        let mut state = lock(&self.shared.state);
        if let Some(pictures) = state.known.get(folder) {
            return Some(Arc::clone(pictures));
        }
        if state.asked.as_ref() != Some(folder) {
            state.asked = Some(Arc::clone(folder));
            let forgotten = state.forgotten;
            let (shared, folder) = (Arc::clone(&self.shared), Arc::clone(folder));
            // Folders that the pointer only passed over are not read.
            self.pool.clear();
            self.pool.run(move || {
                let pictures = first_pictures(&folder);
                let mut state = lock(&shared.state);
                if state.forgotten != forgotten {
                    return;
                }
                if state.known.len() >= MOST_KNOWN {
                    state.known.clear();
                }
                state.known.insert(folder, pictures.into());
                drop(state);
                shared.wake.wake();
            });
        }
        None
    }
}

/// The first pictures by name among the first files that a folder gives.
fn first_pictures(folder: &Path) -> Vec<Shot> {
    let Ok(entries) = fs::read_dir(folder) else {
        return vec![];
    };
    let mut found = vec![];
    for entry in entries.flatten().take(LOOKED_AT) {
        let name = entry.file_name();
        let bytes = name.as_encoded_bytes();
        let end = bytes.get(extension_at(bytes)..).map(str::from_utf8);
        let picture = end.is_some_and(|end| end.is_ok_and(picture::is_picture));
        if picture && !bytes.starts_with(b".") && entry.file_type().is_ok_and(|kind| kind.is_file())
        {
            found.push(name);
        }
    }
    found.sort_by(|a, b| natural(a.as_encoded_bytes(), b.as_encoded_bytes()));
    let shot = |name| {
        let path = folder.join(name);
        let modified = fs::metadata(&path).and_then(|facts| facts.modified()).ok();
        Shot {
            path: path.into(),
            modified,
        }
    };
    found.into_iter().take(CARDS).map(shot).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Folder, wait};

    fn names(hand: &Hand) -> Vec<&str> {
        let name = |shot: &Shot| shot.path.file_name().unwrap().to_str().unwrap().to_owned();
        let names = hand.pictures.iter().map(name);
        names.map(|name| &*name.leak()).collect()
    }

    fn pictures() -> Folder {
        let folder = Folder::new();
        let files = [
            "img10.png",
            "img2.PNG",
            "img1.png",
            "notes.txt",
            ".a.png",
            "img3.jpg",
        ];
        for file in files {
            folder.file(&format!("in/{file}"), "x");
        }
        folder.file("in/0.png/inside", "x");
        folder.file("empty/notes.txt", "x");
        folder
    }

    #[test]
    fn a_folder_shows_its_first_pictures_once_the_pointer_rests() {
        let folder = pictures();
        let mut peek = Peek::new(Wake::none());
        let (inside, begun) = (folder.join("in"), Instant::now());
        wait(|| {
            assert!(peek.frame(Some(&inside), begun, true).is_none());
            (!lock(&peek.shared.state).known.is_empty()).then_some(())
        });
        assert_eq!(peek.next_in(begun), Some(REST));
        let mut now = begun + REST;
        peek.frame(Some(&inside), now, true);
        now += Duration::from_millis(50);
        let (hand, open) = peek.frame(Some(&inside), now, true).unwrap();
        assert_eq!(names(hand), ["img1.png", "img2.PNG", "img3.jpg"]);
        assert!(open > 0.2 && open < 0.5, "{open}");
        assert_eq!(peek.next_in(now), Some(Duration::ZERO));
        for _ in 0..5 {
            now += Duration::from_millis(50);
            peek.frame(Some(&inside), now, true);
        }
        assert_eq!(peek.frame(Some(&inside), now, true).unwrap().1, 1.0);
        assert_eq!(peek.next_in(now), None, "nothing moves");
        // Another folder: these go back first.
        let empty = folder.join("empty");
        now += Duration::from_millis(50);
        let (hand, open) = peek.frame(Some(&empty), now, true).unwrap();
        assert!(*hand.folder == *inside && open < 1.0);
        for _ in 0..3 {
            now += Duration::from_millis(50);
            peek.frame(Some(&empty), now, true);
        }
        assert!(peek.frame(Some(&empty), now, true).is_none());
    }

    #[test]
    fn a_folder_without_pictures_shows_none() {
        let folder = pictures();
        let mut peek = Peek::new(Wake::none());
        for name in ["empty", "missing"] {
            let (path, begun) = (folder.join(name), Instant::now());
            peek.frame(Some(&path), begun, false);
            wait(|| {
                lock(&peek.shared.state)
                    .known
                    .contains_key(&*path)
                    .then_some(())
            });
            assert!(
                peek.frame(Some(&path), begun + REST, false).is_none(),
                "{name}"
            );
            assert_eq!(peek.next_in(begun + REST), None);
        }
    }

    #[test]
    fn a_changed_folder_is_read_again() {
        let folder = pictures();
        let mut peek = Peek::new(Wake::none());
        let (inside, begun) = (folder.join("in"), Instant::now());
        let later = begun + REST;
        peek.frame(Some(&inside), begun, false);
        wait(|| peek.frame(Some(&inside), later, false).map(|_| ()));
        folder.file("in/img0.png", "x");
        assert_eq!(
            names(peek.frame(Some(&inside), later, false).unwrap().0)[0],
            "img1.png"
        );
        peek.forget(&inside);
        wait(|| {
            let (hand, _) = peek.frame(Some(&inside), later, false)?;
            (names(hand)[0] == "img0.png").then_some(())
        });
        assert!(
            peek.frame(None, later, false).is_none(),
            "at once without animations"
        );
    }
}
