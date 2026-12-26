//! How Windows is set to look. The settings are only read.

use std::ffi::c_void;
use std::io;
use std::path::Path;

use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETHIGHCONTRAST, SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::sys::system::wide::{error, text};

/// What is set.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    /// Whether programs should be dark, when that is said.
    pub dark: Option<bool>,
    /// The accent colour in sRGB, each part from 0 to 1.
    pub accent: Option<[f32; 3]>,
    /// More contrast is asked for.
    pub high_contrast: bool,
}

/// How Windows is set to look now. Takes some microseconds.
pub fn look() -> Look {
    const THEMES: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    const FRAMES: PCWSTR = w!(r"Software\Microsoft\Windows\DWM");
    // Red comes first in the bytes, the last one says how opaque it is.
    let accent = number(FRAMES, w!("AccentColor")).map(|colour| {
        let [red, green, blue, _] = colour.to_le_bytes();
        [red, green, blue].map(|part| f32::from(part) / 255.0)
    });
    Look {
        dark: number(THEMES, w!("AppsUseLightTheme")).map(|light| light == 0),
        accent,
        high_contrast: high_contrast(),
    }
}

/// A number among the settings of this person.
fn number(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let mut number = 0_u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: both texts are constants with their end marked, and the number is written into a
    // live local whose size goes with it.
    let answer = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut number).cast()),
            Some(&raw mut size),
        )
    };
    answer.is_ok().then_some(number)
}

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
    let picture: HSTRING = text(super::open::known(picture)?.as_os_str())?;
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
        assert!(
            look.accent
                .is_none_or(|parts| parts.iter().all(|part| (0.0..=1.0).contains(part)))
        );
    }
}
