//! The icons that Windows shows for files, folders and drives.
//!
//! They are asked for by kind: Windows is told the end of a name and never sees the file. Only a
//! program and a shortcut have icons of their own, which are read as pictures out of the file they
//! are in; nothing in it is run. A shortcut from a stranger can say that its icon is on another
//! computer, where looking for it would be to sign in, so such an icon is not looked for.
//!
//! The folders that Windows makes for everybody are asked for by what they are, not by where: the
//! icon is the one in the list that Windows keeps of such folders. In the folder itself a stranger
//! could have put a `desktop.ini`, which names an icon anywhere.
//!
//! Programs may add code that is asked for the icon of a kind. It can hang, so it is asked from a
//! thread of its own.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use windows::Win32::Graphics::Gdi::HBITMAP;
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES, GetDriveTypeW,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile, STGM_READ,
};
use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE};
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    IKnownFolderManager, IShellLinkW, KNOWNFOLDER_DEFINITION, KnownFolderManager,
    SHDefExtractIconW, SHFILEINFOW, SHGFI_FLAGS, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES,
    SHGSI_SYSICONINDEX, SHGetFileInfoW, SHGetImageList, SHGetStockIconInfo, SHIL_EXTRALARGE,
    SHIL_JUMBO, SHIL_LARGE, SHIL_SMALL, SHSTOCKICONID, SHSTOCKICONINFO, SIID_DESKTOPPC,
    SIID_DRIVEFIXED, SIID_DRIVENET, SIID_DRIVEREMOVE, SIID_FOLDER, SIID_RECYCLER, SLGP_RAWPATH,
    ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
use windows::core::{HSTRING, Interface};

use super::apartment::Apartment;
use super::pictures::{Bitmap, Picture};
use super::{known, places, wide};
use crate::dots;
use crate::paths::Known;
use crate::sys::aside::aside;
use crate::work::Cancel;

/// Threads that may ask at once. What hangs takes one for good with every try, and is tried three
/// times.
const MOST_ASKING: usize = 12;
/// How long an icon may take. Something else is shown when it takes longer.
const PATIENCE: Duration = Duration::from_secs(3);
/// Between two tries for the same.
const MOMENT: Duration = Duration::from_millis(20);
/// The longest path a shortcut says.
const LONGEST: usize = 1024;

/// Whose icon it is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Of {
    /// Any folder.
    Folder,
    /// A folder that Windows made for the person, such as Downloads.
    Place(Known),
    /// Any file with this ending, without the dot; empty for one that has none.
    Kind(String),
    /// A program or a shortcut on a disk of this computer.
    Own(PathBuf),
    /// A drive.
    Drive(Drive),
    /// The computer itself, where its drives are.
    Computer,
    /// The Recycle Bin.
    Bin,
}

/// What a drive is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drive {
    /// It stays in the computer.
    Fixed,
    /// It can be taken out.
    Removable,
    /// Another computer has it.
    Network,
}

/// The icon of `of` for a square of `side` pixels: a little smaller where Windows has one drawn
/// for that size, which is sharper than one that is made to fit, or larger. `None` when Windows
/// has none, or needs too long, as it does while it deletes many files: later there may be one.
pub fn icon(of: &Of, side: u32) -> Option<Picture> {
    icon_within(PATIENCE, of, side)
}

fn icon_within(patience: Duration, of: &Of, side: u32) -> Option<Picture> {
    static ASKING: AtomicUsize = AtomicUsize::new(0);
    let of = of.clone();
    aside(
        "system icons",
        (&ASKING, MOST_ASKING),
        patience,
        &Cancel::new(),
        move || {
            let _apartment = Apartment::enter()?;
            match of {
                Of::Folder => listed(stock(SIID_FOLDER)?, side),
                Of::Drive(drive) => listed(stock(sign(drive))?, side),
                Of::Computer => listed(stock(SIID_DESKTOPPC)?, side),
                Of::Bin => listed(stock(SIID_RECYCLER)?, side),
                Of::Kind(end) => listed(of_kind(&end)?, side),
                Of::Place(known) => {
                    of_place(known, side).or_else(|| listed(stock(SIID_FOLDER)?, side))
                }
                Of::Own(path) => of_file(&path, side),
            }
        },
    )
}

/// The folder that the fonts of Windows are in.
pub fn fonts() -> PathBuf {
    PathBuf::from(places::expand("%SystemRoot%")).join("Fonts")
}

fn sign(drive: Drive) -> SHSTOCKICONID {
    match drive {
        Drive::Fixed => SIID_DRIVEFIXED,
        Drive::Removable => SIID_DRIVEREMOVE,
        Drive::Network => SIID_DRIVENET,
    }
}

/// Asks up to five times. While Windows makes its lists for this process, or adds to them, another
/// thread that asks can get nothing for what is there.
fn again<T>(mut ask: impl FnMut() -> Option<T>) -> Option<T> {
    for _ in 0..4 {
        if let Some(answer) = ask() {
            return Some(answer);
        }
        std::thread::sleep(MOMENT);
    }
    ask()
}

/// The place in the lists of Windows of an icon that everybody has.
fn stock(id: SHSTOCKICONID) -> Option<i32> {
    let mut about = SHSTOCKICONINFO {
        cbSize: size_of::<SHSTOCKICONINFO>() as u32,
        ..SHSTOCKICONINFO::default()
    };
    again(|| {
        // SAFETY: the structure is ours and says how large it is.
        unsafe { SHGetStockIconInfo(id, SHGSI_SYSICONINDEX, &raw mut about) }.ok()?;
        Some(about.iSysImageIndex)
    })
}

/// The same for files that end in `end`. The file is not looked for.
fn of_kind(end: &str) -> Option<i32> {
    // An ending can also be the number of an object, which is no kind of file.
    let is_plain = |letter: char| letter.is_alphanumeric() || "_-+!~#$".contains(letter);
    let name = if !end.is_empty() && end.chars().all(is_plain) {
        format!("file.{end}")
    } else {
        "file".to_owned()
    };
    asked(Path::new(&name), SHGFI_USEFILEATTRIBUTES)
}

fn asked(path: &Path, how: SHGFI_FLAGS) -> Option<i32> {
    let name = wide::text(wide::plain(path).as_os_str()).ok()?;
    let mut about = SHFILEINFOW::default();
    let attributes = if how == SHGFI_USEFILEATTRIBUTES {
        FILE_ATTRIBUTE_NORMAL
    } else {
        FILE_FLAGS_AND_ATTRIBUTES(0)
    };
    again(|| {
        // SAFETY: the text ends in a nul and lives through the call, and the structure is as large as
        // is said. No icon is made that would have to be given back.
        let answer = unsafe {
            SHGetFileInfoW(
                wide::pointer(&name),
                attributes,
                Some(&raw mut about),
                size_of::<SHFILEINFOW>() as u32,
                how | SHGFI_SYSICONINDEX,
            )
        };
        (answer != 0).then_some(about.iIcon)
    })
}

/// The icon that Windows has for this folder, wherever the person has it. The folder is not looked
/// for.
fn of_place(place: Known, side: u32) -> Option<Picture> {
    /// The sizes that Windows draws its own icons in.
    const DRAWN: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];
    let written = definition(place)?;
    let (file, at) = in_file(&written)?;
    let side = DRAWN.get(dots::best(&DRAWN, side)?)?;
    is_here(&file).then(|| taken_out(&file, at, *side))?
}

/// Where the list of Windows says that the icon of this folder is, as it is written there.
fn definition(place: Known) -> Option<String> {
    let mut about = KNOWNFOLDER_DEFINITION::default();
    // SAFETY: this thread is in an apartment, and the number of the folder and the structure live
    // through the calls.
    unsafe {
        let folders: IKnownFolderManager =
            CoCreateInstance(&KnownFolderManager, None, CLSCTX_INPROC_SERVER).ok()?;
        let folder = folders.GetFolder(known::id(place)).ok()?;
        folder.GetFolderDefinition(&raw mut about).ok()?;
    }
    let texts = [
        about.pszName,
        about.pszDescription,
        about.pszRelativePath,
        about.pszParsingName,
        about.pszTooltip,
        about.pszLocalizedName,
        about.pszIcon,
        about.pszSecurity,
    ];
    // SAFETY: each of them is null or a text that ends in a nul, which is ours to give back, once.
    // The one that is wanted is read before.
    unsafe {
        let icon = (!about.pszIcon.is_null()).then(|| about.pszIcon.to_string().ok());
        for text in texts {
            CoTaskMemFree(Some(text.as_ptr().cast_const().cast()));
        }
        icon.flatten()
    }
}

/// An icon as Windows writes it down: a file, a comma, and the place in that.
fn in_file(written: &str) -> Option<InFile> {
    let (file, at) = written.rsplit_once(',')?;
    let file = file.trim().trim_matches('"');
    Some((places::expand(file).into(), at.trim().parse().ok()?))
}

/// The icon that a program or a shortcut brings with it.
fn of_file(path: &Path, side: u32) -> Option<Picture> {
    let is_shortcut = |path: &Path| {
        path.extension()
            .is_some_and(|end| end.eq_ignore_ascii_case("lnk"))
    };
    if !is_here(path) {
        return None;
    }
    if !is_shortcut(path) {
        return listed(asked(path, SHGFI_FLAGS(0))?, side);
    }
    let (icon, target) = Shortcut::read(path)?.leads()?;
    if let Some((file, at)) = icon {
        return taken_out(&file, at, side);
    }
    let target = target?;
    if target.is_dir() {
        return listed(stock(SIID_FOLDER)?, side);
    }
    // Windows looks into the target of a shortcut, but not into that of the target.
    let end = target.extension().unwrap_or_default().to_string_lossy();
    if end.eq_ignore_ascii_case("exe") {
        listed(asked(&target, SHGFI_FLAGS(0))?, side)
    } else {
        listed(of_kind(&end)?, side)
    }
}

/// Whether `path` is a file on a disk of this computer. Written any other way, it could be
/// anywhere, and so could what is reached through a link.
fn is_here(path: &Path) -> bool {
    let path = wide::plain(path);
    let bytes = path.as_os_str().as_encoded_bytes();
    let [letter, b':', b'\\' | b'/', ..] = bytes else {
        return false;
    };
    // From the top, so that nothing is asked for that is behind one.
    let mut above: Vec<&Path> = path.ancestors().collect();
    above.reverse();
    let is_link = |at: &&Path| at.symlink_metadata().is_ok_and(|about| about.is_symlink());
    if !letter.is_ascii_alphabetic() {
        return false;
    }
    let root = HSTRING::from(format!(r"{}:\", char::from(*letter)));
    // SAFETY: the text ends in a nul and lives through the call.
    let kind = unsafe { GetDriveTypeW(wide::pointer(&root)) };
    [DRIVE_FIXED, DRIVE_REMOVABLE, DRIVE_RAMDISK].contains(&kind) && !above.iter().any(is_link)
}

/// What a shortcut says, as text. It is never followed.
struct Shortcut(IShellLinkW);

/// The file an icon is in, with its place there.
type InFile = (PathBuf, i32);

impl Shortcut {
    fn read(path: &Path) -> Option<Self> {
        let name = wide::text(wide::plain(path).as_os_str()).ok()?;
        let class = ShellLink;
        // SAFETY: this thread is in an apartment, and the text lives through the call. Loading
        // reads the file; only `Resolve` looks for what it leads to.
        unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&raw const class, None, CLSCTX_INPROC_SERVER).ok()?;
            let file: IPersistFile = link.cast().ok()?;
            file.Load(wide::pointer(&name), STGM_READ).ok()?;
            Some(Self(link))
        }
    }

    /// Where its icon is, when it names one, and what it leads to. `None` when any of it is not
    /// on this computer.
    fn leads(&self) -> Option<(Option<InFile>, Option<PathBuf>)> {
        let mut buffer = [0_u16; LONGEST];
        let mut at = 0;
        // SAFETY: the calls write into the buffer, whose length goes with it, and into a live
        // local.
        let icon = unsafe { self.0.GetIconLocation(&mut buffer, &raw mut at) };
        let icon = icon.ok().and_then(|()| said(&buffer));
        // As it is written, and as it was when the shortcut was made. Either could be used.
        let targets = [SLGP_RAWPATH.0 as u32, 0].map(|how| {
            let mut buffer = [0_u16; LONGEST];
            // SAFETY: as above; what else could be told is not asked for.
            let answer = unsafe { self.0.GetPath(&mut buffer, std::ptr::null_mut(), how) };
            answer.ok().and_then(|()| said(&buffer))
        });
        let all = icon.iter().chain(targets.iter().flatten());
        if !all.into_iter().all(|path| is_here(path)) {
            return None;
        }
        let [written, was] = targets;
        Some((icon.map(|icon| (icon, at)), was.or(written)))
    }
}

/// The path in `buffer`, with the names of variables in it filled in.
fn said(buffer: &[u16]) -> Option<PathBuf> {
    let length = buffer.iter().position(|unit| *unit == 0)?;
    let text = String::from_utf16_lossy(buffer.get(..length)?);
    (!text.is_empty()).then(|| places::expand(&text).into())
}

/// The icon with the number `at` in `file`.
fn taken_out(file: &Path, at: i32, side: u32) -> Option<Picture> {
    let name = wide::text(file.as_os_str()).ok()?;
    let mut icon = HICON::default();
    // SAFETY: the text lives through the call, and the icon is ours afterwards. The file is read
    // as data.
    let answer = unsafe {
        SHDefExtractIconW(
            wide::pointer(&name),
            at,
            0,
            Some(&raw mut icon),
            None,
            side.clamp(16, 256),
        )
    };
    (answer.is_ok() && !icon.is_invalid()).then(|| Sign(icon).read())?
}

/// The icon at the place `at` in the lists of Windows, in the size that is best for `side`.
fn listed(at: i32, side: u32) -> Option<Picture> {
    let lists = [SHIL_SMALL, SHIL_LARGE, SHIL_EXTRALARGE, SHIL_JUMBO].map(|which| {
        let (mut wide, mut high) = (0, 0);
        // SAFETY: the list is counted by its object, and the sizes are written into live locals.
        unsafe {
            let list: IImageList = again(|| SHGetImageList(which as i32).ok())?;
            list.GetIconSize(&raw mut wide, &raw mut high).ok()?;
            Some((list, u32::try_from(wide.max(high)).ok()?))
        }
    });
    let lists: Vec<(IImageList, u32)> = lists.into_iter().flatten().collect();
    let sizes: Vec<u32> = lists.iter().map(|(_, size)| *size).collect();
    let best = dots::best(&sizes, side)?;
    let drawn = |place: usize| {
        let (list, size) = lists.get(place)?;
        // SAFETY: as above; the icon is ours.
        let icon = || unsafe { list.GetIcon(at, ILD_TRANSPARENT.0) }.ok();
        Some((Sign(again(icon)?).read()?, *size))
    };
    let (picture, _) = drawn(best)?;
    let smaller = best.checked_sub(1);
    // One that was never drawn that large lies small in the corner of an empty square.
    match smaller.and_then(|place| Some((place, *sizes.get(place)?))) {
        Some((place, size)) if lies_in_corner(&picture, size) => {
            drawn(place).map(|(picture, _)| picture)
        }
        _ => Some(picture),
    }
}

/// Whether there is nothing in `picture` but in a square of `side` at its start.
fn lies_in_corner(picture: &Picture, side: u32) -> bool {
    let [width, _] = picture.size;
    let (pixels, _) = picture.rgba.as_chunks::<4>();
    width > side
        && pixels.iter().enumerate().all(|(at, [.., alpha])| {
            let at = at as u32;
            *alpha == 0 || (at % width < side && at / width < side)
        })
}

/// An icon that is given back.
struct Sign(HICON);

impl Sign {
    fn read(&self) -> Option<Picture> {
        let mut about = ICONINFO::default();
        // SAFETY: the icon is ours, and the answer is written into a live local. Both pictures in
        // it are ours then, and given back by their type.
        unsafe { GetIconInfo(self.0, &raw mut about) }.ok()?;
        let (colour, mask) = (of_bitmap(about.hbmColor), of_bitmap(about.hbmMask));
        let mut picture = colour?.read_plain()?;
        // Old ones say in a second picture where nothing is: white there is clear.
        if picture
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .all(|it| it[3] == 255)
            && let Some(mask) = mask.and_then(|mask| mask.read_plain())
            && mask.size == picture.size
        {
            let (pixels, _) = picture.rgba.as_chunks_mut::<4>();
            for (pixel, mask) in pixels.iter_mut().zip(mask.rgba.as_chunks::<4>().0) {
                if mask[0] > 127 {
                    *pixel = [0; 4];
                }
            }
        }
        Some(picture)
    }
}

fn of_bitmap(bitmap: HBITMAP) -> Option<Bitmap> {
    (!bitmap.is_invalid()).then_some(Bitmap(bitmap))
}

impl Drop for Sign {
    fn drop(&mut self) {
        // SAFETY: it is ours, and nothing holds it any more.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use windows::core::PCWSTR;

    use super::*;

    /// What Windows answers, however busy the computer is with the other tests.
    fn icon(of: &Of, side: u32) -> Option<Picture> {
        icon_within(Duration::from_secs(60), of, side)
    }

    /// How many different colours there are, which tells a drawing from an empty square.
    fn colours(picture: &Picture) -> usize {
        let (pixels, _) = picture.rgba.as_chunks::<4>();
        let seen = pixels.iter().filter(|it| it[3] > 0);
        seen.collect::<std::collections::HashSet<_>>().len()
    }

    #[test]
    fn an_icon_in_the_corner_of_a_large_square_is_known() {
        let mut picture = Picture {
            size: [8, 8],
            rgba: vec![0; 256],
        };
        picture.rgba.as_chunks_mut::<4>().0[9] = [1, 2, 3, 255];
        assert!(lies_in_corner(&picture, 4));
        picture.rgba.as_chunks_mut::<4>().0[60] = [1, 2, 3, 255];
        assert!(!lies_in_corner(&picture, 4));
        assert!(!lies_in_corner(&picture, 8));
    }

    #[test]
    fn only_a_letter_and_a_drive_of_this_computer_is_here() {
        for away in [
            r"\\server\share\a.ico",
            r"\\?\UNC\server\share\a.ico",
            r"\\server@SSL\share\a.dll",
            r"//server/share/a.ico",
            r"\\.\pipe\a",
            "a.ico",
            "C:a.ico",
            "",
        ] {
            assert!(!is_here(Path::new(away)), "{away}");
        }
        assert!(is_here(&std::env::temp_dir()));
        let folder = maia_testkit::TempFolder::new();
        let (real, link) = (folder.path().join("real"), folder.path().join("link"));
        std::fs::create_dir(&real).unwrap();
        super::super::links::new(&real, &link).unwrap();
        assert!(is_here(&real.join("a.exe")));
        assert!(!is_here(&link) && !is_here(&link.join("a.exe")));
    }

    #[test]
    fn folders_kinds_and_drives_have_icons_at_every_size() {
        let drives = [Drive::Fixed, Drive::Removable, Drive::Network];
        let kinds = [
            "txt",
            "zip",
            "",
            "no-such-kind",
            "{645ff040-5081-101b-9f08-00aa002f954e}",
        ];
        let all = [Of::Folder, Of::Computer, Of::Bin]
            .into_iter()
            .chain(drives.map(Of::Drive))
            .chain(kinds.map(|kind| Of::Kind(kind.into())));
        for of in all {
            for side in [16, 18, 27, 36, 48, 96, 256] {
                let picture = icon(&of, side);
                let picture = picture.unwrap_or_else(|| panic!("{of:?} {side}"));
                let [wide, high] = picture.size;
                assert!((16..=256).contains(&wide.max(high)), "{of:?} {side}");
                assert!(colours(&picture) > 1, "{of:?} {side}");
            }
        }
    }

    #[test]
    fn the_folders_of_a_person_have_icons_of_their_own() {
        let plain = icon(&Of::Folder, 32).unwrap();
        let places = [
            Known::Desktop,
            Known::Downloads,
            Known::Documents,
            Known::Music,
            Known::Pictures,
            Known::Videos,
        ];
        let mut seen = vec![plain];
        for place in places {
            let own = icon(&Of::Place(place), 32).unwrap();
            assert!(colours(&own) > 1, "{place:?}");
            assert!(!seen.contains(&own), "{place:?} looks like another folder");
            seen.push(own);
        }
    }

    #[test]
    fn where_an_icon_is_can_be_read() {
        let read = |written| in_file(written).map(|(file, at)| (file.into_os_string(), at));
        let is = |file: &str, at| Some((file.into(), at));
        assert_eq!(read(r"C:\a b\c.dll,-184"), is(r"C:\a b\c.dll", -184));
        assert_eq!(read(r#""C:\a,b\c.dll", 3"#), is(r"C:\a,b\c.dll", 3));
        assert_eq!(read(r"C:\c.dll"), None);
        assert_eq!(read(r"C:\c.dll,x"), None);
        let (file, _) = in_file(r"%SystemRoot%\system32\imageres.dll,-184").unwrap();
        assert!(is_here(&file));
        let (away, _) = in_file(r"\\server.invalid\share\a.dll,-1").unwrap();
        assert!(!is_here(&away));
    }

    #[test]
    fn as_many_as_may_ask_at_once_all_get_an_answer() {
        let program = PathBuf::from(places::expand("%SystemRoot%")).join("explorer.exe");
        let ask = |turn: usize| {
            let kind = Of::Kind(format!("kind{turn}"));
            let all = [Of::Own(program.clone()), Of::Folder, kind];
            all.iter().all(|of| icon(of, 32).is_some())
        };
        std::thread::scope(|scope| {
            // The other tests ask as well.
            let asking = [0, 1].map(|turn| scope.spawn(move || (0..20).all(|_| ask(turn))));
            for one in asking {
                assert!(one.join().unwrap());
            }
        });
    }

    #[test]
    fn a_program_has_its_own_and_a_shortcut_that_leads_away_none() {
        let folder = maia_testkit::TempFolder::new();
        let windows = PathBuf::from(places::expand("%SystemRoot%"));
        let own = icon(&Of::Own(windows.join("explorer.exe")), 32).unwrap();
        assert_ne!(Some(&own), icon(&Of::Kind("exe".into()), 32).as_ref());
        let shortcut = |name: &str, target: &str, drawn: Option<&str>| {
            let path = folder.path().join(name);
            let _apartment = Apartment::enter().unwrap();
            let text = |text: &str| HSTRING::from(text);
            let class = ShellLink;
            // SAFETY: every text lives through its call.
            unsafe {
                let link: IShellLinkW =
                    CoCreateInstance(&raw const class, None, CLSCTX_INPROC_SERVER).unwrap();
                link.SetPath(PCWSTR(text(target).as_ptr())).unwrap();
                if let Some(drawn) = drawn {
                    link.SetIconLocation(PCWSTR(text(drawn).as_ptr()), 0)
                        .unwrap();
                }
                let file: IPersistFile = link.cast().unwrap();
                file.Save(PCWSTR(text(path.to_str().unwrap()).as_ptr()), true)
                    .unwrap();
            }
            path
        };
        let explorer = windows.join("explorer.exe");
        let explorer = explorer.to_str().unwrap();
        let good = shortcut("good.lnk", explorer, None);
        assert_eq!(icon(&Of::Own(good), 32), Some(own));
        let drawn = shortcut("drawn.lnk", r"C:\nothing.txt", Some(explorer));
        assert!(icon(&Of::Own(drawn), 32).is_some());
        for (at, (target, drawn)) in [
            (r"\\server.invalid\share\a.exe", None),
            (explorer, Some(r"\\server.invalid\share\a.ico")),
        ]
        .into_iter()
        .enumerate()
        {
            let away = shortcut(&format!("away{at}.lnk"), target, drawn);
            let begun = std::time::Instant::now();
            assert_eq!(icon(&Of::Own(away), 32), None, "{target}");
            assert!(begun.elapsed() < Duration::from_secs(1), "nobody was asked");
        }
        assert_eq!(icon(&Of::Own(folder.path().join("gone.exe")), 32), None);
    }
}
