use std::fs;

use maia_testkit::link as link_to;

use super::*;
use crate::testing::Folder;

fn no_trash(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

fn save(edit: &mut Edit, text: &str) -> Result<Before, Unsaved> {
    edit.save(text, &[], no_trash)
}

#[test]
fn a_file_keeps_how_it_was_written() {
    let folder = Folder::new();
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
    let folder = Folder::new();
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
    let folder = Folder::new();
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
    maia_testkit::pipe(&pipe);
    assert!(
        matches!(open("pipe"), Refused::Unreadable(_)),
        "without waiting for a writer"
    );
    assert!(Edit::open(&folder.path().join("just.txt")).is_ok());
}

#[test]
fn links_stay_links() {
    let folder = Folder::new();
    let real = folder.file("dotfiles/bashrc", "alias a=b\n");
    let link = folder.at(".bashrc");
    if !link_to("dotfiles/bashrc", &link) {
        return;
    }
    let (mut edit, mut text) = Edit::open(&link).unwrap();
    for line in ["alias c=d\n", "alias e=f\n"] {
        text.push_str(line);
        save(&mut edit, &text).unwrap();
        assert_eq!(fs::read_link(&link).unwrap(), Path::new("dotfiles/bashrc"));
        assert_eq!(fs::read_to_string(&real).unwrap(), text);
    }
    // Led elsewhere, it asks, and neither file is written.
    let other = folder.file("other", "other\n");
    assert!(link_to("other", &link));
    let asked = save(&mut edit, "edited\n").unwrap_err();
    assert!(matches!(asked, Unsaved::Ask(Doubt::Changed)));
    assert_eq!(fs::read_to_string(&real).unwrap(), text);
    edit.save("edited\n", &[Doubt::Changed], no_trash).unwrap();
    assert_eq!(
        fs::read_to_string(&real).unwrap(),
        "edited\n",
        "the file the text came from"
    );
    assert_eq!(fs::read_to_string(&other).unwrap(), "other\n");
}

#[test]
fn a_file_changed_meanwhile_is_not_overwritten() {
    let folder = Folder::new();
    let path = folder.file("a.txt", "one\n");
    let (mut edit, _) = Edit::open(&path).unwrap();
    let is_asked = |edit: &mut Edit| {
        let saved = edit.save("mine\n", &[], no_trash);
        matches!(saved, Err(Unsaved::Ask(Doubt::Changed)))
    };
    folder.file("a.txt", "theirs\n");
    assert!(is_asked(&mut edit));
    // As long as it was and with the same time, as some programs leave it.
    let written = fs::metadata(&path).unwrap().modified().unwrap();
    let (mut other, _) = Edit::open(&path).unwrap();
    folder.file("a.txt", "yours!\n");
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(written).unwrap();
    assert!(is_asked(&mut other));
    // Put back as it was, or only touched: there is nothing to lose.
    folder.file("a.txt", "one\n");
    save(&mut edit, "mine\n").unwrap();
    fs::remove_file(&path).unwrap();
    assert!(is_asked(&mut edit) && !path.exists());
    edit.save("mine\n", &[Doubt::Changed], no_trash).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "mine\n");
    assert_eq!(folder.names(), ["a.txt"]);
}

/// Another program writes the file after it was looked at, before the new one is in its place.
#[test]
fn a_change_in_the_last_moment_is_put_back() {
    let folder = Folder::new();
    let path = folder.file("a.txt", "one\n");
    let (mut edit, _) = Edit::open(&path).unwrap();
    let new = Replacement::write(&edit.target, b"mine\n", &[]).unwrap();
    folder.file("a.txt", "theirs\n");
    let kept = |_: &Path, _: &Path| panic!("theirs is not for the trash");
    let refused = edit.put_in_place(new, &[], kept);
    assert!(matches!(refused, Err(Unsaved::Ask(Doubt::Changed))));
    assert_eq!(fs::read_to_string(&path).unwrap(), "theirs\n");
    assert_eq!(folder.names(), ["a.txt"]);
}

#[test]
fn what_others_wrote_is_kept_and_what_was_saved_here_is_not() {
    let folder = Folder::new();
    let path = folder.file("a.txt", "one\n");
    let (mut edit, _) = Edit::open(&path).unwrap();
    let mut kept = Vec::new();
    let mut save = |text: &str, agreed: &[Doubt]| {
        let keep = |at: &Path, was: &Path| {
            assert_eq!(was, path);
            kept.push(fs::read_to_string(at)?);
            fs::remove_file(at)
        };
        edit.save(text, agreed, keep).unwrap()
    };
    assert_eq!(save("two\n", &[]), Before::Kept);
    assert_eq!(save("three\n", &[]), Before::Nothing);
    fs::write(&path, "theirs\n").unwrap();
    assert_eq!(save("four\n", &[Doubt::Changed]), Before::Kept);
    assert_eq!(save("five\n", &[Doubt::Changed]), Before::Nothing);
    assert_eq!(kept, ["one\n", "theirs\n"]);
    assert_eq!(fs::read_to_string(&path).unwrap(), "five\n");
    assert_eq!(folder.names(), ["a.txt"]);
}

/// A text can outgrow what is opened here while it is typed.
#[test]
fn a_file_that_grew_here_past_the_largest_is_still_known() {
    let folder = Folder::new();
    let largest = usize::try_from(LARGEST).unwrap();
    let path = folder.file("a.txt", "a".repeat(largest - 1));
    let (mut edit, text) = Edit::open(&path).unwrap();
    let longer = text + &"b".repeat(100);
    save(&mut edit, &longer).unwrap();
    assert_eq!(save(&mut edit, &longer).unwrap(), Before::Nothing);
    // One byte that somebody else puts behind it is seen.
    fs::write(&path, format!("{longer}c")).unwrap();
    let asked = save(&mut edit, "mine");
    assert!(matches!(asked, Err(Unsaved::Ask(Doubt::Changed))));
}

#[test]
fn an_original_that_cannot_be_kept_goes_back_or_is_told_to_be_gone() {
    let folder = Folder::new();
    let path = folder.file("a.txt", "one\n");
    let (mut edit, _) = Edit::open(&path).unwrap();
    let full = |_: &Path, _: &Path| Err(io::Error::other("the trash is full"));
    for _ in 0..2 {
        let refused = edit.save("two\n", &[], full).unwrap_err();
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

#[test]
fn other_names_are_asked_about() {
    let folder = Folder::new();
    let path = folder.file("a.txt", "one\n");
    let other = folder.at("b.txt");
    fs::hard_link(&path, &other).unwrap();
    let (mut edit, _) = Edit::open(&path).unwrap();
    let asked = save(&mut edit, "two\n").unwrap_err();
    assert!(matches!(asked, Unsaved::Ask(Doubt::OtherNames)));
    assert_eq!(folder.names(), ["a.txt", "b.txt"]);
    edit.save("two\n", &[Doubt::OtherNames], no_trash).unwrap();
    assert_eq!(fs::read_to_string(&other).unwrap(), "one\n");
}

/// Who was asked about one thing has not agreed to another.
#[test]
fn each_doubt_is_asked_about() {
    let folder = Folder::new();
    let path = folder.file("a.txt", "one\n");
    fs::hard_link(&path, folder.at("b.txt")).unwrap();
    let (mut edit, _) = Edit::open(&path).unwrap();
    fs::write(&path, "theirs\n").unwrap();
    let mut agreed = Vec::new();
    for doubt in [Doubt::Changed, Doubt::OtherNames] {
        let asked = edit.save("mine\n", &agreed, no_trash);
        assert!(matches!(asked, Err(Unsaved::Ask(it)) if it == doubt));
        assert_eq!(fs::read_to_string(&path).unwrap(), "theirs\n");
        agreed.push(doubt);
    }
    let only = edit.save("mine\n", &[Doubt::OtherNames], no_trash);
    assert!(matches!(only, Err(Unsaved::Ask(Doubt::Changed))));
    edit.save("mine\n", &agreed, no_trash).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "mine\n");
}

#[test]
fn a_file_that_is_read_only_stays_as_it_is() {
    let folder = Folder::new();
    let path = folder.file("a.txt", "one\n");
    let (mut edit, _) = Edit::open(&path).unwrap();
    let free = fs::metadata(&path).unwrap().permissions();
    let mut fixed = free.clone();
    fixed.set_readonly(true);
    fs::set_permissions(&path, fixed).unwrap();
    assert!(matches!(Edit::open(&path), Err(Refused::ReadOnly)));
    assert!(matches!(save(&mut edit, "two\n"), Err(Unsaved::ReadOnly)));
    assert_eq!(fs::read_to_string(&path).unwrap(), "one\n");
    assert_eq!(folder.names(), ["a.txt"]);
    fs::set_permissions(&path, free).unwrap();
}

#[test]
fn indentation_follows_the_text() {
    assert_eq!(indentation("a\n\tb\n"), "\t");
    assert_eq!(indentation("a\n  b\tc\n"), "    ");
}
