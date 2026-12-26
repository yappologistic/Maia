//! The printer that Windows is set to.

use windows::Win32::Graphics::Printing::GetDefaultPrinterW;
use windows::core::PWSTR;

/// Its name, when there is one.
pub fn printer() -> Option<String> {
    let mut name = [0_u16; 512];
    let mut length = name.len() as u32;
    // SAFETY: at most `length` letters are written, which is the room there is.
    let answer = unsafe { GetDefaultPrinterW(Some(PWSTR(name.as_mut_ptr())), &raw mut length) };
    if !answer.as_bool() {
        return None;
    }
    // The end that is counted is no letter.
    let letters = name.get(..(length as usize).saturating_sub(1))?;
    Some(String::from_utf16_lossy(letters)).filter(|name| !name.is_empty())
}
