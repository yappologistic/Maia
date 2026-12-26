//! The addresses this computer has on its networks.

use std::net::{Ipv4Addr, TcpListener};
use std::os::windows::io::AsRawSocket;
use std::time::Duration;

use windows::Win32::Foundation::ERROR_BUFFER_OVERFLOW;
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
    IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{
    AF_INET, POLLRDNORM, SOCKADDR_IN, SOCKET, WSAPOLL_EVENT_FLAGS, WSAPOLLFD, WSAPoll,
};

/// The IPv4 addresses of the interfaces that are up, with the interface's name; not loopback.
pub fn addresses() -> Vec<(String, Ipv4Addr)> {
    const FLAGS: u32 =
        GAA_FLAG_SKIP_ANYCAST.0 | GAA_FLAG_SKIP_MULTICAST.0 | GAA_FLAG_SKIP_DNS_SERVER.0;
    let mut found = Vec::new();
    // Aligned for what is written into it. The list may grow between two calls.
    let mut room: Vec<u64> = vec![0; 2048];
    let mut answer = ERROR_BUFFER_OVERFLOW.0;
    for _ in 0..4 {
        let mut length = u32::try_from(room.len() * 8).unwrap_or(u32::MAX);
        // SAFETY: the list is written into `room`, whose length in bytes is what is given.
        answer = unsafe {
            GetAdaptersAddresses(
                AF_INET.0.into(),
                windows::Win32::NetworkManagement::IpHelper::GET_ADAPTERS_ADDRESSES_FLAGS(FLAGS),
                None,
                Some(room.as_mut_ptr().cast()),
                &raw mut length,
            )
        };
        if answer != ERROR_BUFFER_OVERFLOW.0 {
            break;
        }
        room.resize(length as usize / 8 + 1, 0);
    }
    if answer != 0 {
        return found;
    }
    let mut next: *const IP_ADAPTER_ADDRESSES_LH = room.as_ptr().cast();
    // SAFETY: the call succeeded, so `room` holds a list of these whose pointers lead into `room`
    // or are null, and it is neither changed nor dropped before the end of this function.
    while let Some(adapter) = unsafe { next.as_ref() } {
        next = adapter.Next;
        if adapter.OperStatus != IfOperStatusUp {
            continue;
        }
        // SAFETY: as above; the name ends in a nul.
        let name = unsafe { adapter.FriendlyName.to_string() }.unwrap_or_default();
        let mut address = adapter.FirstUnicastAddress.cast_const();
        // SAFETY: as above.
        while let Some(one) = unsafe { address.as_ref() } {
            address = one.Next;
            if one.Address.lpSockaddr.is_null() {
                continue;
            }
            #[expect(clippy::cast_ptr_alignment, reason = "it is read as if it had none")]
            let socket = one.Address.lpSockaddr.cast::<SOCKADDR_IN>();
            // SAFETY: only addresses of this family were asked for, and they are of this type.
            let socket = unsafe { socket.read_unaligned() };
            // SAFETY: every way to look at the four bytes is valid.
            let ip = Ipv4Addr::from(u32::from_be(unsafe { socket.sin_addr.S_un.S_addr }));
            if !ip.is_loopback() {
                found.push((name.clone(), ip));
            }
        }
    }
    found
}

/// Whether somebody calls `listener` within `patience`. May return early.
pub fn has_caller(listener: &TcpListener, patience: Duration) -> bool {
    let mut waiting = [WSAPOLLFD {
        fd: SOCKET(listener.as_raw_socket() as usize),
        events: POLLRDNORM,
        revents: WSAPOLL_EVENT_FLAGS::default(),
    }];
    let patience = i32::try_from(patience.as_millis()).unwrap_or(i32::MAX);
    // SAFETY: the list is a live local, its length goes with it, and the socket in it is open for
    // as long as `listener` is borrowed.
    unsafe { WSAPoll(waiting.as_mut_ptr(), 1, patience) > 0 }
}
