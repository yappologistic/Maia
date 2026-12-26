//! What is under the pointer while a person looks for something to open: links that programs
//! made, addresses, and paths that are really there.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use maia_base::Wake;
use maia_base::work::{self, lock};

use crate::link::{Target, link_at, resolve, target_of};
use crate::screen::Screen;
use crate::screen::read::{Place, Span};

/// Paths remembered while the pointer moves about. Each is one word it passed over.
const MOST_ASKED: usize = 64;

/// What a click on a link opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Goal {
    /// An address with a scheme.
    Address {
        /// It, as the program wrote it.
        address: String,
        /// Whether that is what one reads there. A program can have any words lead anywhere.
        is_read: bool,
    },
    /// Something on disk.
    Path {
        /// Its absolute path.
        path: PathBuf,
        /// Whether it is a folder.
        is_folder: bool,
        /// The line of a file it was followed by.
        line: Option<u32>,
    },
}

/// The question whether a path is there.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Question {
    path: PathBuf,
    /// The folder the shell said it is in, where a relative path starts from.
    folder: Option<PathBuf>,
    /// The folder that the person had it go to.
    own: PathBuf,
}

/// The answer once there is one, and then the path with whether it is a folder.
type Answer = Arc<Mutex<Option<Option<(PathBuf, bool)>>>>;

/// The place looked at last, the changes of the screen by then, and the link that was there.
#[derive(Debug)]
struct Last {
    place: Place,
    changes: u64,
    link: Option<(Span, Target)>,
}

/// Looks up what links point at. Paths are looked for on a thread, as a disk may be slow.
#[derive(Debug, Default)]
pub(crate) struct Goals {
    asked: Vec<(Question, Answer)>,
    last: Option<Last>,
}

impl Goals {
    /// Forgets what was found: a file may be there by now, or gone.
    pub(crate) fn forget(&mut self) {
        *self = Self::default();
    }

    /// The link at a cell and the text it takes, once it is known to lead somewhere. `wake` is
    /// called when that was found out, `own` is the folder that the person had the shell go to, and
    /// `here` tells where a relative path starts from when the shell never said so.
    pub(crate) fn at(
        &mut self,
        screen: &Screen,
        place: Place,
        own: &Path,
        here: impl FnOnce() -> Option<PathBuf>,
        wake: &Wake,
    ) -> Option<(Span, Goal)> {
        let changes = screen.changes();
        let link = match &self.last {
            Some(last) if (last.place, last.changes) == (place, changes) => last.link.clone(),
            _ => find(screen, place),
        };
        self.last = Some(Last {
            place,
            changes,
            link: link.clone(),
        });
        let (span, target) = link?;
        let goal = match target {
            Target::Address(address) => Goal::Address {
                is_read: screen.text(span).contains(&address),
                address,
            },
            Target::Path { path, line, .. } => {
                let question = Question {
                    path,
                    folder: screen.folder().map(PathBuf::from),
                    own: own.to_owned(),
                };
                let (path, is_folder) = lock(&self.ask(question, here, wake)).clone()??;
                Goal::Path {
                    path,
                    is_folder,
                    line,
                }
            }
        };
        Some((span, goal))
    }

    fn ask(
        &mut self,
        question: Question,
        here: impl FnOnce() -> Option<PathBuf>,
        wake: &Wake,
    ) -> Answer {
        if let Some((_, answer)) = self.asked.iter().find(|(asked, _)| *asked == question) {
            return Arc::clone(answer);
        }
        let answer = Answer::default();
        if self.asked.len() >= MOST_ASKED {
            self.asked.clear();
        }
        self.asked.push((question.clone(), Arc::clone(&answer)));
        let (slot, wake) = (Arc::clone(&answer), wake.clone());
        let folder = question.folder.or_else(here);
        work::start("terminal link", move || {
            let home = maia_base::paths::home();
            let found = resolve(&question.path, folder.as_deref(), &home, &question.own);
            *lock(&slot) = Some(found);
            wake.wake();
        });
        answer
    }
}

/// The link at a cell: one a program made, or an address or path in the line around it.
fn find(screen: &Screen, place: Place) -> Option<(Span, Target)> {
    if let Some((address, span)) = screen.hyperlink(place) {
        return Some((span, target_of(&address)?));
    }
    let line = screen.spell(place.row);
    let at = line.spots.get(line.index_at(place)?)?.byte;
    let (range, target) = link_at(&line.text, at)?;
    let index = |byte: usize| line.spots.partition_point(|spot| spot.byte < byte);
    Some((
        line.span(index(range.start), index(range.end).checked_sub(1)?)?,
        target,
    ))
}
