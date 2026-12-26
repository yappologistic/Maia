//! The tags of an MP3, which stand before the sound. `ffmpeg` writes them, but the sound is taken
//! from the old file as it is: `ffmpeg` puts a frame of its own before it, by which players leave
//! out a moment of a file that had none.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};

use maia_base::files::read_exact_at;

/// The older tags, which stand at the end and would still say what the new ones no longer do.
const LAST: u64 = 128;

/// Writes the tags of `tagged` and the sound of `old` to `to`.
pub(super) fn join(tagged: &File, old: &File, to: &mut File) -> io::Result<()> {
    let (tags, before) = (length(tagged)?, length(old)?);
    let mut end = old.metadata()?.len();
    let mut last = [0; 3];
    if let Some(at) = end.checked_sub(LAST).filter(|at| *at >= before) {
        read_exact_at(old, &mut last, at)?;
        if last == *b"TAG" {
            end = at;
        }
    }
    let (mut tagged, mut old) = (tagged, old);
    tagged.seek(SeekFrom::Start(0))?;
    old.seek(SeekFrom::Start(before))?;
    let sound = end.saturating_sub(before);
    let copied = io::copy(&mut tagged.take(tags), to)? + io::copy(&mut old.take(sound), to)?;
    if sound == 0 || copied != tags + sound {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}

/// How many bytes the tags at the start of `file` take.
fn length(file: &File) -> io::Result<u64> {
    let size = file.metadata()?.len();
    let mut at = 0;
    while at + 10 <= size {
        let mut head = [0; 10];
        read_exact_at(file, &mut head, at)?;
        let [b'I', b'D', b'3', _, _, flags, length @ ..] = head else {
            break;
        };
        // Seven bits of each byte count.
        let length = length
            .iter()
            .fold(0, |sum, byte| sum << 7 | u64::from(byte & 0x7f));
        let foot = if flags & 0x10 == 0 { 0 } else { 10 };
        at += 10 + length + foot;
    }
    Ok(at.min(size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sound_is_that_of_the_old_file_to_the_byte() {
        let folder = maia_testkit::TempFolder::new();
        let file = |name: &str, bytes: &[u8]| {
            let path = folder.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            File::open(path).unwrap()
        };
        let tag = |length: u8, flags: u8| {
            let foot = if flags == 0 { 0 } else { 10 };
            let mut tag = vec![b'I', b'D', b'3', 3, 0, flags, 0, 0, 1, length];
            tag.resize(10 + 128 + usize::from(length) + foot, b'x');
            tag
        };
        let new = [tag(5, 0), b"\xff\xfbXing".to_vec()].concat();
        let new = file("new", &new);
        let sound = b"\xff\xfbthe sound itself";
        let mut last = b"TAG".to_vec();
        last.resize(128, b' ');
        let olds = [
            sound.to_vec(),
            [&tag(0, 0)[..], &tag(9, 0x10), sound].concat(),
            [&sound[..], &last].concat(),
        ];
        for (at, old) in olds.iter().enumerate() {
            let old = file("old", old);
            let path = folder.path().join(format!("to{at}"));
            join(&new, &old, &mut File::create(&path).unwrap()).unwrap();
            let there = std::fs::read(path).unwrap();
            assert!(there == [&tag(5, 0)[..], sound].concat(), "{at}");
        }
        let none = file("none", &tag(7, 0));
        let path = folder.path().join("none to");
        assert!(join(&new, &none, &mut File::create(path).unwrap()).is_err());
    }
}
