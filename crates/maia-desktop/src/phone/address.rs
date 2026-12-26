//! Which address of this computer a phone can reach, and the secret part of the address.

use std::net::Ipv4Addr;

/// Networks inside of this computer or to somewhere else: containers, virtual machines, VPNs.
const VIRTUAL: [&str; 16] = [
    "docker",
    "podman",
    "cni",
    "br-",
    "veth",
    "virbr",
    "lxc",
    "lxd",
    "tun",
    "tap",
    "wg",
    "tailscale",
    "zt",
    "vbox",
    "vmnet",
    "ppp",
];

/// The best of this computer's addresses for a phone in the same network: a private one,
/// wireless before wired, and home networks before the ranges that large ones use.
pub(super) fn own(addresses: &[(String, Ipv4Addr)]) -> Option<Ipv4Addr> {
    let mut usable: Vec<&(String, Ipv4Addr)> = addresses
        .iter()
        .filter(|(name, address)| {
            address.is_private() && !VIRTUAL.iter().any(|kind| name.starts_with(kind))
        })
        .collect();
    usable.sort_by_key(|(name, address)| {
        let kind = match name.as_bytes() {
            [b'w', b'l', ..] => 0,
            [b'e', b'n' | b't', ..] => 1,
            _ => 2,
        };
        let range = match address.octets() {
            [192, ..] => 0,
            [10, ..] => 1,
            _ => 2,
        };
        (kind, range)
    });
    usable.first().map(|(_, address)| *address)
}

/// Whether `peer` is in a local network, or this computer itself. A router may be told to let
/// the whole world in.
pub(super) fn is_near(peer: Ipv4Addr, own: Ipv4Addr) -> bool {
    peer.is_private() || peer.is_link_local() || peer == own
}

/// 128 random bits as small letters and digits. `None` when the kernel has none to give.
pub(super) fn secret() -> Option<String> {
    use rustix::rand::{GetRandomFlags, getrandom};
    const LETTERS: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    let mut bytes = [0u8; 16];
    if getrandom(&mut bytes, GetRandomFlags::empty()).ok()? != bytes.len() {
        return None;
    }
    let number = u128::from_be_bytes(bytes);
    let letters = (0..26).map(|at| (number >> (at * 5) & 31) as usize);
    letters
        .map(|at| LETTERS.get(at).map(|&letter| letter as char))
        .collect()
}

/// Whether two texts are the same, in a time that says nothing about where they differ.
pub(super) fn is_same(a: &str, b: &str) -> bool {
    let differences = a
        .bytes()
        .zip(b.bytes())
        .fold(0, |all, (a, b)| all | (a ^ b));
    std::hint::black_box(differences) == 0 && a.len() == b.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_a_phone_can_reach() {
        let of = |addresses: &[(&str, [u8; 4])]| {
            let addresses = addresses.iter();
            let addresses = addresses.map(|&(name, address)| (name.to_owned(), address.into()));
            own(&addresses.collect::<Vec<_>>()).map(|address| address.octets())
        };
        let docker = ("docker0", [172, 17, 0, 1]);
        let vpn = ("tailscale0", [100, 64, 0, 3]);
        let wired = ("enp3s0", [10, 0, 0, 5]);
        let wireless = ("wlan0", [192, 168, 1, 23]);
        assert_eq!(of(&[docker, vpn, wired, wireless]), Some([192, 168, 1, 23]));
        assert_eq!(
            of(&[("virbr0", [192, 168, 122, 1]), wired]),
            Some([10, 0, 0, 5])
        );
        assert_eq!(of(&[("wg0", [10, 8, 0, 2]), ("eth0", [8, 8, 8, 8])]), None);
        let own = Ipv4Addr::new(10, 0, 0, 5);
        assert!(is_near(own, own) && is_near([192, 168, 1, 9].into(), own));
        assert!(!is_near([203, 0, 113, 7].into(), own));
    }

    #[test]
    fn secrets_differ_and_are_compared_whole() {
        let (a, b) = (secret().unwrap(), secret().unwrap());
        assert!(a.len() == 26 && a != b);
        assert!(
            a.bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        );
        assert!(is_same(&a, &a.clone()) && !is_same(&a, &b));
        assert!(
            !is_same(&a, a.get(..25).unwrap())
                && !is_same("", &a)
                && !is_same(&a, &(a.clone() + "x"))
        );
    }
}
