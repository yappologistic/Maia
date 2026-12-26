//! Questions about files that take a while to answer: asked by whoever draws or sorts them,
//! read by a few threads, remembered.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use maia_base::work::{Cancel, Pool, lock};
use maia_base::{Wake, files, time};

/// Answers that are remembered. Past it, those about files that are not on show go.
const MOST: usize = 200_000;

/// Finds an answer. On a thread of its own, so it may take its time.
pub(crate) trait Reader: Send + Sync + 'static {
    /// What it finds.
    type Answer: Clone + Send + 'static;

    /// None when it was cancelled; that is no answer, and the question is asked again.
    fn read(&self, path: &Path, cancel: &Cancel) -> Option<Self::Answer>;
}

/// The answers of one reader.
pub(crate) struct Answers<R: Reader> {
    shared: Arc<Shared<R>>,
    pool: Pool,
    workers: usize,
}

struct Shared<R: Reader> {
    reader: R,
    wake: Wake,
    state: Mutex<State<R::Answer>>,
}

struct State<A> {
    known: HashMap<Arc<Path>, A>,
    /// Asked for and not answered yet, waiting or being read.
    asked: HashSet<Arc<Path>>,
    waiting: VecDeque<Arc<Path>>,
    running: Vec<(Arc<Path>, Cancel)>,
    /// The folders on show. None: nobody has said, so everything counts.
    folders: Vec<PathBuf>,
    workers: usize,
    generation: u64,
}

impl<A> State<A> {
    fn is_shown(&self, path: &Path) -> bool {
        self.folders.is_empty() || self.folders.iter().any(|folder| path.starts_with(folder))
    }
}

impl<R: Reader> Answers<R> {
    pub(crate) fn new(name: &'static str, workers: usize, reader: R, wake: Wake) -> Self {
        let state = State {
            known: HashMap::new(),
            asked: HashSet::new(),
            waiting: VecDeque::new(),
            running: vec![],
            folders: vec![],
            workers: 0,
            generation: 0,
        };
        Self {
            shared: Arc::new(Shared {
                reader,
                wake,
                state: Mutex::new(state),
            }),
            pool: Pool::new(name, workers),
            workers,
        }
    }

    /// The answer, when it is known. When not, it is looked for from now on.
    pub(crate) fn get(&self, path: &Path) -> Option<R::Answer> {
        let mut state = lock(&self.shared.state);
        if let Some(answer) = state.known.get(path) {
            return Some(answer.clone());
        }
        // A listing larger than what is remembered is answered as far as that goes. Beginning
        // again with it would never end.
        let full = state.known.len() + state.asked.len() >= 2 * MOST;
        if full || state.asked.contains(path) {
            return None;
        }
        let path: Arc<Path> = path.into();
        state.asked.insert(Arc::clone(&path));
        state.waiting.push_back(path);
        if state.workers < self.workers {
            state.workers += 1;
            let shared = Arc::clone(&self.shared);
            self.pool.run(move || shared.work());
        }
        None
    }

    /// The folders on show, each with everything under it. Questions about files elsewhere are
    /// dropped and what is being read for them is stopped: they are asked again when they are
    /// shown again.
    pub(crate) fn focus(&self, folders: &[PathBuf]) {
        let mut state = lock(&self.shared.state);
        if state.folders == folders {
            return;
        }
        state.folders = folders.to_vec();
        for path in std::mem::take(&mut state.waiting) {
            if state.is_shown(&path) {
                state.waiting.push_back(path);
            } else {
                state.asked.remove(&path);
            }
        }
        for (path, cancel) in &state.running {
            if !state.is_shown(path) {
                cancel.cancel();
            }
        }
    }

    /// Forgets the answer about a file: it has changed.
    pub(crate) fn forget(&self, path: &Path) {
        let mut state = lock(&self.shared.state);
        if state.known.remove(path).is_some() {
            state.generation += 1;
        }
        // What is being read may be of before the change.
        for (running, cancel) in &state.running {
            if **running == *path {
                cancel.cancel();
            }
        }
    }

    /// Another number whenever an answer came or went.
    pub(crate) fn generation(&self) -> u64 {
        lock(&self.shared.state).generation
    }
}

impl<R: Reader> Drop for Answers<R> {
    fn drop(&mut self) {
        let mut state = lock(&self.shared.state);
        state.waiting.clear();
        for (_, cancel) in &state.running {
            cancel.cancel();
        }
    }
}

impl<R: Reader> std::fmt::Debug for Answers<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = lock(&self.shared.state);
        f.debug_struct("Answers")
            .field("known", &state.known.len())
            .field("asked", &state.asked.len())
            .finish_non_exhaustive()
    }
}

impl<R: Reader> Shared<R> {
    fn work(&self) {
        loop {
            let mut state = lock(&self.state);
            let Some(path) = state.waiting.pop_front() else {
                state.workers -= 1;
                return;
            };
            let cancel = Cancel::new();
            state.running.push((Arc::clone(&path), cancel.clone()));
            drop(state);
            let answer = self.reader.read(&path, &cancel);
            self.land(&path, answer.filter(|_| !cancel.is_cancelled()));
            self.wake.wake();
        }
    }

    fn land(&self, path: &Arc<Path>, answer: Option<R::Answer>) {
        let mut state = lock(&self.state);
        state.running.retain(|(running, _)| running != path);
        state.asked.remove(path);
        // Also without an answer: whoever still wants it has to ask again.
        state.generation += 1;
        let Some(answer) = answer else {
            return;
        };
        if state.known.len() >= MOST {
            let mut known = std::mem::take(&mut state.known);
            known.retain(|path, _| state.is_shown(path));
            state.known = known;
        }
        state.known.insert(Arc::clone(path), answer);
    }
}

/// What tells that a file is as it was: its length and when it was changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    length: u64,
    seconds: i64,
    nanos: u32,
}

/// Answers kept on the disk for the next time, one on each line: the stamp, the answer, and the
/// path, which goes last because it may hold anything but a line break.
#[derive(Debug)]
pub(crate) struct Kept {
    place: PathBuf,
    read: Mutex<Option<Lines>>,
}

#[derive(Debug)]
struct Lines {
    known: HashMap<PathBuf, (Stamp, String)>,
    /// How long the file is.
    length: u64,
}

impl Kept {
    /// How long the file may become. Half as long, its latest lines, is what it is cut to when
    /// it is read the next time.
    const MOST: u64 = 8 << 20;

    pub(crate) fn new(place: PathBuf) -> Self {
        Self {
            place,
            read: Mutex::new(None),
        }
    }

    /// The answer about a file as it is now.
    pub(crate) fn get(&self, path: &Path, stamp: Stamp) -> Option<String> {
        let mut read = lock(&self.read);
        let lines = read.get_or_insert_with(|| self.load(Self::MOST));
        let (then, answer) = lines.known.get(path)?;
        (*then == stamp).then(|| answer.clone())
    }

    /// Keeps an answer, which has neither tabs nor line breaks.
    pub(crate) fn put(&self, path: &Path, stamp: Stamp, answer: String) {
        let Some(name) = path.to_str().filter(|name| !name.contains('\n')) else {
            return;
        };
        let mut read = lock(&self.read);
        let lines = read.get_or_insert_with(|| self.load(Self::MOST));
        if lines.length >= Self::MOST {
            return;
        }
        let Stamp {
            length,
            seconds,
            nanos,
        } = stamp;
        let line = format!("{length}\t{seconds}\t{nanos}\t{answer}\t{name}\n");
        // One call for one line: another Maia may be adding its own to the same file.
        let added = open(&self.place).and_then(|mut file| file.write_all(line.as_bytes()));
        if added.is_ok() {
            lines.length += line.len() as u64;
            lines.known.insert(path.to_owned(), (stamp, answer));
        }
    }

    fn load(&self, most: u64) -> Lines {
        let mut text = tail(&self.place, most).unwrap_or_default();
        if text.len() as u64 >= most {
            // The latest half, from the start of a line.
            let half = text.len() / 2;
            let start = memchr::memchr(b'\n', text.get(half..).unwrap_or_default())
                .map_or(text.len(), |end| half + end + 1);
            text.drain(..start);
            // Written anew or not, what was read holds.
            let _ = files::write_whole(&self.place, &text);
        }
        let known = String::from_utf8_lossy(&text)
            .lines()
            .filter_map(parse)
            .collect();
        Lines {
            known,
            length: text.len() as u64,
        }
    }
}

/// The last `most` bytes of a file.
fn tail(path: &Path, most: u64) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(most)))?;
    let mut bytes = vec![];
    file.take(most).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn open(place: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    files::private(options.append(true).create(true));
    options.open(place).or_else(|_| {
        files::private_folder(place.parent().unwrap_or(place))?;
        options.open(place)
    })
}

fn parse(line: &str) -> Option<(PathBuf, (Stamp, String))> {
    let mut parts = line.splitn(5, '\t');
    let stamp = Stamp {
        length: parts.next()?.parse().ok()?,
        seconds: parts.next()?.parse().ok()?,
        nanos: parts.next()?.parse().ok()?,
    };
    let answer = parts.next()?.to_owned();
    Some((parts.next()?.into(), (stamp, answer)))
}

/// The stamp of a file, when it is a plain one that can be looked at, and is on this computer.
pub(crate) fn stamp(path: &Path) -> Option<Stamp> {
    let about = fs::metadata(path).ok()?;
    if !about.is_file() || files::is_elsewhere(&about) {
        return None;
    }
    let modified = about.modified().ok()?;
    let seconds = time::seconds(modified);
    let past = modified.duration_since(time::from_seconds(seconds));
    Some(Stamp {
        length: about.len(),
        seconds,
        nanos: past.map_or(0, |past| past.subsec_nanos()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Folder, is_private, wait};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    /// Answers with the length of the path. For paths with "slow" in them, only when stopped.
    struct Slow(Arc<AtomicUsize>);

    impl Reader for Slow {
        type Answer = usize;
        fn read(&self, path: &Path, cancel: &Cancel) -> Option<usize> {
            self.0.fetch_add(1, Ordering::SeqCst);
            while path.to_string_lossy().contains("slow") {
                if cancel.is_cancelled() {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            Some(path.as_os_str().len())
        }
    }

    #[test]
    fn an_answer_is_read_once_and_again_when_the_file_changed() {
        let count = Arc::new(AtomicUsize::new(0));
        let answers = Answers::new("test", 2, Slow(Arc::clone(&count)), Wake::none());
        let path = Path::new("/a/bc");
        assert_eq!(answers.get(path), None);
        assert_eq!(wait(|| answers.get(path)), 5);
        let before = answers.generation();
        assert_eq!(
            (answers.get(path), count.load(Ordering::SeqCst)),
            (Some(5), 1)
        );
        answers.forget(path);
        assert_ne!(answers.generation(), before);
        wait(|| answers.get(path));
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn leaving_a_folder_drops_what_was_asked_there() {
        let count = Arc::new(AtomicUsize::new(0));
        let answers = Answers::new("test", 1, Slow(Arc::clone(&count)), Wake::none());
        answers.focus(&["/one".into()]);
        for name in ["/one/slow", "/one/a", "/one/b"] {
            answers.get(Path::new(name));
        }
        wait(|| (count.load(Ordering::SeqCst) == 1).then_some(()));
        answers.focus(&["/two".into()]);
        answers.get(Path::new("/two/a"));
        wait(|| answers.get(Path::new("/two/a")));
        assert_eq!(
            count.load(Ordering::SeqCst),
            2,
            "those of the other folder were not read"
        );
        // They can be asked for again.
        answers.focus(&["/one".into()]);
        wait(|| answers.get(Path::new("/one/a")));
    }

    #[test]
    fn answers_are_kept_for_the_same_file_only() {
        let folder = Folder::new();
        for name in ["a film.mp4", "a\tfilm.mp4"] {
            let file = folder.join(name);
            if fs::write(&file, "film").is_err() {
                // Windows knows no such name.
                continue;
            }
            let place = folder.join("cache/answers");
            let before = stamp(&file).unwrap();
            Kept::new(place.clone()).put(&file, before, "1 2".to_owned());
            let again = Kept::new(place.clone());
            assert_eq!(again.get(&file, before).as_deref(), Some("1 2"));
            fs::write(&file, "another film").unwrap();
            assert_eq!(again.get(&file, stamp(&file).unwrap()), None);
            assert!(is_private(&place));
        }
    }

    #[test]
    fn a_long_file_of_answers_is_cut_to_its_latest() {
        let folder = Folder::new();
        let line = |number: usize| format!("1\t2\t3\t{number}\t/file/{number}\n");
        let text: String = (0..1000).map(line).collect();
        let place = folder.file("answers", &text);
        let kept = Kept::new(place.clone());
        let lines = kept.load(text.len() as u64 / 2);
        assert!(
            (200..300).contains(&lines.known.len()),
            "{}",
            lines.known.len()
        );
        assert!(lines.known.contains_key(Path::new("/file/999")));
        assert_eq!(fs::metadata(&place).unwrap().len(), lines.length);
        fs::write(&place, "no line\n1\t2\nx\ty\tz\t1\t/a\n").unwrap();
        assert!(kept.load(1000).known.is_empty());
    }
}
