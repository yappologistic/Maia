//! Phones and cameras on the USB, as the kernel lists them.

use std::path::Path;

use maia_base::files::read_start;

use super::{Kind, Place};

/// Such a device in the addresses of its own places, with its port: "<usb-mtp://1-2>".
const PHONE: &str = "usb-mtp://";
const CAMERA: &str = "usb-ptp://";

/// More devices than this are not looked at. A bus has 127 at most.
const MOST: usize = 1024;

/// What `address` leads to when it is one of these.
pub(super) fn kind_of(address: &str) -> Option<Kind> {
    if address.starts_with(PHONE) {
        Some(Kind::Phone)
    } else {
        address.starts_with(CAMERA).then_some(Kind::Camera)
    }
}

pub(super) fn is_address(address: &str) -> bool {
    kind_of(address).is_some()
}

/// A phone or a camera that is plugged in, with what tells it apart in the addresses of GVFS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Device {
    /// Its port, `1-2`.
    port: String,
    pub(super) is_camera: bool,
    /// Its maker and model.
    pub(super) name: String,
    pub(super) serial: String,
    /// Its bus and its number there.
    pub(super) numbers: Option<(u32, u32)>,
    /// Its model as GVFS writes it, `Pixel_7`.
    model: String,
}

impl Device {
    pub(super) fn address(&self) -> String {
        let scheme = if self.is_camera { CAMERA } else { PHONE };
        format!("{scheme}{}", self.port)
    }

    /// The address under which GVFS opens it by its numbers.
    pub(super) fn gvfs_address(&self) -> String {
        let scheme = if self.is_camera { "gphoto2" } else { "mtp" };
        format!("{scheme}://[{}]/", self.numbers())
    }

    /// `usb:003,004`, or nothing.
    fn numbers(&self) -> String {
        let numbers = self.numbers;
        numbers.map_or_else(String::new, |(bus, device)| {
            format!("usb:{bus:03},{device:03}")
        })
    }

    pub(super) fn place(&self) -> Place {
        Place {
            name: self.name.clone(),
            address: self.address(),
            kind: if self.is_camera {
                Kind::Camera
            } else {
                Kind::Phone
            },
            is_mounted: false,
            folder: None,
        }
    }
}

/// The devices in `usb`, which is `/sys/bus/usb/devices`, that transfer media (MTP) or
/// pictures (PTP).
pub(super) fn plugged(usb: &Path) -> Vec<Device> {
    let read = |device: &str, file: &str| {
        let bytes = read_start(&usb.join(device).join(file), 512).unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes);
        // It comes from the device, which may say anything.
        text.trim()
            .chars()
            .filter(|letter| !letter.is_control())
            .collect::<String>()
    };
    let mut found: Vec<(String, bool)> = Vec::new();
    for entry in std::fs::read_dir(usb)
        .into_iter()
        .flatten()
        .flatten()
        .take(MOST)
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        // A part of a device, "1-2:1.0": before the colon is the device.
        let Some((port, _)) = name.split_once(':') else {
            continue;
        };
        let is_phone = read(&name, "interface").eq_ignore_ascii_case("MTP");
        if !is_phone && read(&name, "bInterfaceClass") != "06" {
            continue;
        }
        match found.iter_mut().find(|(known, _)| known == port) {
            // One that does both is a phone.
            Some(known) => known.1 &= !is_phone,
            None => found.push((port.to_owned(), !is_phone)),
        }
    }
    found.sort();
    let device = |(port, is_camera): (String, bool)| {
        let (maker, model) = (read(&port, "manufacturer"), read(&port, "product"));
        let number = |file| read(&port, file).parse().ok();
        Device {
            is_camera,
            name: match (maker.is_empty(), model.is_empty()) {
                (true, true) => "Phone".into(),
                (false, false) if !model.starts_with(&maker) => format!("{maker} {model}"),
                (_, true) => maker,
                _ => model.clone(),
            },
            serial: read(&port, "serial"),
            numbers: number("busnum").zip(number("devnum")),
            model: model.replace(' ', "_"),
            port,
        }
    };
    found.into_iter().map(device).collect()
}

/// Whether `id` is in `address`, and not only as a part of a longer one: "2A09" is not in
/// "2A091". An iPhone's serial has a dash more in its address.
fn names(address: &str, id: &str) -> bool {
    let is_end =
        |letter: Option<char>| !letter.is_some_and(|letter| letter.is_ascii_alphanumeric());
    let holds = |address: &str| {
        address.match_indices(id).any(|(at, _)| {
            let (before, after) = (address.get(..at), address.get(at + id.len()..));
            is_end(before.and_then(|text| text.chars().next_back()))
                && is_end(after.and_then(|text| text.chars().next()))
        })
    };
    id.len() >= 4
        && (holds(address) || (address.starts_with("afc:") && holds(&address.replace('-', ""))))
}

/// Those of `devices` that are none of `places`, the ones GVFS lists. A device is known there
/// by its serial, by its numbers or by its model. One with nothing to tell it apart counts as
/// listed as soon as any of its kind is: shown twice, it would say that it cannot be opened
/// next to the place that opens it.
pub(super) fn unlisted(places: &[Place], devices: Vec<Device>) -> Vec<Device> {
    let is_kind = |device: &Device, place: &Place| match place.kind {
        Kind::Share => false,
        // An iPhone is a camera on the bus.
        Kind::Phone => !device.is_camera || place.address.starts_with("afc:"),
        Kind::Camera => device.is_camera,
    };
    // A place that names a serial or numbers is that device alone. Only one that does not
    // stands for all of its model.
    let mut listed = vec![false; devices.len()];
    for place in places {
        // The longest name is the one that is meant: both "2A09" and "2A09_9" are in the
        // address of the second.
        let named = |device: &Device| {
            let ids = [device.serial.clone(), device.numbers()];
            let ids = ids.iter().filter(|id| names(&place.address, id));
            ids.map(String::len).max().unwrap_or(0)
        };
        let of_kind = || devices.iter().filter(|device| is_kind(device, place));
        let best = of_kind().map(named).max().unwrap_or(0);
        for (device, listed) in devices.iter().zip(&mut listed) {
            let is_it = if best > 0 {
                named(device) == best
            } else {
                names(&place.address, &device.model)
            };
            *listed |= is_kind(device, place) && is_it;
        }
    }
    let is_unlisted = |device: &Device| {
        let mut of_kind = places
            .iter()
            .filter(|place| is_kind(device, place))
            .peekable();
        of_kind.peek().is_none()
            || device.serial.len() >= 4
            || of_kind.any(|place| place.address.contains("usb:"))
    };
    let devices = devices.into_iter().zip(listed);
    let rest = devices.filter(|(device, listed)| !listed && is_unlisted(device));
    rest.map(|(device, _)| device).collect()
}
