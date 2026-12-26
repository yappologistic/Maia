//! How the desktop is set to look: light or dark, its accent colour, more contrast.
//!
//! The portal says it, and says when it changes. Where there is no portal, as on small window
//! managers, the settings files of KDE and GTK are read once instead.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use maia_base::Wake;
use maia_base::files::read_start;
use maia_base::work::{self, lock};

use crate::dbus::{Bus, Kind, Message, Value};
use crate::keyfile;
use crate::place::Folders;

const PORTAL: (&str, &str, &str) = (
    "org.freedesktop.portal.Desktop",
    "/org/freedesktop/portal/desktop",
    "org.freedesktop.portal.Settings",
);
const GROUP: &str = "org.freedesktop.appearance";
/// The portal may have to be started by this question, along with what it asks in turn.
const PATIENCE: Duration = Duration::from_secs(20);
/// Settings files of a desktop are a few kilobytes.
const LONGEST: u64 = 1 << 20;

/// Light or dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "they say it themselves")]
pub enum Scheme {
    Light,
    Dark,
}

/// What the desktop is set to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Appearance {
    /// Whether applications should be light or dark; `None` when there is no preference.
    pub scheme: Option<Scheme>,
    /// The accent colour in sRGB, each part from 0 to 1.
    pub accent: Option<[f32; 3]>,
    /// More contrast is asked for.
    pub high_contrast: bool,
}

impl Appearance {
    /// Takes in one setting; a value of another kind means that nothing is set.
    fn set(&mut self, key: &str, value: &Value) {
        match key {
            "color-scheme" => {
                self.scheme = match value.inner() {
                    Value::Uint32(1) => Some(Scheme::Dark),
                    Value::Uint32(2) => Some(Scheme::Light),
                    _ => None,
                };
            }
            "accent-color" => self.accent = accent(value.inner()),
            "contrast" => self.high_contrast = value.inner() == &Value::Uint32(1),
            _ => {}
        }
    }

    fn from_portal(answer: &[Value]) -> Self {
        let mut appearance = Self::default();
        let groups = answer.first().into_iter().flat_map(Value::items);
        for group in groups {
            let Value::Entry(group) = group else { continue };
            if group.0.as_text() == Some(GROUP) {
                for (key, value) in group.1.named() {
                    appearance.set(key, value);
                }
            }
        }
        appearance
    }
}

/// Three parts from 0 to 1; anything outside means that no accent is set.
fn accent(value: &Value) -> Option<[f32; 3]> {
    let [
        Value::Double(red),
        Value::Double(green),
        Value::Double(blue),
    ] = value.items()
    else {
        return None;
    };
    let parts = [*red, *green, *blue];
    parts
        .iter()
        .all(|part| (0.0..=1.0).contains(part))
        .then(|| parts.map(|part| part as f32))
}

/// Follows the desktop's settings.
#[derive(Clone, Debug)]
pub struct Watch(Arc<Mutex<Appearance>>);

impl Watch {
    /// Starts to follow them on a thread of its own, waking the window at every change. The
    /// first answer comes a moment later; until then nothing is set.
    pub fn start(address: Option<String>, folders: Folders, wake: Wake) -> Self {
        let watch = Self(Arc::default());
        let shared = watch.clone();
        work::start("appearance", move || {
            let bus = address.and_then(|address| Bus::connect(&address).ok());
            let Some(mut bus) = bus else {
                shared.put(from_files(&folders), &wake);
                return;
            };
            // Listening first: a change between the two would be missed.
            let (_, _, interface) = PORTAL;
            // Without the portal nothing is heard, and the files speak.
            let _ = bus.listen(&format!(
                "type='signal',interface='{interface}',member='SettingChanged',arg0='{GROUP}'"
            ));
            let _ = bus.listen(&format!(
                "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{}'",
                PORTAL.0
            ));
            shared.put(read(&mut bus, &folders), &wake);
            while let Ok(Some(message)) = bus.receive(None) {
                shared.hear(&message, &mut bus, &folders, &wake);
            }
        });
        watch
    }

    /// What is set now.
    pub fn get(&self) -> Appearance {
        *lock(&self.0)
    }

    fn put(&self, now: Appearance, wake: &Wake) {
        let before = std::mem::replace(&mut *lock(&self.0), now);
        if before != now {
            wake.wake();
        }
    }

    fn hear(&self, message: &Message, bus: &mut Bus, folders: &Folders, wake: &Wake) {
        if message.kind != Kind::Signal {
            return;
        }
        let values = message.values().unwrap_or_default();
        match (message.member.as_str(), values.as_slice()) {
            ("SettingChanged", [group, key, value]) if group.as_text() == Some(GROUP) => {
                let mut now = self.get();
                now.set(key.as_text().unwrap_or_default(), value);
                self.put(now, wake);
            }
            // The portal came back, perhaps for another desktop.
            ("NameOwnerChanged", [_, _, owner]) if owner.as_text() != Some("") => {
                self.put(read(bus, folders), wake);
            }
            _ => {}
        }
    }
}

fn read(bus: &mut Bus, folders: &Folders) -> Appearance {
    let (name, path, interface) = PORTAL;
    let call =
        Message::call(name, path, interface, "ReadAll").with(&[Value::texts([GROUP.to_owned()])]);
    match bus.call(&call, PATIENCE) {
        Ok(answer) => Appearance::from_portal(&answer),
        Err(_) => from_files(folders),
    }
}

/// What the settings files of KDE, then those of GTK, say.
fn from_files(folders: &Folders) -> Appearance {
    let read = |name: &str| {
        let bytes = read_start(&folders.config.join(name), LONGEST)?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    };
    let mut appearance = Appearance::default();
    if let Some(kde) = read("kdeglobals") {
        let get = |group, key| keyfile::get(&kde, group, key);
        appearance.accent = get("General", "AccentColor").and_then(colour);
        let back = get("Colors:Window", "BackgroundNormal").and_then(colour);
        appearance.scheme = back.map(|[red, green, blue]| {
            if red * 0.3 + green * 0.6 + blue * 0.1 < 0.5 {
                Scheme::Dark
            } else {
                Scheme::Light
            }
        });
    }
    for name in ["gtk-4.0/settings.ini", "gtk-3.0/settings.ini"] {
        if appearance.scheme.is_some() {
            break;
        }
        let Some(gtk) = read(name) else { continue };
        let get = |key| keyfile::get(&gtk, "Settings", key);
        let prefers = get("gtk-application-prefer-dark-theme");
        let theme = get("gtk-theme-name").map(str::to_ascii_lowercase);
        let dark = matches!(prefers, Some("1" | "true"))
            || theme.is_some_and(|name| name.ends_with("-dark") || name.ends_with(":dark"));
        appearance.scheme = dark.then_some(Scheme::Dark);
    }
    appearance
}

/// `61,174,233` as KDE writes colours.
fn colour(text: &str) -> Option<[f32; 3]> {
    let mut parts = text.split(',').map(|part| part.trim().parse::<u8>());
    let mut next = || Some(f32::from(parts.next()?.ok()?) / 255.0);
    Some([next()?, next()?, next()?])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dbus::testing::{PrivateBus, folder, put, until};
    use crate::dbus::{Answer, Ownership};

    #[test]
    fn values_out_of_range_set_nothing() {
        let mut appearance = Appearance::default();
        let three = |a, b, c| {
            Value::variant(Value::Struct(vec![
                Value::Double(a),
                Value::Double(b),
                Value::Double(c),
            ]))
        };
        appearance.set("accent-color", &three(0.0, 0.5, 1.0));
        assert_eq!(appearance.accent, Some([0.0, 0.5, 1.0]));
        for bad in [
            three(-1.0, 0.0, 0.0),
            three(f64::NAN, 0.0, 0.0),
            Value::Uint32(3),
        ] {
            appearance.accent = Some([0.0; 3]);
            appearance.set("accent-color", &bad);
            assert_eq!(appearance.accent, None, "{bad:?}");
        }
        appearance.set("color-scheme", &Value::Uint32(2));
        assert_eq!(appearance.scheme, Some(Scheme::Light));
        appearance.set("color-scheme", &Value::Uint32(0));
        assert_eq!(appearance.scheme, None);
    }

    /// A portal that answers with these settings until it is told to change or leave.
    fn portal(bus: &mut Bus, scheme: u32) {
        let call = loop {
            let message = bus.receive(Some(PATIENCE)).unwrap().unwrap();
            if message.kind == Kind::Call {
                break message;
            }
        };
        assert_eq!(call.member, "ReadAll");
        let settings = Value::options([
            ("color-scheme", Value::Uint32(scheme)),
            ("contrast", Value::Uint32(1)),
        ]);
        let group = Value::Entry(Box::new((Value::text(GROUP), settings)));
        let groups = Value::Array("{sa{sv}}".into(), vec![group]);
        Answer::Values(vec![groups])
            .send(&bus.voice(), &call)
            .unwrap();
    }

    #[test]
    fn the_portal_is_read_and_followed() {
        let at = folder("appearance");
        let Some(private) = PrivateBus::start(&at) else {
            return;
        };
        let mut desktop = private.connect();
        assert!(desktop.own(PORTAL.0, Ownership::Kept));
        let folders = Folders::below(&at);
        let watch = Watch::start(Some(private.address.clone()), folders, Wake::none());
        portal(&mut desktop, 1);
        until("it is read", || watch.get().scheme == Some(Scheme::Dark));
        assert!(watch.get().high_contrast);
        let change = |key: &str, value| {
            let (_, path, interface) = PORTAL;
            Message::signal(path, interface, "SettingChanged").with(&[
                Value::text(GROUP),
                Value::text(key),
                Value::variant(value),
            ])
        };
        desktop.send(&change("contrast", Value::Uint32(0))).unwrap();
        desktop
            .send(&change("color-scheme", Value::Uint32(2)))
            .unwrap();
        until("it is followed", || {
            watch.get().scheme == Some(Scheme::Light)
        });
        assert!(!watch.get().high_contrast);
        drop(desktop);
        let mut desktop = private.connect();
        until("the bus let go of the first", || {
            desktop.own(PORTAL.0, Ownership::Kept)
        });
        portal(&mut desktop, 1);
        until("a new portal is asked", || {
            watch.get().scheme == Some(Scheme::Dark)
        });
    }

    #[test]
    fn without_a_portal_the_settings_files_speak() {
        let at = folder("appearance-files");
        let folders = Folders::below(&at);
        assert_eq!(from_files(&folders), Appearance::default());
        let gtk = folders.config.join("gtk-3.0/settings.ini");
        put(&gtk, "[Settings]\ngtk-theme-name=Arc-Dark\n");
        assert_eq!(from_files(&folders).scheme, Some(Scheme::Dark));
        put(
            &folders.config.join("kdeglobals"),
            "[Colors:Window]\nBackgroundNormal=239,240,241\n[General]\nAccentColor=0, 255,51\n",
        );
        let found = from_files(&folders);
        assert_eq!(found.scheme, Some(Scheme::Light));
        assert_eq!(found.accent, Some([0.0, 1.0, 0.2]));
        let watch = Watch::start(None, folders, Wake::none());
        until("they are read", || watch.get() == found);
    }
}
