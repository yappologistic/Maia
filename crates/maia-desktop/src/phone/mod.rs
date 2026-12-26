//! Sending files to a phone: for five minutes the selection can be fetched over the local
//! network, from an address that the phone's camera reads off a QR code.
//!
//! A small server listens on this computer's address in the local network, nowhere else, and
//! answers only computers of that network that know the address, which has 128 random bits in
//! it. One file is served as it is; for several there is a page of links. A folder goes as a
//! zip that bsdtar writes straight into the connection. The server ends with the [`Sharing`],
//! when its time is over, or with Maia.

mod address;
mod bundle;
mod firewall;
mod http;
pub mod qr;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::tool::Tools;
use maia_base::work::{self, lock};
use rustix::event::{PollFd, PollFlags, poll};

/// How long the selection can be fetched.
pub const SPAN: Duration = Duration::from_secs(300);
/// Tried first, and the same every time, so that a firewall has to be told only once.
const PORT: u16 = 47250;
/// Connections answered at once. A phone opens a few; more are turned away.
const AT_ONCE: usize = 8;
/// Devices whose downloads are counted for the window.
const MOST_DEVICES: usize = 32;

/// Something to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Where it is.
    pub path: PathBuf,
    /// Whether it is a folder, which is sent as a zip.
    pub folder: bool,
    /// The bytes of a file, for the page. What is sent is what is there then.
    pub size: u64,
}

impl Item {
    /// The name the phone saves it under.
    pub fn saved_name(&self) -> String {
        let name = self.path.file_name().unwrap_or(self.path.as_os_str());
        let name = name.to_string_lossy();
        if self.folder {
            format!("{name}.zip")
        } else {
            name.into_owned()
        }
    }
}

/// Takes the place and the camera out of pictures. It is called on threads of the server.
pub trait Cleaner: Send + Sync {
    /// Whether a file of this name may hold them.
    fn applies(&self, path: &Path) -> bool;
    /// The bytes of the file without them, or why that cannot be. Such a file is not sent.
    fn clean(&self, path: &Path) -> Result<Vec<u8>, String>;
}

/// What is shared, and with what help.
#[derive(Clone)]
pub struct Offer {
    /// The files and folders. Folders need bsdtar: see [`can_zip`].
    pub items: Vec<Item>,
    /// Whether pictures go without their place, to begin with.
    pub clean: bool,
    /// Does that.
    pub cleaner: Arc<dyn Cleaner>,
    /// Finds bsdtar and the firewall's program.
    pub tools: Tools,
    /// A folder for cleaned copies while a folder of pictures is packed. They are deleted.
    pub temporary: PathBuf,
}

impl fmt::Debug for Offer {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("Offer")
            .field("items", &self.items)
            .finish_non_exhaustive()
    }
}

/// Whether folders can be sent here.
pub fn can_zip(tools: &Tools) -> bool {
    tools.have("bsdtar")
}

/// What the window shows of a [`Sharing`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// The address to open on the phone, once there is one, or why there is none.
    pub address: Option<Result<String, String>>,
    /// Each device that fetched something, and how many of the items it has whole.
    pub taken: Vec<(IpAddr, usize)>,
    /// The command that lets phones through the firewall, while that turns them away.
    pub blocked: Option<String>,
    /// Nothing can be fetched any more.
    pub over: bool,
}

/// What the server and the window share.
struct State {
    offer: Offer,
    clean: AtomicBool,
    /// The window is closed.
    stop: AtomicBool,
    status: Mutex<Status>,
    taken: Mutex<BTreeMap<IpAddr, BTreeSet<usize>>>,
    connections: AtomicUsize,
    ends: Instant,
    wake: Wake,
}

impl State {
    fn is_over(&self) -> bool {
        self.stop.load(Ordering::Relaxed) || Instant::now() >= self.ends
    }

    fn change(&self, change: impl FnOnce(&mut Status)) {
        change(&mut lock(&self.status));
        self.wake.wake();
    }

    fn took(&self, device: IpAddr, item: usize) {
        let mut taken = lock(&self.taken);
        if taken.len() < MOST_DEVICES || taken.contains_key(&device) {
            taken.entry(device).or_default().insert(item);
        }
        let counts = taken
            .iter()
            .map(|(device, items)| (*device, items.len()))
            .collect();
        drop(taken);
        self.change(|status| status.taken = counts);
    }
}

/// Files that can be fetched, until this is dropped.
pub struct Sharing(Arc<State>);

impl fmt::Debug for Sharing {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_tuple("Sharing").field(&self.status()).finish()
    }
}

impl Drop for Sharing {
    fn drop(&mut self) {
        self.0.stop.store(true, Ordering::Relaxed);
    }
}

impl Sharing {
    /// Begins to share `offer`. `wake` is called when the status changed.
    pub fn start(offer: Offer, wake: Wake) -> Self {
        Self::on(
            offer,
            wake,
            |_| address::own(&maia_base::network::addresses()),
            PORT,
        )
    }

    fn on(
        offer: Offer,
        wake: Wake,
        address: impl FnOnce(&State) -> Option<Ipv4Addr> + Send + 'static,
        port: u16,
    ) -> Self {
        let state = Arc::new(State {
            clean: AtomicBool::new(offer.clean),
            offer,
            stop: AtomicBool::new(false),
            status: Mutex::default(),
            taken: Mutex::default(),
            connections: AtomicUsize::new(0),
            ends: Instant::now() + SPAN,
            wake,
        });
        let server = Arc::clone(&state);
        let started = work::start("phone", move || {
            let address = address(&server);
            if let Err(words) = listen(&server, address, port) {
                server.change(|status| status.address = Some(Err(words)));
            }
            server.change(|status| status.over = true);
        });
        if started.is_none() {
            let words = "The system starts no more threads";
            state.change(|status| status.address = Some(Err(words.into())));
        }
        Self(state)
    }

    /// How it stands.
    pub fn status(&self) -> Status {
        lock(&self.0.status).clone()
    }

    /// How long it goes on.
    pub fn left(&self) -> Duration {
        self.0.ends.saturating_duration_since(Instant::now())
    }

    /// Whether pictures go without their place, from the next download on.
    pub fn set_clean(&self, clean: bool) {
        self.0.clean.store(clean, Ordering::Relaxed);
    }
}

/// Answers connections until it is over.
fn listen(state: &Arc<State>, address: Option<Ipv4Addr>, port: u16) -> Result<(), String> {
    /// While a firewall is in the way it is asked again this often: the person may be letting
    /// phones in right now.
    const ASK_AGAIN: Duration = Duration::from_secs(2);
    let own = address.ok_or(
        "This computer is on no local network: join the phone's Wi-Fi network or plug in a cable.",
    )?;
    let secret = address::secret().ok_or("Couldn't make a private address")?;
    let could_not = |error: std::io::Error| format!("Couldn't listen on {own}: {error}");
    let listener = TcpListener::bind((own, port))
        .or_else(|_| TcpListener::bind((own, 0)))
        .map_err(could_not)?;
    listener.set_nonblocking(true).map_err(could_not)?;
    let port = listener.local_addr().map_err(could_not)?.port();
    let site = Arc::new(http::Site {
        host: format!("{own}:{port}"),
        secret,
    });
    let blocked = || firewall::in_the_way(&state.offer.tools, Path::new("/etc"), port);
    state.change(|status| status.address = Some(Ok(site.address())));
    let command = blocked();
    let mut is_blocked = command.is_some();
    state.change(|status| status.blocked = command);
    let mut asked = Instant::now();
    while !state.is_over() {
        if is_blocked && asked.elapsed() >= ASK_AGAIN {
            is_blocked = blocked().is_some();
            asked = Instant::now();
            if !is_blocked {
                state.change(|status| status.blocked = None);
            }
        }
        // Wakes up now and then to see whether the window was closed.
        let timeout = rustix::event::Timespec {
            tv_sec: 0,
            tv_nsec: 250_000_000,
        };
        let mut waiting = [PollFd::new(&listener, PollFlags::IN)];
        if !matches!(poll(&mut waiting, Some(&timeout)), Ok(ready) if ready > 0) {
            continue;
        }
        match listener.accept() {
            Ok((stream, SocketAddr::V4(peer))) if address::is_near(*peer.ip(), own) => {
                answer(state, &site, stream, IpAddr::V4(*peer.ip()));
            }
            Ok(_) => {}
            // Out of files, for instance: that passes.
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    Ok(())
}

/// Counts a connection while it is there, also when its thread fails.
struct Counted(Arc<State>);

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.connections.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Answers one connection on a thread of its own, or turns it away when there are too many.
fn answer(state: &Arc<State>, site: &Arc<http::Site>, stream: TcpStream, device: IpAddr) {
    let before = state.connections.fetch_add(1, Ordering::Relaxed);
    let counted = Counted(Arc::clone(state));
    if before >= AT_ONCE {
        return;
    }
    let site = Arc::clone(site);
    work::start("phone answer", move || {
        let state = &counted.0;
        // A phone that went out of reach says nothing any more.
        let ready = stream.set_nonblocking(false).is_ok()
            && stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .is_ok()
            && stream
                .set_write_timeout(Some(Duration::from_secs(30)))
                .is_ok();
        if !ready {
            return;
        }
        let answer = http::Answer {
            site: &site,
            offer: &state.offer,
            clean: state.clean.load(Ordering::Relaxed),
            is_over: &|| state.is_over(),
        };
        if let Some(item) = answer.serve(&mut &stream, &mut &stream) {
            state.took(device, item);
        }
        let _ = stream.shutdown(std::net::Shutdown::Write);
        // Closing with something unread would throw away what the phone has not read yet.
        let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
        http::drain(&mut &stream);
    });
}
