//! Bringing the index up to date: new and changed files are read and given fingerprints, those
//! gone are dropped, the rest is left as it was.
//!
//! Files are read on this thread while two others carry batches to the model, so that it always
//! has the next one: the model is the slow part.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::Builder;
use std::time::{Duration, Instant};

use maia_base::work::{Cancel, lock};

use super::files::{self, Candidate, is_picture};
use super::http::Trouble;
use super::index::{Index, Known, Prints, in_bytes};
use super::ollama::{self, DIMS, Input, Status};
use super::text::{cut, is_writing, preview, vocabulary};
use super::{Phase, Settings, Shared};
use crate::dupes::find::same_bytes;

/// Passages in a request: enough to keep a graphics card busy, few enough that a question
/// waiting behind one is answered within a moment.
const TEXTS: usize = 16;
/// Pictures in one. Each is a few seconds of work for a processor.
const PICTURES: usize = 2;
/// Batches that wait for the model.
const WAITING: usize = 4;
/// Pictures go to the model with this many pixels on a side at most. Its work grows with them, and
/// what it makes of a picture is as good at this size.
const SIDE: u32 = 512;
/// One with a smaller longest side is an icon.
const LEAST_SIDE: u32 = 256;
/// How long a batch holds back for a question that is being asked.
const COURTESY: Duration = Duration::from_secs(3);
/// What is new can be searched and is kept this often, and saving takes no more than this part
/// of the time.
const KEEP_EVERY: Duration = Duration::from_secs(8);
const SAVING: u32 = 20;

/// A passage of a file that is under way: the number of the file, and which one.
type Row = (usize, usize);

#[derive(Default)]
struct Batch {
    rows: Vec<Row>,
    inputs: Vec<Input>,
}

/// Fingerprints that came; `None` for something the model can't take.
type Prepared = Vec<(Row, Option<Vec<i8>>)>;

/// A file whose fingerprints are under way.
struct Pending {
    known: Unprinted,
    numbers: Vec<i8>,
    missing: usize,
    failed: bool,
    /// Copies of the picture, which share what is found.
    copies: Vec<Candidate>,
}

/// All of [`Known`] but the fingerprints.
struct Unprinted {
    file: Candidate,
    passages: Vec<(u32, u32)>,
    previews: Vec<String>,
    words: String,
}

/// Where the fingerprint of a picture is that another may be a copy of.
#[derive(Clone)]
enum Original {
    Known(Arc<Known>),
    Pending(usize, PathBuf),
}

/// Brings the index in `shared` up to date. `nothing` are files that were found to have nothing to
/// say, so that they are not read again and again.
pub(super) fn update(
    settings: &Settings,
    shared: &Shared,
    nothing: &mut HashSet<Candidate>,
    cancel: &Cancel,
) -> Result<(), Trouble> {
    let found = files::find(&settings.folders, settings.pictures.is_some(), cancel);
    if cancel.is_cancelled() {
        return Ok(());
    }
    let old = shared.index();
    let known: HashMap<&Candidate, &Arc<Known>> =
        old.files.iter().map(|known| (&known.file, known)).collect();
    let (mut done, mut fresh) = (Vec::new(), Vec::new());
    let mut still_nothing = HashSet::new();
    for file in found {
        if let Some(&known) = known.get(&file) {
            done.push(Arc::clone(known));
        } else if nothing.contains(&file) {
            still_nothing.insert(file);
        } else {
            fresh.push(file);
        }
    }
    *nothing = still_nothing;
    let is_changed = done.len() != old.files.len();
    let batches = sync_channel::<Batch>(WAITING);
    let (prepared, results) = channel();
    let queue = Mutex::new(batches.1);
    std::thread::scope(|scope| {
        let mut has_help = false;
        for _ in 0..2 {
            let (queue, prepared) = (&queue, prepared.clone());
            let helper = Builder::new().spawn_scoped(scope, move || {
                loop {
                    let Ok(batch) = lock(queue).recv() else {
                        return;
                    };
                    shared.let_questions_pass(COURTESY, cancel);
                    if prepared.send(prepare(settings, batch, cancel)).is_err() {
                        return;
                    }
                }
            });
            has_help |= helper.is_ok();
        }
        drop(prepared);
        if !has_help {
            return Err(Trouble::Stopped);
        }
        let mut round = Round {
            settings,
            shared,
            cancel,
            nothing,
            originals: originals(&done),
            done,
            pending: HashMap::new(),
            next: 0,
            texts: Batch::default(),
            pictures: Batch::default(),
            batches: batches.0,
            results,
            under_way: 0,
            is_changed,
            kept: Instant::now(),
            pause: KEEP_EVERY,
        };
        let end = round.read_all(fresh);
        // Whatever ended it, what was done is kept.
        round.keep();
        end
    })
}

/// The pictures that others may be copies of, by name and size.
fn originals(done: &[Arc<Known>]) -> HashMap<(OsString, u64), Original> {
    let pictures = done.iter().filter(|known| is_picture(&known.file.path));
    let entry = |known: &Arc<Known>| (key(&known.file), Original::Known(Arc::clone(known)));
    pictures.map(entry).collect()
}

fn key(file: &Candidate) -> (OsString, u64) {
    (
        file.path.file_name().unwrap_or_default().to_owned(),
        file.size,
    )
}

/// One time through the new files.
struct Round<'a> {
    settings: &'a Settings,
    shared: &'a Shared,
    cancel: &'a Cancel,
    nothing: &'a mut HashSet<Candidate>,
    originals: HashMap<(OsString, u64), Original>,
    done: Vec<Arc<Known>>,
    pending: HashMap<usize, Pending>,
    /// The number of the next file.
    next: usize,
    texts: Batch,
    pictures: Batch,
    batches: SyncSender<Batch>,
    results: Receiver<Result<Prepared, Trouble>>,
    /// Batches whose results have not come.
    under_way: usize,
    is_changed: bool,
    kept: Instant,
    pause: Duration,
}

impl Round<'_> {
    fn read_all(&mut self, fresh: Vec<Candidate>) -> Result<(), Trouble> {
        let before = self.done.len();
        let total = before + fresh.len();
        let mut waiting = 0;
        for (at, file) in fresh.into_iter().enumerate() {
            if self.cancel.is_cancelled() {
                return Err(Trouble::Stopped);
            }
            self.shared.say(Phase::Reading {
                done: before + at,
                total,
            });
            while let Ok(result) = self.results.try_recv() {
                self.take(result?);
            }
            if is_picture(&file.path) {
                waiting += usize::from(!self.picture(file)?);
            } else {
                self.writing(file)?;
            }
            if self.kept.elapsed() >= self.pause {
                self.keep();
            }
        }
        self.shared.wait_for_power(waiting);
        for batch in [
            std::mem::take(&mut self.texts),
            std::mem::take(&mut self.pictures),
        ] {
            self.send(batch)?;
        }
        while self.under_way > 0 {
            let result = self.results.recv();
            self.take(result.map_err(|_| Trouble::Stopped)??);
        }
        Ok(())
    }

    /// Reads a text and sends its passages off.
    fn writing(&mut self, file: Candidate) -> Result<(), Trouble> {
        let text = files::text(&file.path, &self.settings.tools, self.cancel).unwrap_or_default();
        let passage = |&(start, length): &(usize, usize)| text.get(start..start + length);
        let mut passages = cut(&text);
        passages.retain(|at| passage(at).is_some_and(is_writing));
        if passages.is_empty() {
            // It may be the lack of the program that reads them, which can come any time.
            let can_read = files::can_read(&file.path, &self.settings.tools);
            if can_read && !self.cancel.is_cancelled() {
                self.nothing.insert(file);
            }
            return Ok(());
        }
        let short = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        let title = file
            .path
            .file_stem()
            .unwrap_or_default()
            .display()
            .to_string();
        let id = self.begin(Unprinted {
            passages: passages
                .iter()
                .map(|&(at, n)| (short(at), short(n)))
                .collect(),
            previews: passages.iter().filter_map(passage).map(preview).collect(),
            words: vocabulary(&text),
            file,
        });
        for (at, text) in passages.iter().filter_map(passage).enumerate() {
            self.texts.rows.push((id, at));
            let input = Input::Text(format!("title: {title} | text: {text}"));
            self.texts.inputs.push(input);
            if self.texts.rows.len() >= TEXTS {
                let batch = std::mem::take(&mut self.texts);
                self.send(batch)?;
            }
        }
        Ok(())
    }

    /// Reads a picture and sends it off, unless it is a copy. False when it waits for power.
    fn picture(&mut self, file: Candidate) -> Result<bool, Trouble> {
        let key = key(&file);
        if let Some(original) = self.originals.get(&key).cloned()
            && self.is_copy(&original, &file)
        {
            return Ok(true);
        }
        let Some(shrink) = &self.settings.pictures else {
            return Ok(true);
        };
        // They keep the machine busy for long.
        if (self.settings.on_battery)() {
            return Ok(false);
        }
        let picture = shrink(&file.path, SIDE);
        let Some(picture) = picture.filter(|one| one.width.max(one.height) >= LEAST_SIDE) else {
            self.nothing.insert(file);
            return Ok(true);
        };
        let path = file.path.clone();
        let id = self.begin(Unprinted {
            file,
            passages: vec![(0, 0)],
            previews: vec![String::new()],
            words: String::new(),
        });
        self.originals.insert(key, Original::Pending(id, path));
        self.pictures.rows.push((id, 0));
        self.pictures.inputs.push(Input::picture(&picture.bytes));
        if self.pictures.rows.len() >= PICTURES {
            let batch = std::mem::take(&mut self.pictures);
            self.send(batch)?;
        }
        Ok(true)
    }

    /// Whether `file` is the same picture as `original`; then it gets the same fingerprint.
    fn is_copy(&mut self, original: &Original, file: &Candidate) -> bool {
        let same = |path: &Path| same_bytes(path, &file.path, self.cancel).unwrap_or(false);
        match original {
            Original::Known(known) => {
                let is_copy = same(&known.file.path);
                if is_copy {
                    self.done.push(Arc::new(Known {
                        file: file.clone(),
                        ..Known::clone(known)
                    }));
                    self.is_changed = true;
                }
                is_copy
            }
            Original::Pending(id, path) => {
                if !same(path) {
                    return false;
                }
                if let Some(pending) = self.pending.get_mut(id) {
                    pending.copies.push(file.clone());
                    return true;
                }
                // It is done by now, or the model could not take it.
                let known = self
                    .done
                    .iter()
                    .rev()
                    .find(|known| known.file.path == *path);
                let known = known.cloned().map(Original::Known);
                known.is_some_and(|known| self.is_copy(&known, file))
            }
        }
    }

    /// Notes that a file is under way, and gives it a number.
    fn begin(&mut self, known: Unprinted) -> usize {
        let id = self.next;
        self.next += 1;
        let count = known.passages.len();
        self.pending.insert(
            id,
            Pending {
                known,
                numbers: vec![0; count * DIMS],
                missing: count,
                failed: false,
                copies: Vec::new(),
            },
        );
        id
    }

    fn send(&mut self, batch: Batch) -> Result<(), Trouble> {
        if batch.rows.is_empty() {
            return Ok(());
        }
        self.under_way += 1;
        self.batches.send(batch).map_err(|_| Trouble::Stopped)
    }

    /// Puts fingerprints where they belong. A file that has all of its own is done.
    fn take(&mut self, prepared: Prepared) {
        self.under_way -= 1;
        for ((id, passage), numbers) in prepared {
            let Some(pending) = self.pending.get_mut(&id) else {
                continue;
            };
            let place = pending.numbers.as_chunks_mut::<DIMS>().0.get_mut(passage);
            match (place, numbers) {
                (Some(place), Some(numbers)) if place.len() == numbers.len() => {
                    place.copy_from_slice(&numbers);
                }
                _ => pending.failed = true,
            }
            pending.missing -= 1;
            if pending.missing == 0
                && let Some(pending) = self.pending.remove(&id)
            {
                self.finish(pending);
            }
        }
    }

    fn finish(&mut self, pending: Pending) {
        let Unprinted {
            file,
            passages,
            previews,
            words,
        } = pending.known;
        if pending.failed {
            self.nothing.insert(file);
            self.nothing.extend(pending.copies);
            return;
        }
        self.is_changed = true;
        let known = Known {
            file,
            passages,
            previews,
            words,
            prints: Prints::new(pending.numbers),
        };
        let copies = pending.copies.into_iter().map(|file| Known {
            file,
            ..known.clone()
        });
        self.done.extend(copies.map(Arc::new));
        self.done.push(Arc::new(known));
    }

    /// Makes what is done searchable, and saves it.
    fn keep(&mut self) {
        if std::mem::take(&mut self.is_changed) {
            let index = Arc::new(Index {
                files: self.done.clone(),
            });
            self.shared.show(Arc::clone(&index));
            let start = Instant::now();
            // Without the file it is all made anew the next time, no more.
            let _ = index.save(&self.settings.index);
            self.pause = KEEP_EVERY.max(start.elapsed() * SAVING);
        }
        self.kept = Instant::now();
    }
}

/// Has the model give the fingerprints of a batch.
fn prepare(settings: &Settings, batch: Batch, cancel: &Cancel) -> Result<Prepared, Trouble> {
    let ask = |inputs: &[Input]| ollama::fingerprints(settings.ollama, inputs, cancel);
    match ask(&batch.inputs) {
        Ok(prints) => {
            let prints = prints.iter().map(|print| Some(in_bytes(print)));
            return Ok(batch.rows.into_iter().zip(prints).collect());
        }
        Err(Trouble::Refused(_)) => {}
        Err(trouble) => return Err(trouble),
    }
    // One that it can't take, like a broken picture, spoils the batch: each on its own.
    let mut prepared = Vec::with_capacity(batch.rows.len());
    for (row, input) in batch.rows.into_iter().zip(&batch.inputs) {
        let numbers = match ask(std::slice::from_ref(input)) {
            Ok(prints) => prints.first().map(|print| in_bytes(print)),
            Err(Trouble::Refused(why)) => {
                if ollama::status(settings.ollama, cancel) != Status::Ready {
                    return Err(Trouble::Refused(why));
                }
                None
            }
            Err(trouble) => return Err(trouble),
        };
        prepared.push((row, numbers));
    }
    Ok(prepared)
}
