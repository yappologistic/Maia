//! The icons that macOS shows for files, folders and drives, and its signs for buttons.
//!
//! Icons are asked for by kind: macOS is told the end of a name and never sees the file. Only an
//! application, or a folder that somebody gave an icon or a colour, has an icon of its own. macOS
//! reads that as a picture; nothing is run. It can take long, so it is asked from a thread of its
//! own.
//!
//! The signs are SF Symbols. They belong to Apple and never come with Maia: they are drawn here
//! where the Mac has them, as large pictures of how much of each dot they cover.

mod label;
mod page;

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use objc2::encode::{Encode, Encoding, RefEncode};
use objc2::msg_send;
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::NSString;

use super::desktop::{drawn_for, workspace};
use crate::sys::aside::aside;
use crate::work::Cancel;

pub use page::page;

/// Threads that may ask at once. What hangs takes one for good with every try, and is tried three
/// times.
const MOST_ASKING: usize = 12;
/// How long an icon may take. Something else is shown when it takes longer.
const PATIENCE: Duration = Duration::from_secs(3);
/// Where macOS has the icons of drives. They are not in any list that can be asked.
const INTERNAL: &str =
    "/System/Library/Extensions/IOStorageFamily.kext/Contents/Resources/Internal.icns";
const EXTERNAL: &str =
    "/System/Library/Extensions/IOStorageFamily.kext/Contents/Resources/External.icns";
const SERVER: &str =
    "/System/Library/CoreServices/CoreTypes.bundle/Contents/Resources/GenericFileServerIcon.icns";
const BADGE: &str =
    "/System/Library/CoreServices/CoreTypes.bundle/Contents/Resources/AliasBadgeIcon.icns";
/// The largest side of a picture.
const LARGEST: u32 = 2048;
/// In a picture red, green, blue and alpha follow each other, and the first three are multiplied by
/// the last.
const MULTIPLIED_ALPHA_LAST: u32 = 1;
/// What is drawn goes over what is there.
const OVER: usize = 2;
/// How bold signs can be: as fonts count it, and as `AppKit` does.
const WEIGHTS: [(u16, f64); 4] = [(400, 0.0), (500, 0.23), (700, 0.4), (800, 0.56)];
/// The size beside text that signs on buttons have.
const MEDIUM: isize = 2;
/// How large signs are drawn: the size of the text in points, and the dots to a point.
const TEXT: f64 = 100.0;
const DOTS: f64 = 4.0;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: *const NSString;
    fn CGColorSpaceCreateWithName(name: *const NSString) -> *mut c_void;
    fn CGColorSpaceRelease(space: *mut c_void);
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits: usize,
        row: usize,
        space: *mut c_void,
        kind: u32,
    ) -> *mut Drawing;
    fn CGContextRelease(context: *mut Drawing);
    fn CGContextScaleCTM(context: *mut Drawing, x: f64, y: f64);
}

/// A picture that is being drawn, as Core Graphics has it.
#[repr(C)]
struct Drawing {
    _nothing: [u8; 0],
}

// SAFETY: this is how the runtime of Objective-C writes a pointer to that type.
unsafe impl RefEncode for Drawing {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGContext", &[]));
}

/// A place in points, as macOS has it on a computer with 64 bits. So are the next two.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Point {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Size {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Rect {
    origin: Point,
    size: Size,
}

// SAFETY: this and the next two have the fields of the types with these names, in their order.
unsafe impl Encode for Point {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
}

// SAFETY: as above.
unsafe impl Encode for Size {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
}

// SAFETY: as above.
unsafe impl Encode for Rect {
    const ENCODING: Encoding = Encoding::Struct("CGRect", &[Point::ENCODING, Size::ENCODING]);
}

/// Whose icon it is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Of {
    /// Any folder.
    Folder,
    /// A folder with this ending, like [`Of::Package`], and a colour label, by its place among red,
    /// orange, yellow, green, blue, purple and gray. Before macOS 26 the label is not seen in it.
    Labelled(String, usize),
    /// A folder with this ending. Where that says that it is one thing for people it has the icon
    /// of its kind, and any other is [`Without::Plain`].
    Package(String),
    /// Any file with this ending, without the dot; empty for one that has none. One that nobody knows
    /// is [`Without::Plain`].
    Kind(String),
    /// Any file that is a program without an ending.
    Program,
    /// A folder that everybody has.
    Place(Place),
    /// This very application or folder, or what leads to something, with the arrow on it.
    Own(PathBuf),
    /// What lies over the icon of something that leads elsewhere, in a picture as large as that.
    Link,
    /// A drive.
    Drive(Drive),
    /// The computer itself, where its drives are.
    Computer,
    /// The Trash.
    Bin,
}

/// A folder that everybody has, by what the Finder draws on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// What lies on the desktop.
    Desktop,
    /// What was fetched from the internet.
    Downloads,
    /// Documents.
    Documents,
    /// Music.
    Music,
    /// Pictures.
    Pictures,
    /// Films.
    Movies,
    /// What other people on this computer may see.
    Public,
}

impl Place {
    /// What macOS calls its icon, in four letters. That names the picture and no folder of the
    /// person's, so there is nothing that macOS would ask permission for.
    fn code(self) -> &'static str {
        match self {
            Self::Desktop => "'tDsk'",
            Self::Downloads => "'tDwn'",
            Self::Documents => "'tDoc'",
            Self::Music => "'tMus'",
            Self::Pictures => "'tPic'",
            Self::Movies => "'tMov'",
            Self::Public => "'tPub'",
        }
    }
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

/// Red, green, blue and alpha, one byte each, rows from the top. Not multiplied by the alpha.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Width and height.
    pub size: [u32; 2],
    /// Its pixels.
    pub rgba: Vec<u8>,
}

/// Why there is no icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Without {
    /// It has none of its own, and one of its kind is shown for it.
    Plain,
    /// macOS needs too long, or cannot say. Later there may be one.
    Later,
}

/// The icon of `of` with a side of `side` pixels, for a `dark` window or a light one. Blocks.
pub fn icon(of: &Of, side: u32, dark: bool) -> Result<Picture, Without> {
    static ASKING: AtomicUsize = AtomicUsize::new(0);
    let of = of.clone();
    let side = side.clamp(1, LARGEST);
    let picture = aside(
        "system icons",
        (&ASKING, MOST_ASKING),
        PATIENCE,
        &Cancel::new(),
        move || {
            autoreleasepool(|_| {
                let is_plain = match &of {
                    Of::Own(path) => is_plain(path),
                    Of::Kind(end) => is_nobodys(end),
                    Of::Package(end) => package(end).is_none(),
                    _ => false,
                };
                if is_plain {
                    return Some(Err(Without::Plain));
                }
                let image = image(&of)?;
                // An icon has another drawing for twice as many dots to a point, with finer lines.
                let dots = if side >= 32 && side.is_multiple_of(2) {
                    2.0
                } else {
                    1.0
                };
                let points = f64::from(side) / dots;
                let size = Size {
                    width: points,
                    height: points,
                };
                let mut rgba = Vec::new();
                drawn_for(dark, || draw(&image, size, dots, &mut rgba))?;
                straighten(&mut rgba);
                if let Of::Labelled(_, which) = of
                    && label::is_shown()
                {
                    label::colour(&mut rgba, which);
                }
                Some(Ok(Picture {
                    size: [side; 2],
                    rgba,
                }))
            })
        },
    );
    picture.unwrap_or(Err(Without::Later))
}

/// Folders of macOS itself with a sign on them, at the top of the drive and in the home folder. Those
/// for documents and the like are a [`Place`].
const MARKED: [&str; 6] = [
    "/Applications",
    "/Applications/Utilities",
    "/Library",
    "/System",
    "/Users",
    "/Users/Shared",
];
const MARKED_AT_HOME: [&str; 2] = ["Applications", "Library"];

fn is_marked(path: &Path) -> bool {
    let is_home = |path: &Path| path.parent() == Some(Path::new("/Users"));
    let at_home = || {
        let is_one = MARKED_AT_HOME.iter().any(|name| path.ends_with(name));
        is_one && path.parent().is_some_and(is_home)
    };
    MARKED.iter().any(|marked| path == Path::new(marked)) || is_home(path) || at_home()
}

/// Whether what is at `path` has the icon that any such folder has. The Finder notes beside a
/// folder whether it was given another icon. An application always has its own.
fn is_plain(path: &Path) -> bool {
    /// Where the note is: 32 bytes, of which the ninth are flags.
    const NOTE: &str = "com.apple.FinderInfo";
    const GIVEN_ICON: u8 = 0x04;
    if path.extension().is_some_and(|end| end == "app") || is_marked(path) || path.is_symlink() {
        return false;
    }
    let mut note = [0_u8; 32];
    match rustix::fs::getxattr(path, NOTE, &mut note[..]) {
        Ok(_) => note[8] & GIVEN_ICON == 0,
        Err(_) => path.is_dir(),
    }
}

fn image(of: &Of) -> Option<Retained<AnyObject>> {
    match of {
        Of::Folder => of_type(&*named_type("public.folder")?),
        Of::Package(end) => of_type(&*package(end)?),
        Of::Labelled(end, _) => of_type(&*package(end).or_else(|| named_type("public.folder"))?),
        Of::Kind(end) => of_type(&*kind(end).or_else(|| named_type("public.data"))?),
        Of::Drive(drive) => {
            let file = match drive {
                Drive::Fixed => INTERNAL,
                Drive::Removable => EXTERNAL,
                Drive::Network => SERVER,
            };
            in_file(file).or_else(|| of_type(&*named_type("public.volume")?))
        }
        Of::Program => of_type(&*named_type("public.unix-executable")?),
        Of::Place(place) => coded(place.code()),
        Of::Link => in_file(BADGE),
        Of::Computer => named("NSComputer"),
        Of::Bin => named("NSTrashEmpty"),
        Of::Own(path) => {
            // For what is not there macOS has the icon of any file.
            (path.is_dir() || path.is_symlink()).then_some(())?;
            let path = NSString::from_str(path.to_str()?);
            // SAFETY: the object has this method, which takes a path and gives an image.
            unsafe { msg_send![&*workspace()?, iconForFile: &*path] }
        }
    }
}

/// The icon that macOS knows by four letters.
fn coded(code: &str) -> Option<Retained<AnyObject>> {
    // SAFETY: the object has this method, which takes a text and gives an image.
    unsafe { msg_send![&*workspace()?, iconForFileType: &*NSString::from_str(code)] }
}

/// The icon in a file of macOS itself.
fn in_file(file: &str) -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"NSImage")?;
    // SAFETY: the class can be made one of from a path, and gives nil for one that it cannot read.
    unsafe {
        let new: Allocated<AnyObject> = msg_send![class, alloc];
        msg_send![new, initWithContentsOfFile: &*NSString::from_str(file)]
    }
}

/// One that has a name in macOS.
fn named(name: &str) -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"NSImage")?;
    // SAFETY: the class has this method, which takes a text and gives an image or nil.
    unsafe { msg_send![class, imageNamed: &*NSString::from_str(name)] }
}

fn of_type(kind: &AnyObject) -> Option<Retained<AnyObject>> {
    // SAFETY: the object has this method since macOS 11, which takes a type and gives an image.
    unsafe { msg_send![&*workspace()?, iconForContentType: kind] }
}

fn named_type(name: &str) -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"UTType")?;
    // SAFETY: the class has this method, which takes a text and gives a type or nil.
    unsafe { msg_send![class, typeWithIdentifier: &*NSString::from_str(name)] }
}

/// The type of files that end in `end`. For an ending that nobody knows macOS makes one up, which
/// has the icon of any file.
fn kind(end: &str) -> Option<Retained<AnyObject>> {
    if end.is_empty() {
        return None;
    }
    let class = AnyClass::get(c"UTType")?;
    // SAFETY: as above.
    unsafe { msg_send![class, typeWithFilenameExtension: &*NSString::from_str(end)] }
}

/// Whether nobody has said what files that end in `end` are, and no program opens them. They have the
/// icon of any file, which is drawn once for all of them.
fn is_nobodys(end: &str) -> bool {
    let Some(kind) = kind(end) else {
        return false;
    };
    // SAFETY: a type says whether it was made up, and the other object has this method since macOS 12,
    // which takes a type and gives an address or nil.
    unsafe {
        let made_up: bool = msg_send![&*kind, isDynamic];
        let opens: Option<Retained<AnyObject>> = match workspace() {
            Some(workspace) if made_up => {
                msg_send![&*workspace, URLForApplicationToOpenContentType: &*kind]
            }
            _ => return false,
        };
        opens.is_none()
    }
}

/// The type of folders that end in `end` and are one thing for people, where somebody has made
/// that known.
fn package(end: &str) -> Option<Retained<AnyObject>> {
    let (class, wider) = (AnyClass::get(c"UTType")?, named_type("com.apple.package")?);
    // SAFETY: the class has this method, which takes a text and a type and gives a type or nil. A
    // type says whether it was made up.
    unsafe {
        let kind: Option<Retained<AnyObject>> = msg_send![
            class,
            typeWithFilenameExtension: &*NSString::from_str(end),
            conformingToType: &*wider
        ];
        kind.filter(|kind| !msg_send![&**kind, isDynamic])
    }
}

/// Draws all of `image` over nothing, `size` points large with `dots` to a point, each side. `rgba`
/// is the picture then, of as many pixels across and down as is returned.
fn draw(image: &AnyObject, size: Size, dots: f64, rgba: &mut Vec<u8>) -> Option<[u32; 2]> {
    let class = AnyClass::get(c"NSGraphicsContext")?;
    let [wide, high] = [size.width, size.height]
        .map(|side| (side * dots).round().clamp(1.0, f64::from(LARGEST)) as u32);
    let (width, height) = (usize::try_from(wide).ok()?, usize::try_from(high).ok()?);
    rgba.clear();
    rgba.resize(width * height * 4, 0);
    // SAFETY: the space for colours lives until the drawing is made, which keeps it. The drawing
    // writes into `rgba`, which has the rows and columns that are said and outlives it: it is let
    // go before the pixels are read. The rest are methods that the classes have, with the types
    // that are written here. What is drawn into belongs to this thread alone, and is as before
    // afterwards.
    unsafe {
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let drawing = CGBitmapContextCreate(
            rgba.as_mut_ptr().cast(),
            width,
            height,
            8,
            width * 4,
            space,
            MULTIPLIED_ALPHA_LAST,
        );
        CGColorSpaceRelease(space);
        if drawing.is_null() {
            return None;
        }
        CGContextScaleCTM(drawing, dots, dots);
        let into: Option<Retained<AnyObject>> =
            msg_send![class, graphicsContextWithCGContext: drawing, flipped: false];
        if let Some(into) = into {
            let _: () = msg_send![class, saveGraphicsState];
            let _: () = msg_send![class, setCurrentContext: &*into];
            let whole = Rect {
                origin: Point::default(),
                size,
            };
            let _: () = msg_send![
                image,
                drawInRect: whole,
                fromRect: Rect::default(),
                operation: OVER,
                fraction: 1.0_f64
            ];
            let _: () = msg_send![class, restoreGraphicsState];
        }
        CGContextRelease(drawing);
    }
    Some([wide, high])
}

/// Colours as they are, of pixels where they were multiplied by the alpha.
fn straighten(rgba: &mut [u8]) {
    let (pixels, _) = rgba.as_chunks_mut::<4>();
    for [red, green, blue, alpha] in pixels {
        let whole = u32::from(*alpha).max(1);
        for colour in [red, green, blue] {
            let plain = (u32::from(*colour) * 255 + whole / 2) / whole;
            *colour = u8::try_from(plain).unwrap_or(u8::MAX);
        }
    }
}

/// A sign for buttons, drawn large.
#[derive(Clone, Debug, PartialEq)]
pub struct Symbol {
    /// Width and height of the picture.
    pub size: [u32; 2],
    /// How much of each dot it covers, rows from the top.
    pub cover: Vec<u8>,
    /// The middle of what macOS lines up with other signs and with words, in dots from the left and
    /// the top. A badge can stand out of that.
    pub middle: [f32; 2],
    /// The size of the text it goes with, in dots.
    pub text: f32,
}

/// The signs called `names`, each with how bold it is as fonts count that, and each `None` where
/// this macOS has no such one: what `each` makes of them. All of them together take a while, and
/// memory that is asked for and let go for each would stay with Maia, so there is one picture that all
/// are drawn into, and none is there any more when the next one comes.
pub fn symbols<T>(names: &[(&str, u16)], mut each: impl FnMut(Option<Symbol>) -> T) -> Vec<T> {
    let mut rgba = Vec::new();
    let mut one = |(name, bold): &(&str, u16)| {
        autoreleasepool(|_| drawn_for(false, || symbol(name, *bold, &mut rgba)))
    };
    names.iter().map(|name| each(one(name))).collect()
}

/// What `AppKit` calls the weight that fonts call `bold`.
fn weight(bold: u16) -> f64 {
    let known = WEIGHTS.iter().find(|(known, _)| bold <= *known);
    known.or(WEIGHTS.last()).map_or(0.0, |(_, weight)| *weight)
}

fn symbol(name: &str, bold: u16, rgba: &mut Vec<u8>) -> Option<Symbol> {
    let (images, how) = (
        AnyClass::get(c"NSImage")?,
        AnyClass::get(c"NSImageSymbolConfiguration")?,
    );
    // SAFETY: the classes have these methods since macOS 11, with the types that are written here;
    // what they give is an object or nil.
    let (image, size, lined_up) = unsafe {
        let image: Option<Retained<AnyObject>> = msg_send![
            images,
            imageWithSystemSymbolName: &*NSString::from_str(name),
            accessibilityDescription: Option::<&NSString>::None
        ];
        let how: Option<Retained<AnyObject>> = msg_send![
            how,
            configurationWithPointSize: TEXT,
            weight: weight(bold),
            scale: MEDIUM
        ];
        let image: Option<Retained<AnyObject>> =
            msg_send![&*image?, imageWithSymbolConfiguration: &*how?];
        let image = image?;
        let size: Size = msg_send![&*image, size];
        let lined_up: Rect = msg_send![&*image, alignmentRect];
        (image, size, lined_up)
    };
    let drawn = draw(&image, size, DOTS, rgba)?;
    let (pixels, _) = rgba.as_chunks::<4>();
    // AppKit counts from the bottom.
    let middle = [
        lined_up.origin.x + lined_up.size.width / 2.0,
        size.height - lined_up.origin.y - lined_up.size.height / 2.0,
    ];
    Some(Symbol {
        size: drawn,
        cover: pixels.iter().map(|[.., alpha]| *alpha).collect(),
        middle: middle.map(|it| (it * DOTS) as f32),
        text: (TEXT * DOTS) as f32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether anything of it can be seen.
    fn is_drawn(picture: &Picture) -> bool {
        let (pixels, _) = picture.rgba.as_chunks::<4>();
        pixels.iter().any(|[.., alpha]| *alpha > 200)
    }

    #[test]
    fn everything_has_an_icon_as_large_as_asked_for() {
        let text = Path::new("/System/Applications/TextEdit.app");
        for of in [
            Of::Folder,
            Of::Labelled(String::new(), 0),
            Of::Package("app".into()),
            Of::Kind("txt".into()),
            Of::Kind(String::new()),
            Of::Program,
            Of::Own(text.into()),
            Of::Drive(Drive::Fixed),
            Of::Drive(Drive::Removable),
            Of::Drive(Drive::Network),
            Of::Computer,
            Of::Bin,
        ] {
            for side in [16, 33, 256] {
                let icon = icon(&of, side, false).unwrap_or_else(|why| panic!("{of:?}: {why:?}"));
                assert_eq!(icon.size, [side; 2], "{of:?}");
                assert_eq!(icon.rgba.len(), (side * side * 4) as usize);
                assert!(is_drawn(&icon), "{of:?} {side}");
            }
        }
        let of = |of: &Of| icon(of, 32, false).unwrap();
        let folder = of(&Of::Folder);
        for end in ["", "no such ending"] {
            let plain = icon(&Of::Package(end.into()), 32, false);
            assert_eq!(plain, Err(Without::Plain), "{end}");
        }
        assert_ne!(of(&Of::Package("app".into())), folder);
        let red = of(&Of::Labelled("2".into(), 0));
        assert_eq!(red != folder, label::is_shown());
        let document = Of::Labelled("rtfd".into(), 0);
        assert_eq!(of(&document), of(&Of::Package("rtfd".into())), "no folder");
        assert_ne!(of(&Of::Kind("txt".into())), of(&Of::Kind("mp3".into())));
        let nobodys = Of::Kind("no-such-ending".into());
        assert_eq!(icon(&nobodys, 32, false), Err(Without::Plain));
        assert_ne!(of(&Of::Own(text.into())), of(&Of::Package("app".into())));
    }

    #[test]
    fn the_folders_that_everybody_has_have_a_sign_on_them() {
        let of = |of: &Of| icon(of, 64, false).unwrap();
        let places = [
            Place::Desktop,
            Place::Downloads,
            Place::Documents,
            Place::Music,
            Place::Pictures,
            Place::Movies,
            Place::Public,
        ];
        let mut all = vec![of(&Of::Folder), of(&Of::Kind(String::new()))];
        for place in places {
            let icon = of(&Of::Place(place));
            assert!(is_drawn(&icon) && !all.contains(&icon), "{place:?}");
            all.push(icon);
        }
    }

    #[test]
    fn folders_of_macos_itself_have_their_own() {
        for marked in [
            "/Applications",
            "/Users",
            "/Users/somebody",
            "/Users/x/Library",
        ] {
            assert!(is_marked(Path::new(marked)), "{marked}");
        }
        for plain in ["/", "/Library/Fonts", "/Users/x/Code", "/Volumes/Library"] {
            assert!(!is_marked(Path::new(plain)), "{plain}");
        }
        let plain = icon(&Of::Folder, 64, false).unwrap();
        for marked in ["/Applications", "/Users"] {
            let own = icon(&Of::Own(marked.into()), 64, false).unwrap();
            assert_ne!(own, plain, "{marked}");
        }
    }

    #[test]
    fn a_link_has_a_badge_that_leaves_the_icon_to_be_seen() {
        let badge = icon(&Of::Link, 64, false).unwrap();
        let (pixels, _) = badge.rgba.as_chunks::<4>();
        let clear = pixels.iter().filter(|[.., alpha]| *alpha == 0).count();
        assert!(is_drawn(&badge) && clear > pixels.len() / 2, "{clear}");
    }

    #[test]
    fn what_leads_to_a_folder_has_its_icon_with_an_arrow_on_it() {
        let link = std::env::temp_dir().join(format!("maia-link-{}", std::process::id()));
        std::os::unix::fs::symlink(std::env::temp_dir(), &link).unwrap();
        let (own, plain) = (
            icon(&Of::Own(link.clone()), 64, false).unwrap(),
            icon(&Of::Folder, 64, false).unwrap(),
        );
        std::fs::remove_file(&link).unwrap();
        // The arrow is at the left below, and the rest is the folder.
        let differs = |x: u32, y: u32| {
            let at = ((y * 64 + x) * 4) as usize;
            own.rgba[at..at + 4] != plain.rgba[at..at + 4]
        };
        assert!((0..32).any(|x| (32..64).any(|y| differs(x, y))));
        assert!(!(40..64).any(|x| (0..32).any(|y| differs(x, y))));
    }

    #[test]
    fn a_folder_has_an_icon_of_its_own_only_when_it_was_given_one() {
        let folder = std::env::temp_dir().join(format!("maia-icons-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let own = |path: &Path| icon(&Of::Own(path.into()), 32, false);
        let note = |at: usize, flag: u8| {
            let mut note = [0; 32];
            note[at] = flag;
            let flags = rustix::fs::XattrFlags::empty();
            rustix::fs::setxattr(&folder, "com.apple.FinderInfo", &note, flags).unwrap();
        };
        assert_eq!(own(&folder), Err(Without::Plain));
        note(8, 0x04);
        assert!(own(&folder).is_ok());
        // macOS has no other icon for one with a colour label.
        note(9, 0x0c);
        assert_eq!(own(&folder), Err(Without::Plain));
        // One that is only a locked name.
        note(8, 0x10);
        assert_eq!(own(&folder), Err(Without::Plain));
        std::fs::remove_dir(&folder).unwrap();
        assert_eq!(own(&folder), Err(Without::Later), "it is gone");
    }

    #[test]
    fn colours_are_those_before_the_alpha() {
        let mut pixels = [128, 64, 0, 128, 10, 20, 30, 255, 0, 0, 0, 0];
        straighten(&mut pixels);
        assert_eq!(pixels, [255, 128, 0, 128, 10, 20, 30, 255, 0, 0, 0, 0]);
    }

    #[test]
    fn a_sign_is_drawn_and_one_that_is_not_there_is_left_out() {
        let signs = symbols(
            &[("folder", 400), ("no.such.sign", 400), ("trash", 400)],
            |sign| sign,
        );
        let [Some(folder), None, Some(trash)] = &signs[..] else {
            panic!("{:?}", signs.iter().map(Option::is_some));
        };
        for sign in [folder, trash] {
            let [wide, high] = sign.size;
            assert_eq!(sign.cover.len(), (wide * high) as usize);
            assert!(sign.cover.contains(&255) && sign.cover.contains(&0));
            let [across, down] = sign.middle;
            assert!((across / wide as f32 - 0.5).abs() < 0.2, "{across}");
            assert!((down / high as f32 - 0.5).abs() < 0.2, "{down}");
        }
    }
}
