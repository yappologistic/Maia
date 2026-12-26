//! Who says that a device came or went. Nothing is asked over and over: the kernel says when a
//! device comes or goes and when something is mounted, and GVFS says it of its own places.

use std::fs::File;
use std::io::{PipeReader, PipeWriter, Read, Write};
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use maia_base::work::{self, lock};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::net::{
    AddressFamily, RecvFlags, SocketFlags, SocketType, bind, netlink, recv, socket_with,
};

use super::dbus::{Bus, Voice};
use crate::place::Kernel;

/// A device that is plugged in brings many messages; they are waited out for this long.
const SETTLED: Duration = Duration::from_millis(250);
/// But never longer than this.
const LONGEST: Duration = Duration::from_secs(2);
/// Where the kernel does not say what comes and goes, it is looked for this often.
const WITHOUT_NEWS: Duration = Duration::from_secs(5);

/// Asks for another look.
#[derive(Debug)]
pub(crate) struct Nudge {
    writer: PipeWriter,
    gvfs: Arc<Gvfs>,
}

/// The thread that listens to GVFS.
#[derive(Debug, Default)]
struct Gvfs {
    is_over: AtomicBool,
    /// The connection it listens on.
    voice: Mutex<Option<Voice>>,
}

impl Nudge {
    pub(crate) fn nudge(&self) {
        let _ = (&self.writer).write_all(b".");
    }

    /// The last look is over once this was called.
    pub(crate) fn end(self) {
        self.gvfs.is_over.store(true, Ordering::Relaxed);
        if let Some(voice) = lock(&self.gvfs.voice).take() {
            voice.close();
        }
        self.nudge();
    }
}

/// Who says that something changed.
#[derive(Debug)]
pub(crate) struct News {
    nudges: PipeReader,
    /// Has something urgent whenever a mount comes or goes.
    mounts: Option<File>,
    kernel: Option<OwnedFd>,
}

impl News {
    /// Begins to listen; `None` when that cannot be. `session` is the address of the session bus.
    pub(crate) fn listen(kernel: &Kernel, session: Option<String>) -> Option<(Self, Nudge)> {
        let (nudges, writer) = std::io::pipe().ok()?;
        let gvfs = Arc::new(Gvfs::default());
        if let (Some(session), Ok(writer)) = (session, writer.try_clone()) {
            let gvfs = Arc::clone(&gvfs);
            work::start("devices of GVFS", move || listen(&gvfs, &session, writer));
        }
        let news = Self {
            nudges,
            mounts: File::open(&kernel.mounts).ok(),
            kernel: messages(),
        };
        Some((news, Nudge { writer, gvfs }))
    }

    /// Waits until something changed and all is calm again.
    pub(crate) fn wait(&mut self) {
        let patience = self.kernel.is_none().then_some(WITHOUT_NEWS);
        let begun = Instant::now();
        while !self.has_news(patience) {
            if patience.is_some_and(|patience| begun.elapsed() >= patience) {
                return;
            }
        }
        let until = Instant::now() + LONGEST;
        let mut calm_since = Instant::now();
        while calm_since.elapsed() < SETTLED && Instant::now() < until {
            if self.has_news(Some(SETTLED.saturating_sub(calm_since.elapsed()))) {
                calm_since = Instant::now();
            }
        }
    }

    /// Whether something about devices is said within `patience`. Returns early at times.
    fn has_news(&mut self, patience: Option<Duration>) -> bool {
        let mut waiting = vec![PollFd::new(&self.nudges, PollFlags::IN)];
        // Only one that is there is waited for; which one it was is asked below.
        waiting.extend(
            self.mounts
                .iter()
                .map(|mounts| PollFd::new(mounts, PollFlags::PRI)),
        );
        waiting.extend(
            self.kernel
                .iter()
                .map(|kernel| PollFd::new(kernel, PollFlags::IN)),
        );
        let timeout = patience.and_then(|patience| Timespec::try_from(patience).ok());
        if poll(&mut waiting, timeout.as_ref()).is_err() {
            return false;
        }
        let ready: Vec<bool> = waiting
            .iter()
            .map(|source| !source.revents().is_empty())
            .collect();
        let has = |at: usize| ready.get(at) == Some(&true);
        let (nudged, mounted) = (has(0), self.mounts.is_some() && has(1));
        if nudged && !matches!(self.nudges.read(&mut [0; 64]), Ok(count) if count > 0) {
            // Everyone who could say something is gone, and so is the reason to look.
            std::thread::sleep(SETTLED);
        }
        let mut is_news = nudged || mounted;
        let mut message = [0; 8192];
        while let Some(kernel) = &self.kernel {
            match recv(kernel, &mut message, RecvFlags::DONTWAIT) {
                Ok((_, count)) => {
                    is_news |= is_about_devices(message.get(..count).unwrap_or(&message));
                }
                // Too many came at once, and some are lost.
                Err(rustix::io::Errno::NOBUFS) => is_news = true,
                Err(_) => break,
            }
        }
        is_news
    }
}

/// Nudges at each signal of GVFS, until the connection is closed.
fn listen(gvfs: &Gvfs, session: &str, mut nudge: PipeWriter) {
    /// A share that is mounted, and a volume or a mount that a phone or a camera brings.
    const SIGNALS: [&str; 2] = [
        "org.gtk.vfs.MountTracker",
        "org.gtk.Private.RemoteVolumeMonitor",
    ];
    let Ok(mut bus) = Bus::connect(session) else {
        return;
    };
    *lock(&gvfs.voice) = Some(bus.voice());
    let rules = SIGNALS.map(|name| format!("type='signal',interface='{name}'"));
    if rules.iter().any(|rule| bus.listen(rule).is_err()) {
        return;
    }
    // What changed before the rules were there is looked for once.
    let _ = nudge.write_all(b".");
    while !gvfs.is_over.load(Ordering::Relaxed) {
        let Ok(message) = bus.receive(None) else {
            return;
        };
        let is_news = |interface: &str| SIGNALS.contains(&interface);
        if message.is_some_and(|message| is_news(&message.interface))
            && nudge.write_all(b".").is_err()
        {
            return;
        }
    }
}

/// The kernel's messages about devices, and those of udev, which knows labels and comes later.
fn messages() -> Option<OwnedFd> {
    let flags = SocketFlags::CLOEXEC | SocketFlags::NONBLOCK;
    let kind = Some(netlink::KOBJECT_UEVENT);
    let socket = socket_with(AddressFamily::NETLINK, SocketType::DGRAM, flags, kind).ok()?;
    bind(&socket, &netlink::SocketAddrNetlink::new(0, 1 | 2)).ok()?;
    Some(socket)
}

/// Whether such a message is about a disk or something on a cable. A battery sends one every
/// few seconds.
fn is_about_devices(message: &[u8]) -> bool {
    let mut parts = message.split(|&byte| byte == 0);
    parts.any(|part| matches!(part, b"SUBSYSTEM=block" | b"SUBSYSTEM=usb"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::Devices;
    use crate::drives::Drives;
    use crate::network::Network;
    use crate::sys::linux::dbus::Message;
    use crate::sys::linux::dbus::testing::PrivateBus;
    use crate::sys::testing::{calls, stand_in};
    use crate::testing::{folder, put, until};
    use maia_base::Wake;
    use maia_base::tool::Tools;

    #[test]
    fn only_messages_about_devices_count() {
        let kernel = b"add@/devices/x\0ACTION=add\0SUBSYSTEM=block\0DEVNAME=sdb\0";
        assert!(is_about_devices(kernel));
        assert!(is_about_devices(b"libudev\0\xfe\xed\0\0SUBSYSTEM=usb\0"));
        assert!(!is_about_devices(
            b"change@/x\0SUBSYSTEM=power_supply\0NAME=SUBSYSTEM=block\0"
        ));
        assert!(!is_about_devices(b""));
    }

    #[test]
    fn a_change_is_seen_once_it_is_told_of() {
        let at = folder("devices");
        let row =
            |device: &str| format!("PATH=\"{device}\" PKNAME=\"\" SIZE=\"8\" TYPE=\"disk\"\n");
        put(&at.join("rows"), row("/dev/sda"));
        stand_in(&at, "lsblk", "cat \"$D/rows\"");
        let bus = PrivateBus::start(&at);
        let tools = Tools::stand_ins(&at);
        let folders = crate::place::Folders {
            home: at.clone(),
            config: at.clone(),
            config_dirs: vec![],
            data: at.clone(),
            data_dirs: vec![],
            state: at.clone(),
            bin: at.clone(),
            runtime: None,
        };
        let session = bus.as_ref().map(|bus| bus.address.clone());
        let kernel = Kernel::stand_in(&at);
        let devices = Devices::start(
            Drives::new(tools.clone(), String::new(), &kernel),
            Network::new(tools, &folders, &kernel),
            &kernel,
            session,
            Wake::none(),
        );
        let count = || devices.now().drives.len();
        until("the first look", || count() == 1);
        // Until the last nudge of the start is over.
        std::thread::sleep(SETTLED * 3);
        calls(&at);
        put(&at.join("rows"), row("/dev/sda") + &row("/dev/sdb"));
        std::thread::sleep(SETTLED * 2);
        assert!(
            count() == 1 && calls(&at).is_empty(),
            "nothing is asked without a reason"
        );
        devices.look_again();
        until("the next look", || count() == 2);
        if let Some(bus) = &bus {
            put(&at.join("rows"), row("/dev/sda"));
            let signal = Message::signal(
                "/org/gtk/vfs/mounttracker",
                "org.gtk.vfs.MountTracker",
                "Mounted",
            );
            bus.connect().send(&signal).unwrap();
            until("GVFS is heard", || count() == 1);
        }
        let state = Arc::downgrade(&devices.nudge.as_ref().unwrap().gvfs);
        drop(devices);
        until("the threads end", || state.strong_count() == 0);
    }
}
