//! The inspectors of the window's panels: each is told what the keyboard is at, has it read
//! elsewhere, and shows what came of it.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::tool::Tools;
use maia_base::work::Cancel;
use maia_config::Command;
use maia_git::share::files_of_git;
use maia_text::count::{Count, LineCounter};
use maia_text::markdown::Destination;
use rune::image::ImageCache;
use rune::{Key, KeyEvent, TextEdit, Tx, WakeKey};

use super::facts::Facts;
use super::load::Loaded;
use super::options::Options;
use super::show::Show;
use super::subject::{Subject, Version};
use crate::app::App;
use crate::panels::Id;

/// Wakes the window for a preview that takes its time.
const SLOW: WakeKey = WakeKey::new(40);
/// The first of the numbers for what moves in previews, one for each panel.
const MOVES: u64 = 1 << 32;
/// While the keyboard goes on faster than this, nothing is read.
const RESTS: Duration = Duration::from_millis(70);
/// How long the last preview stays while the next one is read.
pub(super) const STAYS: Duration = Duration::from_millis(150);
/// When it is said that it is still being read.
pub(super) const TAKES_LONG: Duration = Duration::from_millis(350);

/// Previews in the whole window.
pub struct Inspect {
    /// What the person chose.
    pub options: Options,
    /// The panel whose preview has the keyboard.
    pub focus: Option<Id>,
    /// Counts lines of code in the folder that is shown.
    counter: LineCounter,
    pub(super) open: HashMap<Id, Inspector>,
    /// What is typed where there is no preview.
    nothing: Typed,
    /// Pictures of documents, as the framework's documents want them. It keeps what is drawn,
    /// and what was drawn lately up to a limit of its own.
    pub(super) images: ImageCache,
    /// Links that were followed, whose ends are looked for, by the panel they are for.
    pub(super) leads: Vec<(Id, Receiver<Option<Destination>>)>,
    /// A file that is opened to be edited, with its panel and its name.
    pub(super) opening: Option<Opening>,
    /// Edits whose panel was closed while something in them was not saved.
    pub(super) strays: Vec<(Id, Inspector)>,
    /// The README of what each panel lists.
    pub(super) readmes: HashMap<Id, super::readme::Readme>,
    /// The pictures that come out of the folder under the pointer.
    pub hands: super::hand::Hands,
    /// The pictures that are looked at one after the other, over the whole window.
    pub(super) viewing: Option<super::viewing::Viewing>,
    /// The window closes as soon as everything is saved.
    pub(super) quits: bool,
    /// The window may close, whatever is not saved.
    pub(super) may_quit: bool,
    /// When the window is to be woken again.
    wakes: HashMap<WakeKey, Duration>,
    /// What is to be done to the window itself, such as scrolling.
    deeds: Vec<Deed>,
}

/// A file that is opened to be edited: its panel, its name, and what comes of it.
type Opening = (
    Id,
    String,
    Receiver<Result<(maia_text::edit::Edit, String), maia_text::edit::Refused>>,
);
type Deed = Box<dyn FnOnce(&mut Tx)>;

/// What is typed into the fields of a preview.
#[derive(Default)]
pub struct Typed {
    /// What is looked for.
    pub find: TextEdit,
    /// What stands in its place, when it is replaced.
    pub replace: TextEdit,
    /// What the lines of a log must have.
    pub filter: TextEdit,
    /// Where the letters of the text that is edited stand.
    pub layout: rune_kit::CodeLayoutHandle,
}

/// What a preview is to do once it is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    /// To let one look for something in it.
    Find,
    /// To let one change its text.
    Edit,
}

/// What is shown beside the list of one panel.
#[derive(Default)]
pub struct Inspector {
    /// What is typed into its fields.
    typed: Typed,
    /// What it is to do.
    wish: Option<Wish>,
    /// What is shown now.
    pub now: Option<Now>,
    /// What will be shown.
    pub coming: Option<Coming>,
    /// What was wanted last, and since when.
    wanted: Option<(Version, Instant)>,
}

/// A file that is shown.
pub struct Now {
    /// The file.
    pub subject: Subject,
    /// Another number for every other file.
    pub serial: u64,
    /// Its preview. It is only away while it is asked for something.
    pub show: Option<Box<dyn Show>>,
    /// What is known of it.
    pub facts: Facts,
}

/// A file that is being read.
pub struct Coming {
    /// The file.
    pub subject: Subject,
    /// Since when.
    pub since: Instant,
    /// When it begins to be read.
    due: Instant,
    reading: Option<Receiver<Loaded>>,
    cancel: Cancel,
}

impl Drop for Coming {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Inspector {
    /// Whether it shows the file at `path`, or is about to.
    pub fn is_about(&self, path: &Path) -> bool {
        let coming = self.coming.as_ref().map(|coming| &coming.subject);
        let subject = coming.or(self.now.as_ref().map(|now| &now.subject));
        subject.is_some_and(|subject| subject.path == path)
    }
}

impl Inspect {
    /// No panel has an inspector yet.
    pub fn new(tools: Tools, wake: Wake) -> Self {
        let list = move |folder: &Path, cancel: &Cancel| files_of_git(folder, &tools, cancel);
        let bell = wake.clone();
        Self {
            options: Options::default(),
            images: ImageCache::new(Arc::new(move || bell.wake())),
            focus: None,
            hands: super::hand::Hands::new(wake.clone()),
            counter: LineCounter::new(list, wake),
            open: HashMap::new(),
            nothing: Typed::default(),
            leads: Vec::new(),
            opening: None,
            strays: Vec::new(),
            readmes: HashMap::new(),
            viewing: None,
            quits: false,
            may_quit: false,
            wakes: HashMap::new(),
            deeds: Vec::new(),
        }
    }

    /// Wakes the window after `due` for what moves in the preview of the panel `id`.
    pub fn wake(&mut self, id: Id, due: Duration) {
        self.wake_for(WakeKey::new(MOVES + id), due);
    }

    fn wake_for(&mut self, key: WakeKey, due: Duration) {
        let known = self.wakes.entry(key).or_insert(due);
        *known = due.min(*known);
    }

    /// Has the window itself do something once this round is over.
    pub fn then(&mut self, deed: impl FnOnce(&mut Tx) + 'static) {
        self.deeds.push(Box::new(deed));
    }

    /// The lines of code in `folder`, once they are counted.
    pub fn counted(&self, folder: &Path) -> Option<Arc<Count>> {
        self.counter.count(folder)
    }

    /// The inspector of the panel `id`, when it is open.
    pub fn of(&self, id: Id) -> Option<&Inspector> {
        self.open.get(&id)
    }

    /// What is shown in it.
    pub fn now(&self, id: Id) -> Option<&Now> {
        self.open.get(&id)?.now.as_ref()
    }

    /// The preview in it.
    pub fn show(&self, id: Id) -> Option<&dyn Show> {
        self.now(id)?.show.as_deref()
    }

    /// The same, to change it.
    pub fn show_mut(&mut self, id: Id) -> Option<&mut dyn Show> {
        let now = self.open.get_mut(&id)?.now.as_mut()?;
        now.show.as_deref_mut()
    }

    /// What is typed in the panel `id`.
    pub fn typed(&self, id: Id) -> &Typed {
        self.open.get(&id).map_or(&self.nothing, |it| &it.typed)
    }

    /// The same, to change it.
    pub fn typed_mut(&mut self, id: Id) -> &mut Typed {
        &mut self.open.entry(id).or_default().typed
    }

    /// The preview in the panel `id` when it is a `T`.
    pub fn show_as<T: Show>(&mut self, id: Id) -> Option<&mut T> {
        self.show_mut(id)?.as_a_mut()
    }
}

impl App {
    /// Puts `show` in the place of the preview in the panel `id`.
    pub fn show_instead(&mut self, id: Id, show: Box<dyn Show>) {
        let now = self
            .inspect
            .open
            .get_mut(&id)
            .and_then(|it| it.now.as_mut());
        if let Some(now) = now {
            now.show = Some(show);
        }
    }

    /// Lets what is being read for the panel `id` go, so that it does not take the place of what
    /// is there.
    pub(super) fn stay_with_show(&mut self, id: Id) {
        if let Some(inspector) = self.inspect.open.get_mut(&id) {
            inspector.coming = None;
        }
    }

    /// Has the file shown in the panel `id` read again.
    pub fn inspect_again(&mut self, id: Id) {
        if let Some(inspector) = self.inspect.open.get_mut(&id) {
            inspector.wanted = None;
        }
    }

    /// Lends the preview in the panel `id` to `with`, and puts it back unless another came in
    /// its place.
    pub(super) fn with_show<T>(
        &mut self,
        id: Id,
        with: impl FnOnce(&mut dyn Show, &mut Self) -> T,
    ) -> Option<T> {
        let now = self.inspect.open.get_mut(&id)?.now.as_mut()?;
        let serial = now.serial;
        let mut show = now.show.take()?;
        let answer = with(show.as_mut(), self);
        let now = self
            .inspect
            .open
            .get_mut(&id)
            .and_then(|it| it.now.as_mut());
        if let Some(now) = now
            && now.serial == serial
            && now.show.is_none()
        {
            now.show = Some(show);
        }
        Some(answer)
    }

    /// Gives `command` to the preview of the panel in use.
    pub(crate) fn run_in_show(&mut self, command: Command, tx: &mut Tx) {
        let id = self.panels.active();
        self.with_show(id, |show, app| show.run(app, id, command, tx));
    }

    /// Gives a key to the preview that has the keyboard. True when it took it.
    pub(crate) fn show_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let id = self.panels.active();
        if self.inspect.focus != Some(id) {
            return false;
        }
        // Letters come by another name while Ctrl is down.
        let event = match event.key {
            Key::Command(letter) => &KeyEvent {
                key: Key::Text(letter.to_ascii_lowercase().to_string()),
                mods: event.mods,
            },
            _ => event,
        };
        self.with_show(id, |show, app| show.key(app, id, event, tx))
            .unwrap_or(false)
    }

    /// Sees that every open inspector shows what the keyboard is at. True when something is to
    /// be drawn anew.
    pub fn poll_inspect(&mut self, tx: &mut Tx) -> bool {
        let changed = self.turn_inspectors();
        self.poll_links();
        let changed = changed | self.poll_opening() | self.poll_strays() | self.poll_readmes();
        for (key, due) in self.inspect.wakes.drain() {
            tx.wake_after_key(key, due);
        }
        for deed in std::mem::take(&mut self.inspect.deeds) {
            deed(tx);
        }
        changed
    }

    fn turn_inspectors(&mut self) -> bool {
        let open: Vec<Id> = self
            .panels
            .iter()
            .filter(|panel| panel.inspector)
            .map(|panel| panel.id)
            .collect();
        let before = self.inspect.open.len();
        let closed: Vec<Id> = self.inspect.open.keys().copied().collect();
        for id in closed.into_iter().filter(|id| !open.contains(id)) {
            let gone = self.inspect.open.remove(&id);
            let show = |it: &Inspector| it.now.as_ref()?.show.as_deref().map(Show::holds_on);
            let holds_on = |it: &Inspector| show(it) == Some(true);
            self.inspect
                .strays
                .extend(gone.filter(holds_on).map(|it| (id, it)));
        }
        let mut changed = self.inspect.open.len() != before;
        if self.inspect.focus.is_some_and(|id| !open.contains(&id)) {
            self.inspect.focus = None;
        }
        for id in open {
            changed |= self.turn_to(id);
            changed |= self.take_loaded(id);
            changed |= self.grant_wish(id);
            let news = self.with_show(id, |show, app| show.poll(app, id));
            changed |= news.unwrap_or(false);
        }
        changed
    }

    /// Has the file at the keyboard read when it is not the one that is shown.
    fn turn_to(&mut self, id: Id) -> bool {
        // Behind a page there is no list, and what is being written stays until it is done.
        let hidden = self.tab_of(id).is_none_or(|tab| tab.page.is_some());
        if hidden || self.inspect.show(id).is_some_and(Show::holds_on) {
            return false;
        }
        let subject = self.subject_of(id);
        let version = subject.as_ref().map(Subject::version);
        let now = Instant::now();
        let inspector = self.inspect.open.entry(id).or_default();
        let last = inspector.wanted.as_ref().map(|(version, _)| version);
        if last == version.as_ref() {
            self.begin_to_read(id);
            return false;
        }
        let Some((subject, version)) = subject.zip(version) else {
            *inspector = Inspector::default();
            return true;
        };
        // The first one after a while is read at once, others when the keyboard rests.
        let since = inspector.wanted.as_ref().map(|(_, since)| *since);
        let hurries = since.is_some_and(|since| since.elapsed() < RESTS);
        inspector.wanted = Some((version, now));
        if let Some(shown) = &mut inspector.now
            && shown.subject.path == subject.path
            && let Some(show) = &mut shown.show
            && show.keeps_up(&subject)
        {
            shown.subject = subject;
            inspector.coming = None;
            return true;
        }
        inspector.coming = Some(Coming {
            subject,
            since: now,
            due: if hurries { now + RESTS } else { now },
            reading: None,
            cancel: Cancel::new(),
        });
        self.begin_to_read(id);
        // Nothing is different yet: the last preview stays for a moment.
        false
    }

    /// Begins to read what is to come, once the keyboard rests on it.
    fn begin_to_read(&mut self, id: Id) {
        let coming = self.inspect.of(id).and_then(|it| it.coming.as_ref());
        let Some(due) = coming
            .filter(|coming| coming.reading.is_none())
            .map(|coming| coming.due)
        else {
            return;
        };
        let left = due.saturating_duration_since(Instant::now());
        if !left.is_zero() {
            self.inspect.wake_for(SLOW, left);
            return;
        }
        let loader = self.loader();
        let coming = self.inspect.open.get_mut(&id);
        if let Some(coming) = coming.and_then(|it| it.coming.as_mut()) {
            let (subject, cancel) = (coming.subject.clone(), coming.cancel.clone());
            let read = move || loader.load(subject, &cancel);
            coming.reading = Some(self.engines.errand(read));
            self.inspect.wake_for(SLOW, STAYS);
        }
    }

    /// Takes in what was read, or says that it takes long.
    fn take_loaded(&mut self, id: Id) -> bool {
        let number = self.number();
        let Some(inspector) = self.inspect.open.get_mut(&id) else {
            return false;
        };
        let Some(coming) = &mut inspector.coming else {
            return false;
        };
        let answer = coming.reading.as_ref().map(Receiver::try_recv);
        let thumbnails = &self.engines.pictures.thumbnails;
        match answer {
            Some(Ok(loaded)) => {
                let Loaded {
                    subject,
                    mut show,
                    facts,
                } = loaded;
                let mut serial = number;
                if let Some(old) = inspector.now.take() {
                    if old.subject.path == subject.path
                        && let Some(old_show) = old.show
                    {
                        serial = old.serial;
                        show.follow(old_show);
                    } else {
                        thumbnails.show(old.serial, Vec::new());
                    }
                }
                if subject.folder && subject.real {
                    self.inspect.counter.show(&subject.path);
                }
                inspector.now = Some(Now {
                    subject,
                    serial,
                    show: Some(show),
                    facts,
                });
                inspector.coming = None;
                // It is there or it is not: nothing of it flies in.
                self.inspect.then(Tx::instant);
                true
            }
            Some(Err(TryRecvError::Disconnected)) => {
                inspector.coming = None;
                true
            }
            Some(Err(TryRecvError::Empty)) | None => {
                let since = coming.since.elapsed();
                let next = [STAYS, TAKES_LONG].into_iter().find(|due| *due > since);
                if let Some(due) = next {
                    self.inspect.wake_for(SLOW, due.saturating_sub(since));
                }
                // Drawn anew at both moments; between them nothing changes, and a frame more
                // or less costs nothing.
                since >= STAYS && since < TAKES_LONG + STAYS
            }
        }
    }

    /// Opens the inspector of the panel in use when it is not, and has the preview in it do
    /// something once it is there.
    pub(crate) fn wish_of_preview(&mut self, wish: Wish) {
        let panel = self.panels.now_mut();
        panel.inspector = true;
        let id = panel.id;
        self.inspect.open.entry(id).or_default().wish = Some(wish);
    }

    /// Does what was asked of a preview that is there now.
    fn grant_wish(&mut self, id: Id) -> bool {
        let Some(inspector) = self.inspect.open.get_mut(&id) else {
            return false;
        };
        if inspector.coming.is_some() || inspector.now.is_none() {
            return false;
        }
        let Some(wish) = inspector.wish.take() else {
            return false;
        };
        match wish {
            Wish::Find => self.find_in(id),
            Wish::Edit => self.begin_editing(id),
        }
        true
    }

    /// Turns every inspector to what it is to show. Whether all of it is there, for pictures
    /// and tests, which wait for that.
    #[cfg(any(test, feature = "pictures"))]
    pub(crate) fn inspect_settled(&mut self) -> bool {
        self.turn_inspectors();
        self.poll_opening();
        self.poll_strays();
        self.poll_readmes();
        !self.inspect_reads()
            && self.inspect.open.values_mut().all(|inspector| {
                let show = inspector.now.as_mut().and_then(|now| now.show.as_mut());
                show.is_none_or(|show| !show.is_busy())
            })
    }

    /// Whether a file is still being read for a preview, or about to be.
    #[cfg(any(test, feature = "pictures"))]
    pub(crate) fn inspect_reads(&self) -> bool {
        // What is being edited is read again only when that is over.
        let goes = |it: &Now| !it.show.as_deref().is_some_and(Show::holds_on);
        let reads = |it: &Inspector| {
            it.coming.is_some() || it.wanted.is_none() && it.now.as_ref().is_some_and(goes)
        };
        self.reads_readme()
            || self.inspect.opening.is_some()
            || self.inspect.open.values().any(reads)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Stage;

    #[test]
    fn a_preview_that_comes_late_does_not_push_out_the_editor() {
        let mut stage = Stage::new(&["notes.txt"]);
        stage.choose("notes.txt");
        stage.run(Command::ToggleInspector);
        let app = stage.app();
        let id = app.panels.active();
        // The file changed as its editor was opened, and is being read once more.
        let subject = app.subject_of(id).expect("a file is chosen");
        let (answers, reading) = std::sync::mpsc::channel();
        let now = Instant::now();
        let loaded = app.loader().load(subject.clone(), &Cancel::new());
        app.inspect.open.get_mut(&id).unwrap().coming = Some(Coming {
            subject,
            since: now,
            due: now,
            reading: Some(reading),
            cancel: Cancel::new(),
        });
        app.begin_editing(id);
        let end = now + Duration::from_secs(30);
        while !app.poll_opening() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(1));
        }
        let _ = answers.send(loaded);
        app.turn_inspectors();
        assert!(app.inspect.show(id).is_some_and(Show::holds_on));
    }

    /// However long the disk takes for it.
    #[test]
    fn the_preview_comes_back_after_an_edit() {
        let mut stage = Stage::new(&["notes.txt"]);
        stage.choose("notes.txt");
        stage.press("shift f4");
        let app = stage.app();
        let id = app.panels.active();
        app.stop_editing(id);
        app.turn_inspectors();
        app.turn_inspectors();
        let begun = |app: &App| app.inspect.open[&id].coming.as_ref().map(|it| it.since);
        let first = begun(app);
        // It is there, or still the same one is being read.
        app.turn_inspectors();
        assert!(begun(app).is_none() || begun(app) == first);
        assert!(app.inspect.open[&id].wanted.is_some());
    }
}
