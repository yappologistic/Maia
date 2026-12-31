//! How Windows is set to look. The settings are only read.

use std::ffi::c_void;
use std::io;
use std::path::Path;
use std::time::Duration;

use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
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
    // Red comes first in the bytes, the last one says how opaque it is.
    let accent = number(FRAMES, w!("AccentColor")).map(|colour| {
        let [red, green, blue, _] = colour.to_le_bytes();
        [red, green, blue].map(|part| f32::from(part) / 255.0)
    });
    Look {
        dark: number(THEMES, w!("AppsUseLightTheme")).map(|light| light == 0),
        accent,
        high_contrast: high_contrast(),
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
        assert!(
            look.accent
                .is_none_or(|parts| parts.iter().all(|part| (0.0..=1.0).contains(part)))
        );
    }
}
