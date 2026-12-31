//! What macOS leaves to one application: opening folders, and showing the files that a program
//! wants shown. Here is the order in which both are taken and given back.
//!
//! What was there before is written down before anything is changed, so a power cut at any moment
//! leaves enough to give it back. Only what still is Maia's is given back: if another application
//! has it by then, the person chose that one.

use std::io;
use std::path::Path;

use maia_base::files::{self, Loaded};
use serde::{Deserialize, Serialize};

/// What the Finder is called in these settings.
pub(crate) const FINDER: &str = "com.apple.finder";

/// The settings of macOS. All applications are named by their identifiers.
pub(crate) trait Settings {
    /// The one that shows files, if any was named. The Finder does it when there is none.
    fn viewer(&self) -> Option<String>;
    fn set_viewer(&self, id: Option<&str>) -> io::Result<()>;
    /// The one that opens folders.
    fn opener(&self) -> Option<String>;
    fn set_opener(&self, id: &str) -> io::Result<()>;
    /// Whether it is on this computer.
    fn knows(&self, id: &str) -> bool;
}

/// What was there before Maia.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Before {
    viewer: Option<String>,
    opener: Option<String>,
}

/// What Maia has now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Got {
    /// Files are shown in it and folders open in it.
    Both,
    /// macOS refused that folders open in it. Files are shown in it.
    Shows,
}

/// The settings, seen by the application called `maia`.
#[derive(Debug)]
pub(crate) struct Finder<'a, S> {
    pub(crate) settings: S,
    pub(crate) maia: &'a str,
    /// The file for what was there before.
    pub(crate) kept: &'a Path,
}

impl<S: Settings> Finder<'_, S> {
    /// macOS does not keep the case of an identifier everywhere.
    fn is_maia(&self, id: Option<&str>) -> bool {
        id.is_some_and(|id| id.eq_ignore_ascii_case(self.maia))
    }

    fn shows(&self) -> bool {
        self.is_maia(self.settings.viewer().as_deref())
    }

    fn opens(&self) -> bool {
        self.is_maia(self.settings.opener().as_deref())
    }

    /// Whether Maia has either of them.
    pub(crate) fn is_on(&self) -> bool {
        self.shows() || self.opens()
    }

    fn before(&self) -> Before {
        match files::load_json(self.kept) {
            Loaded::Read(before) => before,
            Loaded::Missing | Loaded::Damaged(..) => Before::default(),
        }
    }

    /// Takes both, or only the first where macOS keeps the second. An error leaves all as it was.
    pub(crate) fn take(&self) -> io::Result<Got> {
        // What Maia already has says nothing of what was there before it.
        let known = self.before();
        let (viewer, opener) = (self.settings.viewer(), self.settings.opener());
        let before = Before {
            viewer: if self.is_maia(viewer.as_deref()) {
                known.viewer
            } else {
                viewer.clone()
            },
            opener: if self.is_maia(opener.as_deref()) {
                known.opener
            } else {
                opener
            },
        };
        files::save_json(self.kept, &before)?;
        let taken = self.settings.set_viewer(Some(self.maia));
        if let Err(why) = taken.and_then(|()| made(self.shows())) {
            // What is wrong is known already.
            let _ = self.settings.set_viewer(viewer.as_deref());
            if !self.is_on() {
                let _ = std::fs::remove_file(self.kept);
            }
            return Err(why);
        }
        // Not only an error says that it was refused: it can also stay as it was.
        let _ = self.settings.set_opener(self.maia);
        Ok(if self.opens() { Got::Both } else { Got::Shows })
    }

    /// Gives back what Maia has of them. What was there before is forgotten only when all of it is
    /// back.
    pub(crate) fn give_back(&self) -> io::Result<()> {
        let before = self.before();
        // An application that is gone by now cannot have it back, and neither can Maia.
        let still =
            |id: Option<String>| id.filter(|id| !self.is_maia(Some(id)) && self.settings.knows(id));
        let shown = if self.shows() {
            let viewer = still(before.viewer);
            let given = self.settings.set_viewer(viewer.as_deref());
            given.and_then(|()| made(!self.shows()))
        } else {
            Ok(())
        };
        let opened = if self.opens() {
            let opener = still(before.opener);
            let given = self
                .settings
                .set_opener(opener.as_deref().unwrap_or(FINDER));
            given.and_then(|()| made(!self.opens()))
        } else {
            Ok(())
        };
        shown.and(opened)?;
        match std::fs::remove_file(self.kept) {
            Err(why) if why.kind() != io::ErrorKind::NotFound => Err(why),
            _ => Ok(()),
        }
    }
}

/// macOS can also say that all is well and leave a setting as it was.
fn made(done: bool) -> io::Result<()> {
    done.then_some(())
        .ok_or_else(|| io::Error::other("macOS did not keep the setting"))
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;
    use crate::testing::folder;

    const MAIA: &str = "io.github.yappologistic.Maia";
    const OTHER: &str = "org.example.Other";

    /// A Mac that goes off after some changes, and one that keeps folders for the Finder.
    #[derive(Debug, Default)]
    struct Mac {
        viewer: RefCell<Option<String>>,
        opener: RefCell<Option<String>>,
        /// What was taken off the computer.
        gone: RefCell<Vec<String>>,
        refuses: Option<Refusal>,
        /// How many more changes it makes.
        left: Cell<Option<usize>>,
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Refusal {
        Said,
        Silent,
    }

    impl Mac {
        fn with(viewer: Option<&str>, opener: Option<&str>) -> Self {
            Self {
                viewer: RefCell::new(viewer.map(Into::into)),
                opener: RefCell::new(opener.map(Into::into)),
                ..Self::default()
            }
        }

        fn change(&self) -> io::Result<()> {
            match self.left.get() {
                Some(0) => return Err(io::Error::other("off")),
                Some(left) => self.left.set(Some(left - 1)),
                None => {}
            }
            Ok(())
        }

        fn state(&self) -> (Option<String>, Option<String>) {
            (self.viewer(), self.opener())
        }
    }

    impl Settings for &Mac {
        fn viewer(&self) -> Option<String> {
            self.viewer.borrow().clone()
        }

        fn set_viewer(&self, id: Option<&str>) -> io::Result<()> {
            self.change()?;
            *self.viewer.borrow_mut() = id.map(Into::into);
            Ok(())
        }

        fn opener(&self) -> Option<String> {
            // Without any the Finder does it, and macOS writes them in small letters.
            let id = self.opener.borrow().clone();
            Some(id.map_or_else(|| FINDER.into(), |id| id.to_lowercase()))
        }

        fn set_opener(&self, id: &str) -> io::Result<()> {
            self.change()?;
            match self.refuses {
                Some(Refusal::Said) => Err(io::Error::other("-50")),
                Some(Refusal::Silent) => Ok(()),
                None => {
                    *self.opener.borrow_mut() = Some(id.into());
                    Ok(())
                }
            }
        }

        fn knows(&self, id: &str) -> bool {
            !self.gone.borrow().iter().any(|gone| gone == id)
        }
    }

    fn of<'a>(mac: &'a Mac, kept: &'a Path) -> Finder<'a, &'a Mac> {
        Finder {
            settings: mac,
            maia: MAIA,
            kept,
        }
    }

    #[test]
    fn what_was_there_is_there_again() {
        let kept = folder("finder-back").join("before.json");
        for viewer in [None, Some(FINDER), Some(OTHER)] {
            for opener in [None, Some(FINDER), Some("org.example.other")] {
                for refuses in [None, Some(Refusal::Said), Some(Refusal::Silent)] {
                    let mac = Mac {
                        refuses,
                        ..Mac::with(viewer, opener)
                    };
                    let before = mac.state();
                    let finder = of(&mac, &kept);
                    let got = if refuses.is_none() {
                        Got::Both
                    } else {
                        Got::Shows
                    };
                    assert!(!finder.is_on());
                    // Twice, for the second must not take Maia for what was there before.
                    assert_eq!(finder.take().unwrap(), got);
                    assert_eq!(finder.take().unwrap(), got);
                    assert!(finder.is_on());
                    finder.give_back().unwrap();
                    assert!(!finder.is_on());
                    assert_eq!(mac.state(), before);
                    assert!(!kept.exists());
                }
            }
        }
    }

    #[test]
    fn what_somebody_else_took_since_stays_theirs() {
        let kept = folder("finder-theirs").join("before.json");
        let mac = Mac::with(None, None);
        let finder = of(&mac, &kept);
        finder.take().unwrap();
        (&&mac).set_viewer(Some(OTHER)).unwrap();
        finder.give_back().unwrap();
        assert_eq!(mac.state(), (Some(OTHER.into()), Some(FINDER.into())));

        // Taken from them again, it goes back to them.
        finder.take().unwrap();
        (&&mac).set_opener("org.example.third").unwrap();
        finder.take().unwrap();
        finder.give_back().unwrap();
        let third = Some("org.example.third".into());
        assert_eq!(mac.state(), (Some(OTHER.into()), third));
    }

    #[test]
    fn the_finder_does_it_when_the_other_one_is_gone() {
        let kept = folder("finder-gone").join("before.json");
        for lost in [false, true] {
            let mac = Mac::with(Some(OTHER), Some("org.example.other"));
            let finder = of(&mac, &kept);
            finder.take().unwrap();
            if lost {
                // The other one is still there, and what was written down is not.
                std::fs::remove_file(&kept).unwrap();
            } else {
                *mac.gone.borrow_mut() = vec![OTHER.into(), "org.example.other".into()];
            }
            finder.give_back().unwrap();
            assert_eq!(mac.state(), (None, Some(FINDER.into())), "{lost}");
        }
    }

    #[test]
    fn a_power_cut_loses_nothing() {
        let kept = folder("finder-cut").join("before.json");
        let before = (Some(OTHER), Some("org.example.other"));
        for cut in 0..5 {
            for back in [false, true] {
                let mac = Mac::with(before.0, before.1);
                let finder = of(&mac, &kept);
                if back {
                    finder.take().unwrap();
                }
                mac.left.set(Some(cut));
                let done = if back {
                    finder.give_back()
                } else {
                    finder.take().map(drop)
                };
                mac.left.set(None);
                if done.is_err() && !back {
                    assert!(!finder.is_on(), "{cut}");
                }
                assert!(done.is_ok() || cut < 2, "{cut}");
                // Whatever was reached, it can be turned off.
                finder.give_back().unwrap();
                let whole = (before.0.map(Into::into), before.1.map(Into::into));
                assert_eq!(mac.state(), whole, "{cut} {back}");
                assert!(!kept.exists());
            }
        }
    }

    #[test]
    fn nothing_is_changed_when_what_was_there_cannot_be_kept() {
        let at = folder("finder-kept");
        // A file stands where the folder would have to be.
        std::fs::write(at.join("data"), "").unwrap();
        let mac = Mac::with(Some(OTHER), None);
        let kept = at.join("data").join("before.json");
        assert!(of(&mac, &kept).take().is_err());
        assert_eq!(mac.state(), (Some(OTHER.into()), Some(FINDER.into())));
    }
}
