//! Everything that works away from the window: reading, watching, adding up, copying.
//!
//! Each engine keeps its own threads and says that it has something new through one [`Wake`];
//! the window then asks each of them. Nothing here blocks the window, and only a new dialog waits a
//! moment nobody notices.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Condvar, OnceLock};
use std::time::Duration;

use maia_base::Wake;
use maia_base::tool::Tools;
use maia_base::work::{Cancel, Pool, lock};
use maia_desktop::appearance;
use maia_desktop::devices::Devices;
use maia_desktop::drives::Drives;
use maia_desktop::mime::{Catalogue, Launcher};
use maia_desktop::network::Network;
use maia_desktop::place::{Display, Folders, Kernel, Session};
use maia_desktop::program::Program;
use maia_fs::filled::filled;
use maia_fs::learn::Learned;
use maia_fs::mounts::DriveKinds;
use maia_fs::origin::{Origin, origins};
use maia_fs::stats::Totals;
use maia_fs::tags::Tags;
use maia_fs::watch::Watch;
use maia_media::colours::ColourOrder;
use maia_media::facts::Facts as Insides;
use maia_ops::archive::Archives;
use maia_ops::{Engine, Trash};
use rune::Waker;

use crate::inside;
use crate::inspect::pictures::Pictures;
use crate::kinds::Kinds;
use crate::knowledge::Knowledge;
use crate::places::volumes::Rooms;
use crate::tab::{ReadArchive, Workshop};
use crate::writes::{Writes, Written};

/// Wakes the window once there is one. Engines start before it does.
#[derive(Clone, Default)]
pub struct Bell(Arc<OnceLock<Waker>>);

impl Bell {
    /// The window is there: it is woken from now on, and at once for what came before.
    pub fn hang(&self, waker: Waker) {
        waker();
        // Set twice only by a window that opens twice, and that keeps its first.
        let _ = self.0.set(waker);
    }

    /// What engines call.
    pub fn wake(&self) -> Wake {
        let waker = Arc::clone(&self.0);
        Wake::new(move || {
            if let Some(waker) = waker.get() {
                waker();
            }
        })
    }
}

/// The errands sent since the last frame, as many as are not back yet.
#[derive(Default)]
struct Sent {
    out: Mutex<usize>,
    back: Condvar,
}

/// An errand on its way. It is back when it is done, and when it never comes to be done.
struct OnItsWay(Arc<Sent>);

impl OnItsWay {
    fn of(sent: &Arc<Sent>) -> Self {
        *lock(&sent.out) += 1;
        Self(Arc::clone(sent))
    }
}

impl Drop for OnItsWay {
    fn drop(&mut self) {
        *lock(&self.0.out) -= 1;
        self.0.back.notify_all();
    }
}

/// How long the window waits for what a new dialog asked for. Nobody notices it, and it is enough
/// to read a few files.
pub(crate) const MOMENT: Duration = Duration::from_millis(12);

/// Where the engines work. Tests give them a place of their own.
#[derive(Clone, Debug)]
pub struct Surroundings {
    /// The person's folders.
    pub folders: Folders,
    /// The desktop.
    pub session: Session,
    /// Where the kernel tells of devices.
    pub kernel: Kernel,
    /// Other programs.
    pub tools: Tools,
    /// What runs in the terminal.
    pub shell: maia_term::Program,
    /// The person's trash.
    pub bin: Trash,
    /// The folder where programs keep what they can fetch or work out again.
    pub cache: PathBuf,
    /// Maia's own in there.
    pub ours: PathBuf,
    /// The folder of small pictures, shared with other programs where the system has them so.
    pub thumbnails: PathBuf,
    /// The folder of Maia's settings.
    pub config: PathBuf,
    /// The one for what it remembers for the person: bookmarks, tags, views.
    pub data: PathBuf,
    /// The one for how things were when it was closed.
    pub state: PathBuf,
    /// Where the system is, which says there what it is.
    pub system: PathBuf,
    /// Maia itself, to open more windows and to install it; `None` when it cannot be told.
    pub program: Option<Program>,
}

impl Surroundings {
    /// Those of the person who started Maia.
    pub fn real() -> Self {
        Self {
            folders: Folders::user(),
            session: Session::current(),
            kernel: Kernel::system(),
            tools: Tools::system(),
            shell: maia_term::Program::shell(),
            bin: Trash::system(),
            cache: maia_base::paths::cache_home(),
            ours: maia_base::paths::cache_dir(),
            thumbnails: maia_base::paths::thumbnails(),
            config: maia_base::paths::config_dir(),
            data: maia_base::paths::data_dir(),
            state: maia_base::paths::state_dir(),
            system: PathBuf::from("/"),
            program: Program::running().ok(),
        }
    }
}

impl Surroundings {
    /// Whether anything of Maia's is on this disk already.
    pub fn is_known(&self) -> bool {
        let settings = self.config.join(maia_config::Settings::FILE);
        settings.exists() || self.data.join(maia_config::Saved::FILE).exists()
    }
}

/// Errands at once. Some may wait for a share that does not answer, and the rest go on.
const ERRANDS: usize = 8;
/// Long ones at once.
const LONG: usize = 6;
/// Things written at once.
const WRITERS: usize = 4;
/// Previews that are read at once. Going down a list leaves some that cannot be stopped.
const PREVIEWS: usize = 3;

/// The engines of one window.
pub struct Engines {
    /// Wakes the window.
    pub bell: Bell,
    /// Threads for what tabs need.
    pub shop: Workshop,
    /// Threads for all else that takes a moment.
    pub errands: Arc<Pool>,
    /// Threads for work that reads whole files or waits for others, so that nothing short waits
    /// for it.
    pub long: Arc<Pool>,
    /// Threads that read what is previewed, the latest first.
    previews: Pool,
    /// Threads for what is written for the person, which waits for nothing that is read.
    pub writers: Pool,
    /// What they are at.
    pub writes: Writes,
    /// The thread that writes what Maia keeps, one after the other.
    keeper: Pool,
    sent: Arc<Sent>,
    /// Where they work.
    pub around: Surroundings,
    /// Hears of changes in the folders on screen.
    pub watch: Watch,
    /// What kind of drive a folder is on.
    pub drives: DriveKinds,
    /// What folders hold.
    pub totals: Totals,
    /// The tags on files.
    pub tags: Arc<Tags>,
    /// Where downloads came from.
    pub origins: Arc<Learned<Origin>>,
    /// Which folders have something in them, for icons that show it.
    pub filled: Learned<()>,
    /// Types of files and the programs that open them.
    pub catalogue: Arc<Catalogue>,
    /// Starts programs.
    pub launcher: Arc<Launcher>,
    /// Whether the desktop is dark; nothing where nothing is shown.
    pub appearance: Option<appearance::Watch>,
    /// What is in archives.
    pub archives: Archives,
    /// The small pictures and icons of files.
    pub pictures: Pictures,
    /// Changes files.
    pub ops: Engine,
    /// Mounts drives, ejects and formats them.
    pub disks: Drives,
    /// Opens phones and what is on servers.
    pub network: Network,
    /// Hears of drives, phones and shares that come and go.
    pub devices: Devices,
    /// How full drives are.
    pub rooms: Rooms,
    /// What lists ask of all these.
    pub knowledge: Arc<Knowledge>,
}

impl Engines {
    /// Engines that work in `around`.
    pub fn new(around: Surroundings) -> Self {
        let bell = Bell::default();
        let wake = bell.wake();
        let totals = Totals::new(wake.clone());
        let drives = DriveKinds::new(wake.clone());
        let tags = Arc::new(Tags::new(wake.clone()));
        let origins = Arc::new(origins(wake.clone()));
        let Surroundings {
            folders,
            session,
            tools,
            bin,
            ours,
            ..
        } = around.clone();
        let catalogue = Arc::new(Catalogue::new(
            folders.clone(),
            session.clone(),
            tools.clone(),
        ));
        let pictures = Pictures::new(&around, &catalogue, &wake);
        let insides = Arc::new(Insides::new(&tools, ours.join("facts"), wake.clone()));
        let colours = ColourOrder::new(
            Arc::clone(&pictures.maker),
            &tools,
            ours.join("colours"),
            wake.clone(),
        );
        let knowledge = Arc::new(Knowledge {
            totals: totals.known(),
            drives: drives.clone(),
            settings: Mutex::default(),
            tags: Arc::clone(&tags),
            origins: Arc::clone(&origins),
            catalogue: Arc::clone(&catalogue),
            kinds: Kinds::new(wake.clone()),
            insides,
            colours,
            rooms: Arc::default(),
            trashed: Arc::default(),
            trash_reads: AtomicU64::default(),
        });
        let launcher = Arc::new(Launcher::new(
            Arc::clone(&catalogue),
            folders.clone(),
            session,
            tools.clone(),
        ));
        let bus = around.session.bus.clone();
        let kernel = &around.kernel;
        let disks = Drives::new(tools.clone(), around.session.system_bus.clone(), kernel);
        let network = Network::new(tools.clone(), &folders, kernel);
        let devices = Devices::start(
            disks.clone(),
            network.clone(),
            kernel,
            bus.clone(),
            wake.clone(),
        );
        let ops = Engine::new(bin, tools, wake.clone());
        let is_shown = around.session.display != Display::None;
        let appearance =
            is_shown.then(|| appearance::Watch::start(bus, folders.clone(), wake.clone()));
        Self {
            // The same that jobs use, so that a password is asked for once.
            archives: ops.archives().clone(),
            appearance,
            shop: Workshop {
                pool: Arc::new(Pool::new("lists", 4)),
                wake: wake.clone(),
            },
            errands: Arc::new(Pool::new("errands", ERRANDS)),
            long: Arc::new(Pool::new("long errands", LONG)),
            previews: Pool::new("previews", PREVIEWS),
            writers: Pool::new("writers", WRITERS),
            writes: Writes::default(),
            keeper: Pool::new("keeper", 1),
            sent: Arc::default(),
            around,
            watch: Watch::new(wake.clone()),
            drives,
            totals,
            tags,
            origins,
            filled: filled(wake.clone()),
            catalogue,
            launcher,
            disks,
            network,
            devices,
            rooms: Rooms::new(wake),
            ops,
            pictures,
            knowledge,
            bell,
        }
    }

    /// How tabs read what is in archives.
    pub fn read_archive(&self) -> ReadArchive {
        inside::reader(self.archives.clone(), self.totals.known())
    }

    /// Reads which programs open what, and what changed of that since: when a window opens, so
    /// that the first menu does not wait for it, and with every menu for the next one.
    pub fn learn_programs(&self) {
        let catalogue = Arc::clone(&self.catalogue);
        self.errands.run(move || {
            catalogue.refresh();
        });
    }

    /// Runs `work` on another thread and wakes the window when it is done. What reads whole files
    /// or waits for others is a [`long_errand`](Self::long_errand).
    pub fn errand<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Receiver<T> {
        let (work, answer) = self.answered(work, ());
        self.errands.run(work);
        answer
    }

    /// The same for what may take long: it never keeps a dialog or a file from opening.
    pub fn long_errand<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Receiver<T> {
        let (work, answer) = self.answered(work, ());
        self.long.run(work);
        answer
    }

    /// The same for what is written of Maia's own, which waits for nothing else.
    pub fn keep<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Receiver<T> {
        let (work, answer) = self.answered(work, ());
        self.keeper.run(work);
        answer
    }

    /// The same for what is written for the person and is no job. The window waits for it before
    /// it closes, and says that it is `doing` this: "Saving “notes.txt”".
    pub fn write<T: Send + 'static>(
        &self,
        doing: String,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Written<T> {
        let (writer, reader) = self.writes.begin(doing);
        let (work, answer) = self.answered(work, writer);
        self.writers.run(work);
        Written::new(answer, reader)
    }

    /// The same for what is looked at now. It goes before what was asked for earlier, and is not
    /// begun once `cancel` says so.
    pub fn preview<T: Send + 'static>(
        &self,
        cancel: Cancel,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Receiver<T> {
        let (work, answer) = self.answered(work, ());
        self.previews.run_first(move || {
            if !cancel.is_cancelled() {
                work();
            }
        });
        answer
    }

    /// `work` as a job whose answer is waited for, and which wakes the window when it is there.
    /// `held` is let go of between the two.
    fn answered<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        held: impl Send + 'static,
    ) -> (impl FnOnce() + Send + 'static, Receiver<T>) {
        let (send, answer) = channel();
        let (wake, on_its_way) = (self.bell.wake(), OnItsWay::of(&self.sent));
        let job = move || {
            // The window may wait for the end of it, whoever wants the answer.
            let _ = send.send(work());
            drop(held);
            wake.wake();
            drop(on_its_way);
        };
        (job, answer)
    }

    /// Forgets the errands sent since the last call, once for every frame. With `waits` a moment
    /// is given to them first: what a new dialog asked for is then in its first picture, and does
    /// not make it grow in its second.
    pub fn end_errands(&mut self, waits: bool) {
        let sent = std::mem::take(&mut self.sent);
        if waits {
            // Whether they are back or not, what there is is shown now.
            let _ = (sent.back).wait_timeout_while(lock(&sent.out), MOMENT, |out| *out > 0);
        }
    }
}
