//! Takes away from a program what it has no use for, before it starts: the network, new rights, and
//! writing anywhere but where its result goes. A film or a document made to take over the program
//! that opens it finds nobody to talk to and nothing to change.
//!
//! Two things of the kernel do it, both without any rights of our own. A seccomp filter refuses to
//! open sockets; Landlock (Linux 5.19 and later) refuses to write outside of the folders given. On a
//! kernel without one of them the other still holds.

use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

use super::super::Sockets;

// The ways to change files that Landlock knows, by the version that brought them.
const WRITE_FILE: u64 = 1 << 1;
const REMOVE_AND_MAKE: u64 = 0x1ff0;
const MOVE_BETWEEN_FOLDERS: u64 = 1 << 13;
const TRUNCATE: u64 = 1 << 14;
/// Sockets with a name but no path that programs outside made, from version 6.
const SCOPE_ABSTRACT_SOCKET: u64 = 1;
/// Signals to programs outside, from version 6.
const SCOPE_SIGNAL: u64 = 1 << 1;
const RULE_PATH_BENEATH: libc::c_int = 1;
const ASK_VERSION: libc::c_uint = 1;

#[repr(C)]
struct Ruleset {
    files: u64,
    ports: u64,
    scoped: u64,
}

#[repr(C, packed)]
struct Beneath {
    allowed: u64,
    folder: libc::c_int,
}

/// The version of Landlock that the kernel has; below 1 without one.
fn version() -> libc::c_long {
    let none = std::ptr::null::<Ruleset>();
    // SAFETY: asking for the version takes no structure, as its size of 0 says.
    unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            none,
            0_usize,
            ASK_VERSION,
        )
    }
}

/// Rules that let everything be read and only `writable` be changed, or `None` where the kernel
/// has no Landlock.
fn landlock(writable: &[&Path]) -> io::Result<Option<OwnedFd>> {
    let version = version();
    // The first version refused every move from one folder to another, even where both may change.
    if version < 2 {
        return Ok(None);
    }
    let mut files = WRITE_FILE | REMOVE_AND_MAKE | MOVE_BETWEEN_FOLDERS;
    if version >= 3 {
        files |= TRUNCATE;
    }
    let ruleset = Ruleset {
        files,
        ports: 0,
        scoped: if version >= 6 {
            SCOPE_ABSTRACT_SOCKET | SCOPE_SIGNAL
        } else {
            0
        },
    };
    // An older kernel takes the fields it knows and wants no more than those.
    let size = match version {
        ..=3 => 8_usize,
        4..=5 => 16,
        _ => 24,
    };
    // SAFETY: `ruleset` lives through the call and is at least `size` bytes long.
    let made = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            &raw const ruleset,
            size,
            0_u32,
        )
    };
    let made = libc::c_int::try_from(made).unwrap_or(-1);
    if made < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the kernel just gave us this descriptor, and nobody else has it.
    let rules = unsafe { OwnedFd::from_raw_fd(made) };
    // Everything writes to /dev/null, and some to a terminal or shared memory.
    for folder in writable.iter().copied().chain([Path::new("/dev")]) {
        let folder: File = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_CLOEXEC | libc::O_DIRECTORY)
            .open(folder)?;
        let beneath = Beneath {
            allowed: files,
            folder: folder.as_raw_fd(),
        };
        // SAFETY: both descriptors are open and `beneath` lives through the call.
        let added = unsafe {
            libc::syscall(
                libc::SYS_landlock_add_rule,
                rules.as_raw_fd(),
                RULE_PATH_BENEATH,
                &raw const beneath,
                0_u32,
            )
        };
        if added != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(Some(rules))
}

/// What the kernel calls the processor this is built for. Others get no filter: a wrong one would
/// refuse everything.
const PROCESSOR: Option<u32> = if cfg!(target_arch = "x86_64") {
    Some(0xc000_003e)
} else if cfg!(target_arch = "aarch64") {
    Some(0xc000_00b7)
} else if cfg!(target_arch = "riscv64") {
    Some(0xc000_00f3)
} else {
    None
};

/// How many instructions the filter has.
const LENGTH: usize = 13;

const fn step(code: u32, value: u32, when_true: u8, when_false: u8) -> libc::sock_filter {
    libc::sock_filter {
        code: code as u16,
        jt: when_true,
        jf: when_false,
        k: value,
    }
}

/// The filter: sockets of the families that are not allowed, and the calls that get round it, are
/// refused as something that is not permitted. Everything else goes through.
fn filter(processor: u32, sockets: Sockets) -> [libc::sock_filter; LENGTH] {
    const LOAD: u32 = libc::BPF_LD | libc::BPF_W | libc::BPF_ABS;
    const IS: u32 = libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K;
    const AT_LEAST: u32 = libc::BPF_JMP | libc::BPF_JGE | libc::BPF_K;
    const ANSWER: u32 = libc::BPF_RET | libc::BPF_K;
    const NUMBER: u32 = 0;
    const ARCH: u32 = 4;
    const FIRST_ARGUMENT: u32 = 16;
    const REFUSE: u32 = libc::SECCOMP_RET_ERRNO | libc::EACCES as u32;
    // No family and no call has this number.
    const NOTHING: u32 = u32::MAX;
    let local = match sockets {
        Sockets::Own | Sockets::Local => libc::AF_UNIX as u32,
        Sockets::None => NOTHING,
    };
    // Where a socket leads is out of sight here, so its own parts cannot connect to each other
    // either. What is left are the pairs that a program makes for them, and accepting.
    let connect = match sockets {
        Sockets::Own => libc::SYS_connect as u32,
        Sockets::None | Sockets::Local => NOTHING,
    };
    // The jumps count the steps that are left out; the last two steps are the answers.
    [
        step(LOAD, ARCH, 0, 0),
        // A program of another processor numbers its calls otherwise.
        step(IS, processor, 0, 10),
        step(LOAD, NUMBER, 0, 0),
        // The x32 calls of x86-64.
        step(AT_LEAST, 0x4000_0000, 8, 0),
        // It opens sockets without a call for each.
        step(IS, libc::SYS_io_uring_setup as u32, 7, 0),
        // Another program may have what this one lacks.
        step(IS, libc::SYS_ptrace as u32, 6, 0),
        step(IS, libc::SYS_process_vm_writev as u32, 5, 0),
        step(IS, connect, 4, 0),
        step(IS, libc::SYS_socket as u32, 0, 2),
        step(LOAD, FIRST_ARGUMENT, 0, 0),
        step(IS, local, 0, 1),
        step(ANSWER, libc::SECCOMP_RET_ALLOW, 0, 0),
        step(ANSWER, REFUSE, 0, 0),
    ]
}

/// Has the child start with what this module takes away already gone. Only `writable`, which are
/// folders that exist, and what is below them can be changed by it. A program that a snap or firejail
/// stands for is left alone: it is shut in already, and needs rights to do that to itself.
pub(crate) fn confine(
    command: &mut Command,
    writable: &[&Path],
    sockets: Sockets,
) -> io::Result<()> {
    if shuts_itself_in(Path::new(command.get_program())) {
        return Ok(());
    }
    let rules = landlock(writable)?;
    let filter = PROCESSOR.map(|processor| filter(processor, sockets));
    // SAFETY: the closure runs between fork and exec, where only async-signal-safe calls are
    // allowed. These are plain system calls on values the closure owns; nothing allocates or locks.
    unsafe {
        command.pre_exec(move || {
            if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
                return Err(io::Error::last_os_error());
            }
            if let Some(rules) = &rules
                && libc::syscall(libc::SYS_landlock_restrict_self, rules.as_raw_fd(), 0_u32) != 0
            {
                return Err(io::Error::last_os_error());
            }
            let Some(filter) = &filter else {
                return Ok(());
            };
            let program = libc::sock_fprog {
                len: LENGTH as u16,
                filter: filter.as_ptr().cast_mut(),
            };
            let set = libc::prctl(
                libc::PR_SET_SECCOMP,
                libc::SECCOMP_MODE_FILTER,
                &raw const program,
                0,
                0,
            );
            // A kernel that was built without filters says that it does not know the call.
            if set != 0 && *libc::__errno_location() != libc::EINVAL {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    Ok(())
}

/// Whether the program at `path` starts through one that confines it: `/snap/bin/ffmpeg` leads to
/// `snap`, and firejail puts links to itself where programs are looked for first.
fn shuts_itself_in(path: &Path) -> bool {
    let real = std::fs::canonicalize(path).unwrap_or_default();
    path.starts_with("/snap/bin")
        || real.starts_with("/snap")
        || matches!(real.file_name(), Some(name) if name == "snap" || name == "firejail")
}

/// Whether the kernel can keep a program from changing files.
#[cfg(test)]
pub(crate) fn keeps_files() -> bool {
    landlock(&[]).is_ok_and(|rules| rules.is_some())
}

/// Whether the kernel can keep a program from sockets that have a name but no path.
#[cfg(test)]
pub(crate) fn keeps_to_own_names() -> bool {
    version() >= 6
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::tool::{NOWHERE, Tools};

    const HERE: u32 = 0xc000_003e;

    /// What the kernel would make of the filter for this call.
    fn answer(sockets: Sockets, processor: u32, call: i64, argument: u32) -> u32 {
        let steps = filter(HERE, sockets);
        let (mut at, mut held) = (0, 0);
        loop {
            let step = steps[at];
            at += 1;
            match u32::from(step.code) {
                0x20 => {
                    held = match step.k {
                        0 => call as u32,
                        4 => processor,
                        16 => argument,
                        other => panic!("it reads {other}"),
                    }
                }
                0x15 => at += usize::from(if held == step.k { step.jt } else { step.jf }),
                0x35 => at += usize::from(if held >= step.k { step.jt } else { step.jf }),
                0x06 => return step.k,
                other => panic!("it does {other:#x}"),
            }
        }
    }

    #[test]
    fn only_the_sockets_that_are_allowed_open() {
        const ALLOW: u32 = libc::SECCOMP_RET_ALLOW;
        let refuse = libc::SECCOMP_RET_ERRNO | libc::EACCES as u32;
        let families = [
            libc::AF_INET,
            libc::AF_INET6,
            libc::AF_NETLINK,
            libc::AF_PACKET,
        ];
        for sockets in [Sockets::None, Sockets::Own, Sockets::Local] {
            let ask = |call, argument| answer(sockets, HERE, call, argument as u32);
            for family in families {
                assert_eq!(ask(libc::SYS_socket, family), refuse, "{family}");
            }
            let when = |allowed: bool| if allowed { ALLOW } else { refuse };
            let local = when(sockets != Sockets::None);
            assert_eq!(ask(libc::SYS_socket, libc::AF_UNIX), local);
            // Without a socket there is nothing to connect.
            let connect = when(sockets != Sockets::Own);
            assert_eq!(ask(libc::SYS_connect, 3), connect);
            assert_eq!(ask(libc::SYS_accept4, 3), ALLOW);
            for round in [
                libc::SYS_io_uring_setup,
                libc::SYS_ptrace,
                libc::SYS_process_vm_writev,
                libc::SYS_socket | 0x4000_0000,
            ] {
                assert_eq!(ask(round, 0), refuse, "{round}");
            }
            for usual in [
                libc::SYS_read,
                libc::SYS_openat,
                libc::SYS_execve,
                libc::SYS_mmap,
            ] {
                assert_eq!(ask(usual, libc::AF_INET), ALLOW, "{usual}");
            }
            let other = answer(sockets, HERE ^ 1, libc::SYS_read, 0);
            assert_eq!(other, refuse, "another processor");
        }
    }

    #[test]
    fn a_program_in_a_jail_of_its_own_is_known() {
        let folder = std::env::temp_dir().join(format!("maia-jail-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        for name in ["firejail", "ffmpeg"] {
            fs::write(folder.join(name), "").unwrap();
        }
        std::os::unix::fs::symlink("firejail", folder.join("ffplay")).unwrap();
        assert!(shuts_itself_in(&folder.join("ffplay")));
        assert!(shuts_itself_in(Path::new("/snap/bin/ffmpeg")));
        assert!(!shuts_itself_in(&folder.join("ffmpeg")));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_confined_program_does_not_get_at_the_desktop() {
        use std::os::linux::net::SocketAddrExt;
        use std::os::unix::net::{SocketAddr, UnixListener};
        // Perl, for a shell cannot do it.
        let Ok(perl) = Tools::system().tool("perl") else {
            return;
        };
        drop(perl);
        let name = format!("maia-desktop-{}", std::process::id());
        let path = std::env::temp_dir().join(&name);
        let _ = fs::remove_file(&path);
        let _by_path = UnixListener::bind(&path).unwrap();
        let address = SocketAddr::from_abstract_name(&name).unwrap();
        let _by_name = UnixListener::bind_addr(&address).unwrap();
        let connects = |address: &str, confined: Option<Sockets>| {
            let script = "use Socket; socket(my $s, AF_UNIX, SOCK_STREAM, 0) or exit 1; \
                          my $at = $ARGV[0]; $at =~ s/^@/\\0/; \
                          connect($s, pack('S a*', AF_UNIX, $at)) or exit 1;";
            let mut perl = Tools::system().tool("perl").unwrap();
            perl = perl.args(["-e", script, address]);
            if let Some(sockets) = confined {
                perl = perl.confined(NOWHERE, sockets);
            }
            perl.run().unwrap().ok()
        };
        let (path_name, name) = (path.to_str().unwrap(), format!("@{name}"));
        for address in [path_name, &name] {
            assert!(connects(address, None), "without it, it could: {address}");
            for sockets in [Sockets::None, Sockets::Own] {
                assert!(!connects(address, Some(sockets)), "{address} {sockets:?}");
            }
        }
        assert!(connects(path_name, Some(Sockets::Local)), "sound needs it");
        if keeps_to_own_names() {
            assert!(!connects(&name, Some(Sockets::Local)));
        }
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn it_has_no_terminal_to_ask_on() {
        let answer = Tools::system()
            .tool("cat")
            .unwrap()
            .arg("/proc/self/stat")
            .run()
            .unwrap()
            .text();
        let after = answer.rsplit_once(") ").unwrap().1;
        let fields: Vec<&str> = after.split(' ').collect();
        let (session, terminal) = (fields[3], fields[4]);
        assert_eq!((terminal, session), ("0", fields[2]), "{answer}");
        let ours = fs::read_to_string("/proc/self/stat").unwrap();
        assert_ne!(
            ours.rsplit_once(") ").unwrap().1.split(' ').nth(3),
            Some(session)
        );
    }
}
