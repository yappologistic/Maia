//! How Windows is set to look. The settings are only read.

use std::ffi::c_void;
use std::io;
use std::path::Path;
use std::time::Duration;

use windows::Win32::Graphics::Gdi::{
    COLOR_HIGHLIGHT, COLOR_HOTLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_ROUTINE_FLAGS, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RegGetValueW,
};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_REMOTESESSION, SPI_GETHIGHCONTRAST, SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE,
    SPIF_UPDATEINIFILE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::sys::desktop::Look;
use crate::sys::system::disk::whole;
use crate::sys::system::wide::{error, text};

/// How Windows is set to look now. Takes some microseconds.
pub fn look() -> Look {
    const THEMES: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    const FRAMES: PCWSTR = w!(r"Software\Microsoft\Windows\DWM");
    let accent = number(FRAMES, w!("AccentColor")).map(u32::to_le_bytes);
    let high_contrast = high_contrast();
    Look {
        dark: number(THEMES, w!("AppsUseLightTheme")).map(|light| light == 0),
        accent: accent.map(parts),
        shades: accent.and_then(shades),
        high_contrast,
        contrast: high_contrast.then(contrast),
        // Where nothing is said of it, Windows has it on.
        translucent: number(THEMES, w!("EnableTransparency")) != Some(0)
            && !saves_battery()
            && !is_remote(),
        sidebar: 0,
    }
}

/// When it may be set to look another way.
#[derive(Debug, Default)]
pub struct Changes(());

impl Changes {
    /// How often the settings are looked at. It costs some microseconds.
    const BETWEEN: Duration = Duration::from_secs(1);

    /// Blocks until it is worth it to look again.
    pub fn wait(&mut self) {
        std::thread::sleep(Self::BETWEEN);
    }
}

/// Whether Windows saves the battery, and draws its materials as one plain colour.
fn saves_battery() -> bool {
    let mut power = SYSTEM_POWER_STATUS::default();
    // SAFETY: the answer is written into a live local of the kind that is asked for.
    let answer = unsafe { GetSystemPowerStatus(&raw mut power) };
    answer.is_ok() && power.SystemStatusFlag == 1
}

/// Whether the screen is that of another computer.
fn is_remote() -> bool {
    // SAFETY: it takes a number and gives one.
    unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
}

/// The parts of a colour from 0 to 1. Red comes first in the bytes, and the last one is none of them.
fn parts([red, green, blue, _]: [u8; 4]) -> [f32; 3] {
    [red, green, blue].map(|part| f32::from(part) / 255.0)
}

/// What Windows makes of the `accent` in light windows and in dark ones. It keeps eight shades from light to
/// dark with the accent itself as the fourth. Where that is another one, they are old.
fn shades(accent: [u8; 4]) -> Option<[[f32; 3]; 2]> {
    const ACCENT: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent");
    let all: [[u8; 4]; 8] = value(ACCENT, w!("AccentPalette"), RRF_RT_REG_BINARY)?;
    let [_, lighter, _, itself, darker, ..] = all;
    let is_it = itself
        .iter()
        .zip(&accent)
        .take(3)
        .all(|(one, other)| one == other);
    is_it.then(|| [darker, lighter].map(parts))
}

/// The colours of the contrast theme that is on.
fn contrast() -> [[f32; 3]; 4] {
    [
        COLOR_WINDOW,
        COLOR_WINDOWTEXT,
        COLOR_HIGHLIGHT,
        COLOR_HOTLIGHT,
    ]
    .map(|which| {
        // SAFETY: it takes a number and gives one.
        parts(unsafe { GetSysColor(which) }.to_le_bytes())
    })
}

/// A number among the settings of this person.
fn number(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    value(key, name, RRF_RT_REG_DWORD)
}

/// What is set there for this person, when it is of that `kind` and as long as what is asked for.
fn value<T: Plain>(key: PCWSTR, name: PCWSTR, kind: REG_ROUTINE_FLAGS) -> Option<T> {
    let mut value = T::default();
    let mut size = size_of::<T>() as u32;
    // SAFETY: both texts are constants with their end marked, and the bytes are written into a
    // live local whose size goes with it and which may hold any bytes.
    let answer = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            kind,
            None,
            Some((&raw mut value).cast()),
            Some(&raw mut size),
        )
    };
    (answer.is_ok() && size as usize == size_of::<T>()).then_some(value)
}

/// Numbers alone, for which any bytes will do.
trait Plain: Default {}
impl Plain for u32 {}
impl Plain for [[u8; 4]; 8] {}

fn high_contrast() -> bool {
    let mut about = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..HIGHCONTRASTW::default()
    };
    // SAFETY: this question fills in a structure of the size that it says itself.
    let answer = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            about.cbSize,
            Some((&raw mut about).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    answer.is_ok() && about.dwFlags.contains(HCF_HIGHCONTRASTON)
}

/// Makes `picture` the wallpaper. Windows remembers it, as from its own settings.
pub fn set_wallpaper(picture: &Path) -> io::Result<()> {
    let picture: HSTRING = text(whole(picture)?.as_os_str())?;
    // SAFETY: the text is only read, and lives until the call is back.
    let answer = unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(picture.as_ptr().cast::<c_void>().cast_mut()),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    };
    answer.map_err(|why| error(&why))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_look_has_parts_from_0_to_1() {
        let look = super::look();
        let shades = look.shades.into_iter().flatten();
        let contrast = look.contrast.into_iter().flatten();
        let all = look.accent.into_iter().chain(shades).chain(contrast);
        for part in all.flatten() {
            assert!((0.0..=1.0).contains(&part));
        }
        assert_eq!(look.contrast.is_some(), look.high_contrast);
    }
}
