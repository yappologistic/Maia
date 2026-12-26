//! The addresses this computer has on its networks.

use std::ffi::CStr;
use std::net::{Ipv4Addr, TcpListener};
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, Timespec, poll};

/// The IPv4 addresses of the interfaces that are up, with the interface's name; not loopback.
pub fn addresses() -> Vec<(String, Ipv4Addr)> {
    let mut found = Vec::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: `list` is a live local that receives the head of a list we own from then on.
    if unsafe { libc::getifaddrs(&raw mut list) } != 0 {
        return found;
    }
    let mut next = list;
    // SAFETY: `next` is null or an entry of the list, which stays allocated until `freeifaddrs`
    // below; entries are only read.
    while let Some(entry) = unsafe { next.as_ref() } {
        next = entry.ifa_next;
        let flags = entry.ifa_flags as libc::c_int;
        let usable = flags & libc::IFF_UP != 0 && flags & libc::IFF_LOOPBACK == 0;
        // SAFETY: the address is null or points to a `sockaddr` of the family it names; the
        // family is at the same place in all of them.
        let family = unsafe { entry.ifa_addr.as_ref() }.map(|address| address.sa_family);
        if !usable || family != Some(libc::AF_INET as libc::sa_family_t) {
            continue;
        }
        // SAFETY: the family says that it is a `sockaddr_in`; it is read without assuming its
        // alignment. The name is a string that ends in a nul and lives as long as the list.
        let (address, name) = unsafe {
            (
                entry.ifa_addr.cast::<libc::sockaddr_in>().read_unaligned(),
                CStr::from_ptr(entry.ifa_name),
            )
        };
        let ip = Ipv4Addr::from(u32::from_be(address.sin_addr.s_addr));
        found.push((name.to_string_lossy().into_owned(), ip));
    }
    // SAFETY: `list` came from `getifaddrs` and is not used after this.
    unsafe { libc::freeifaddrs(list) };
    found
}

/// Whether somebody calls `listener` within `patience`. May return early.
pub fn has_caller(listener: &TcpListener, patience: Duration) -> bool {
    let mut waiting = [PollFd::new(listener, PollFlags::IN)];
    let patience = Timespec::try_from(patience).ok();
    matches!(poll(&mut waiting, patience.as_ref()), Ok(ready) if ready > 0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn loopback_is_left_out() {
        for (name, ip) in super::addresses() {
            assert!(!name.is_empty() && !ip.is_loopback(), "{name} {ip}");
        }
    }
}
