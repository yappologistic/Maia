//! What the systems read themselves, so that nothing has to be installed for it. They come before
//! the programs that Maia knows, and where they fail those are asked.
//!
//! - `pictures`: small pictures of films, photos and documents
//! - `pdf`: the pages of a PDF
//! - `facts`: how long a film is, and how large
//! - `fonts`: the folder that the person's own fonts are in
//! - `icon`: what the system itself shows for a file
//! - `sign_fonts`: the fonts that its own programs take the signs of their buttons from
//! - `symbols`: such signs as pictures, where they are in no font that can be read

#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "macos/mod.rs"]
mod system;
#[cfg(windows)]
#[path = "windows/mod.rs"]
mod system;

pub(crate) use system::{facts, fonts, icon, pdf, pictures, sign_fonts, symbols};

/// Half a second of silence, as a WAV file.
#[cfg(all(test, not(target_os = "linux")))]
fn sound() -> Vec<u8> {
    const RATE: u32 = 8000;
    let length = RATE / 2 * 2;
    let mut file = b"RIFF".to_vec();
    file.extend((36 + length).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend([16, 0, 0, 0, 1, 0, 1, 0]);
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * 2).to_le_bytes());
    file.extend([2, 0, 16, 0]);
    file.extend(b"data");
    file.extend(length.to_le_bytes());
    file.resize(file.len() + length as usize, 0);
    file
}
