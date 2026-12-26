//! What the environment says of the session.

use std::env;

use maia_base::paths;

use super::dbus;
use crate::place::{Display, Session};

/// The session Maia was started in.
pub(crate) fn current() -> Session {
    let get = |name: &str| env::var(name).ok().filter(|value| !value.is_empty());
    let (wayland, x11) = (get("WAYLAND_DISPLAY"), get("DISPLAY"));
    let locale = get("LC_ALL")
        .or_else(|| get("LC_MESSAGES"))
        .or_else(|| get("LANG"));
    Session {
        desktops: get("XDG_CURRENT_DESKTOP")
            .or_else(|| get("XDG_SESSION_DESKTOP"))
            .map_or_default(|names| list(&names)),
        display: match (&wayland, &x11) {
            (Some(_), _) => Display::Wayland,
            (None, Some(_)) => Display::X11,
            (None, None) => Display::None,
        },
        display_name: wayland.or(x11).unwrap_or_default(),
        bus: dbus::session_address(
            get("DBUS_SESSION_BUS_ADDRESS").as_deref(),
            paths::runtime_dir().as_deref(),
        ),
        system_bus: dbus::system_address(get("DBUS_SYSTEM_BUS_ADDRESS").as_deref()),
        terminal: get("TERMINAL"),
        languages: languages(&locale.unwrap_or_default()),
    }
}

fn list(names: &str) -> Vec<String> {
    let names = names.split(':').filter(|name| !name.is_empty());
    names.map(str::to_owned).collect()
}

/// The keys a locale (`sr_RS.UTF-8@latin`) goes through, in the order of the desktop entry
/// specification.
fn languages(locale: &str) -> Vec<String> {
    let (rest, modifier) = match locale.split_once('@') {
        Some((rest, modifier)) => (rest, Some(modifier)),
        None => (locale, None),
    };
    let rest = rest.split('.').next().unwrap_or_default();
    let (language, country) = match rest.split_once('_') {
        Some((language, country)) => (language, Some(country)),
        None => (rest, None),
    };
    if matches!(language, "" | "C" | "POSIX") {
        return Vec::new();
    }
    let mut keys = Vec::new();
    if let (Some(country), Some(modifier)) = (country, modifier) {
        keys.push(format!("{language}_{country}@{modifier}"));
    }
    if let Some(country) = country {
        keys.push(format!("{language}_{country}"));
    }
    if let Some(modifier) = modifier {
        keys.push(format!("{language}@{modifier}"));
    }
    keys.push(language.to_owned());
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locale_falls_back_in_the_specified_order() {
        assert_eq!(
            languages("sr_RS.UTF-8@latin"),
            ["sr_RS@latin", "sr_RS", "sr@latin", "sr"]
        );
        assert_eq!(languages("de_AT.UTF-8"), ["de_AT", "de"]);
        assert!(languages("C.UTF-8").is_empty() && languages("").is_empty());
        assert_eq!(list("ubuntu:GNOME"), ["ubuntu", "GNOME"]);
    }
}
