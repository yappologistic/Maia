use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, chown, symlink};

use rustix::fs::{XattrFlags, getxattr, setxattr};

use super::replace::Way;
use super::*;
use crate::testing::Folder;

fn no_trash(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

fn save(edit: &mut Edit, text: &str) -> Result<Before, Unsaved> {
    edit.save(text, Anyway::No, no_trash)
}

#[test]
fn a_file_keeps_how_it_was_written() {
    let folder = Folder::new("edit-written");
    let cases: [(&[u8], &str, &str, &[u8]); 9] = [
        (
            b"[a]\r\nk=1\r\n",
            "[a]\nk=1\n",
            "[a]\nk=2\nj=3\n",
            b"[a]\r\nk=2\r\nj=3\r\n",
        ),
        // One line that was pasted from Windows is no Windows file.
        (
            b"set -e\r\nls\n",
            "set -e\r\nls\n",
            "set -e\r\nls\npwd\n",
            b"set -e\r\nls\npwd\n",
        ),
        (b"a\rb\r\n", "a\rb\r\n", "a\rc\r\n", b"a\rc\r\n"),
        (b"x\ny", "x\ny", "x\nz", b"x\nz"),
        (b"\xef\xbb\xbfa\r\nb", "a\nb", "a\nc", b"\xef\xbb\xbfa\r\nc"),
        (
            b"\xff\xfea\0\r\0\n\0",
            "a\n",
            "b\nc",
            b"\xff\xfeb\0\r\0\n\0c\0",
        ),
        (b"\xfe\xff\0a\0\n", "a\n", "\u{e9}\n", b"\xfe\xff\0\xe9\0\n"),
        (
            b"caf\xe9 au lait\n",
            "café au lait\n",
            "thé: 2 €\n",
            b"th\xe9: 2 \x80\n",
        ),
        (b"", "", "new\n", b"new\n"),
    ];
    for (before, shown, changed, after) in cases {
        let path = folder.file("file.txt", before);
        let (mut edit, text) = Edit::open(&path).unwrap();
        assert_eq!(text, shown);
        assert!(!edit.is_changed(&text) && edit.is_changed(changed));
        save(&mut edit, &text).unwrap();
        assert_eq!(fs::read(&path).unwrap(), before, "saved as it is");
        save(&mut edit, changed).unwrap();
        assert_eq!(fs::read(&path).unwrap(), after);
        assert_eq!(edit.saved(), changed);
    }
    assert_eq!(folder.names(), ["file.txt"], "nothing is left over");
}

#[test]
fn a_character_the_file_cannot_have_is_refused() {
    let folder = Folder::new("edit-character");
    let path = folder.file("menu.txt", b"caf\xe9 au lait\n");
    let (mut edit, _) = Edit::open(&path).unwrap();
    let refused = save(&mut edit, "茶\n").unwrap_err();
    assert_eq!(
        refused.to_string(),
        "The file is in Windows-1252, which has no “茶”"
    );
    assert_eq!(fs::read(&path).unwrap(), b"caf\xe9 au lait\n");
}

#[test]
fn what_cannot_come_back_is_not_opened() {
    let folder = Folder::new("edit-refused");
    let open = |name: &str| {
        Edit::open(&folder.path().join(name))
            .map(|_| ())
            .unwrap_err()
    };
    let mut damaged = "Größe, schöne Grüße".as_bytes().to_vec();
    damaged.push(0xff);
    folder.file("damaged.txt", damaged);
    folder.file("picture.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR");
    folder.file("long.txt", vec![b'a'; LARGEST as usize + 1]);
    folder.file("just.txt", vec![b'a'; LARGEST as usize]);
    assert!(matches!(open("damaged.txt"), Refused::NotText));
    assert!(matches!(open("picture.png"), Refused::NotText));
    assert!(matches!(open("long.txt"), Refused::TooLarge));
    assert!(matches!(open("none.txt"), Refused::Unreadable(_)));
    assert!(matches!(open("."), Refused::Unreadable(_)));
    let pipe = folder.path().join("pipe");
    rustix::fs::mkfifoat(rustix::fs::CWD, &pipe, rustix::fs::Mode::RWXU).unwrap();
    assert!(
        matches!(open("pipe"), Refused::Unreadable(_)),
        "without waiting for a writer"
    );
    assert!(Edit::open(&folder.path().join("just.txt")).is_ok());
}

#[test]
fn links_stay_links() {
    let folder = Folder::new("edit-links");
    let real = folder.file("dotfiles/bashrc", "alias a=b\n");
    let link = folder.at(".bashrc");
    symlink("dotfiles/bashrc", &link).unwrap();
    let (mut edit, mut text) = Edit::open(&link).unwrap();
    for line in ["alias c=d\n", "alias e=f\n"] {
        text.push_str(line);
        save(&mut edit, &text).unwrap();
        assert_eq!(fs::read_link(&link).unwrap(), Path::new("dotfiles/bashrc"));
        assert_eq!(fs::read_to_string(&real).unwrap(), text);
    }
    // Led elsewhere, it asks, and neither file is written.
    let other = folder.file("other", "other\n");
    fs::remove_file(&link).unwrap();
    symlink("other", &link).unwrap();
    let asked = save(&mut edit, "edited\n").unwrap_err();
    assert!(matches!(asked, Unsaved::Ask(Doubt::Changed)));
    assert_eq!(fs::read_to_string(&real).unwrap(), text);
    edit.save("edited\n", Anyway::Yes, no_trash).unwrap();
    assert_eq!(
        fs::read_to_string(&real).unwrap(),
        "edited\n",
        "the file the text came from"
    );
    assert_eq!(fs::read_to_string(&other).unwrap(), "other\n");
}

#[test]
fn a_file_changed_meanwhile_is_not_overwritten() {
    let folder = Folder::new("edit-changed");
    let path = folder.file("a.txt", "one\n");
    let (mut edit, _) = Edit::open(&path).unwrap();
    let is_asked = |edit: &mut Edit| {
        let saved = edit.save("mine\n", Anyway::No, no_trash);
        matches!(saved, Err(Unsaved::Ask(Doubt::Changed)))
    };
    folder.file("a.txt", "theirs\n");
    assert!(is_asked(&mut edit));
    // Put back as it was, or only touched: there is nothing to lose.
    folder.file("a.txt", "one\n");
    save(&mut edit, "mine\n").unwrap();
    fs::remove_file(&path).unwrap();
    assert!(is_asked(&mut edit) && !path.exists());
    edit.save("mine\n", Anyway::Yes, no_trash).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "mine\n");
    assert_eq!(folder.names(), ["a.txt"]);
}

/// Another program writes the file after it was looked at, before the new one is in its place.
#[test]
fn a_change_in_the_last_moment_is_put_back() {
    let folder = Folder::new("edit-moment");
    let path = folder.file("a.txt", "one\n");
    let (mut edit, _) = Edit::open(&path).unwrap();
    let new = Replacement::write(&edit.target, b"mine\n", Anyway::No).unwrap();
    folder.file("a.txt", "theirs\n");
    let kept = |_: &Path, _: &Path| panic!("theirs is not for the trash");
    let refused = edit.put_in_place(new, Anyway::No, kept);
    assert!(matches!(refused, Err(Unsaved::Ask(Doubt::Changed))));
    assert_eq!(fs::read_to_string(&path).unwrap(), "theirs\n");
    assert_eq!(folder.names(), ["a.txt"]);
}

#[test]
fn what_others_wrote_is_kept_and_what_was_saved_here_is_not() {
    let folder = Folder::new("edit-kept");
    let path = folder.file("a.txt", "one\n");
    let (mut edit, _) = Edit::open(&path).unwrap();
    let mut kept = Vec::new();
    let mut save = |text: &str, anyway| {
        let keep = |at: &Path, was: &Path| {
            assert_eq!(was, path);
            kept.push(fs::read_to_string(at)?);
            fs::remove_file(at)
        };
        edit.save(text, anyway, keep).unwrap()
    };
    assert_eq!(save("two\n", Anyway::No), Before::Kept);
    assert_eq!(save("three\n", Anyway::No), Before::Nothing);
    fs::write(&path, "theirs\n").unwrap();
    assert_eq!(save("four\n", Anyway::Yes), Before::Kept);
    assert_eq!(save("five\n", Anyway::Yes), Before::Nothing);
    assert_eq!(kept, ["one\n", "theirs\n"]);
    assert_eq!(fs::read_to_string(&path).unwrap(), "five\n");
    assert_eq!(folder.names(), ["a.txt"]);
}

#[test]
fn an_original_that_cannot_be_kept_goes_back_or_is_told_to_be_gone() {
    let folder = Folder::new("edit-full");
    let path = folder.file("a.txt", "one\n");
    let (mut edit, _) = Edit::open(&path).unwrap();
    let full = |_: &Path, _: &Path| Err(io::Error::other("the trash is full"));
    for _ in 0..2 {
        let refused = edit.save("two\n", Anyway::Yes, full).unwrap_err();
        assert_eq!(refused.to_string(), "the trash is full");
        assert_eq!(fs::read_to_string(&path).unwrap(), "one\n");
    }
    assert_eq!(edit.saved(), "one\n");
    assert_eq!(folder.names(), ["a.txt"]);
    // There can be none on this disk.
    assert_eq!(save(&mut edit, "two\n").unwrap(), Before::Gone);
    assert_eq!(save(&mut edit, "three\n").unwrap(), Before::Nothing);
    assert_eq!(folder.names(), ["a.txt"]);
}

/// File systems differ in what they know. By none of the ways may the old file be lost.
#[test]
fn the_old_file_is_there_until_it_is_let_go() {
    let folder = Folder::new("edit-ways");
    for way in [Way::Swap, Way::Link, Way::Move] {
        let path = folder.file("a.txt", "one\n");
        let new = || Replacement::write(&path, b"two\n", Anyway::No).unwrap();
        let text = |path: &Path| fs::read_to_string(path).unwrap();
        let old = new().put_by(&[way]).unwrap().expect("the old one");
        assert_eq!(
            (text(&old.path()), text(&path)),
            ("one\n".into(), "two\n".into())
        );
        old.put_back().unwrap();
        assert_eq!(text(&path), "one\n", "{way:?}");
        assert_eq!(folder.names(), ["a.txt"], "{way:?}");
        drop(new().put_by(&[way]).unwrap());
        assert_eq!(text(&path), "two\n");
        fs::remove_file(&path).unwrap();
        assert!(new().put_by(&[way]).unwrap().is_none(), "there was none");
        assert_eq!(folder.names(), ["a.txt"], "{way:?}");
    }
}

#[test]
fn permissions_and_tags_go_along() {
    let folder = Folder::new("edit-mode");
    let path = folder.file("run.sh", "echo\n");
    // Only one who may do anything can try this with the file of another user.
    let _ = chown(&path, Some(1234), Some(1235));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o741)).unwrap();
    let has_tags = setxattr(&path, "user.xdg.tags", b"work", XattrFlags::empty()).is_ok();
    let before = fs::metadata(&path).unwrap();
    let (mut edit, _) = Edit::open(&path).unwrap();
    save(&mut edit, "echo a\n").unwrap();
    let after = fs::metadata(&path).unwrap();
    assert_eq!(after.mode() & 0o7777, 0o741);
    assert_eq!((after.uid(), after.gid()), (before.uid(), before.gid()));
    if has_tags {
        let mut value = [0_u8; 9];
        assert_eq!(getxattr(&path, "user.xdg.tags", &mut value[..]), Ok(4));
        assert!(value.starts_with(b"work"));
    }
}

#[test]
fn other_names_are_asked_about() {
    let folder = Folder::new("edit-names");
    let path = folder.file("a.txt", "one\n");
    let other = folder.at("b.txt");
    fs::hard_link(&path, &other).unwrap();
    let (mut edit, _) = Edit::open(&path).unwrap();
    let asked = save(&mut edit, "two\n").unwrap_err();
    assert!(matches!(asked, Unsaved::Ask(Doubt::OtherNames)));
    assert_eq!(folder.names(), ["a.txt", "b.txt"]);
    edit.save("two\n", Anyway::Yes, no_trash).unwrap();
    assert_eq!(fs::read_to_string(&other).unwrap(), "one\n");
}

#[test]
fn indentation_follows_the_text() {
    assert_eq!(indentation("a\n\tb\n"), "\t");
    assert_eq!(indentation("a\n  b\tc\n"), "    ");
}
