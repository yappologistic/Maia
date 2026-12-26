use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;

use super::*;

const NONE: &Taken<'_> = &|_| false;

fn fields(paths: &[&str]) -> Fields {
    Fields::new(paths.iter().map(|path| (PathBuf::from(path), false)))
}

fn texts(fields: &Fields) -> Vec<String> {
    fields.all().iter().map(Field::text).collect()
}

#[test]
fn what_is_typed_goes_into_every_name_at_its_own_caret() {
    let mut names = fields(&["/x/01 alpha.txt", "/x/02 beta.txt"]);
    let selected: Vec<_> = names.all().iter().map(Field::selection).collect();
    assert_eq!(selected, [0..8, 0..7], "without the extension");
    names.edit(Edit::Home { select: false });
    for _ in 0..2 {
        let (word, select) = (false, true);
        names.edit(Edit::Right { word, select });
    }
    assert_eq!(names.copy(), "01\n02");
    names.edit(Edit::Delete { word: false });
    assert_eq!(texts(&names), [" alpha.txt", " beta.txt"]);
    names.insert_each(Insert::Number);
    assert_eq!(texts(&names), ["1 alpha.txt", "2 beta.txt"]);
    names.insert("a/b\n");
    assert_eq!(
        texts(&names),
        ["ab alpha.txt", "ab beta.txt"],
        "typed over the number"
    );
    let (word, select) = (true, false);
    names.edit(Edit::Right { word, select });
    names.edit(Edit::Backspace { word });
    assert_eq!(texts(&names), ["ab .txt", "ab .txt"]);
    names.edit(Edit::SelectAll);
    names.paste("a.txt\nb.txt").unwrap();
    assert_eq!(texts(&names), ["a.txt", "b.txt"]);
    names.edit(Edit::SelectAll);
    assert_eq!(
        names.paste("c\nd\ne").unwrap_err(),
        "Pasted 3 lines into 2 names"
    );
    assert_eq!(texts(&names), ["c", "d"]);
    assert_eq!(names.cut(), "c\nd", "all of it when nothing is selected");
    assert_eq!(texts(&names), ["c", "d"]);
}

#[test]
fn the_caret_goes_by_letters_and_words() {
    let mut names = fields(&["/x/été, or so.txt"]);
    let mut at = |edit| {
        names.edit(edit);
        let field = &names.all()[0];
        (field.caret(), field.selection())
    };
    let (word, select) = (false, false);
    assert_eq!(
        at(Edit::Right { word, select }),
        (10, 10..10),
        "to the end of what was selected"
    );
    assert_eq!(at(Edit::Left { word: true, select }), (8, 8..8));
    assert_eq!(
        at(Edit::Left {
            word: true,
            select: true
        }),
        (5, 5..8)
    );
    assert_eq!(at(Edit::Left { word, select }), (5, 5..5));
    assert_eq!(at(Edit::Left { word: true, select }), (0, 0..0));
    assert_eq!(at(Edit::Left { word, select }), (0, 0..0));
    assert_eq!(at(Edit::End { select: true }), (14, 0..14));
    assert_eq!(at(Edit::Right { word, select: true }), (14, 0..14));
    assert_eq!(at(Edit::NextPart), (14, 0..14));
    assert_eq!(
        at(Edit::NextPart),
        (14, 11..14),
        "the extension without its dot"
    );
    assert_eq!(at(Edit::NextPart), (10, 0..10));
    names.click(3, false);
    names.click(99, true);
    assert_eq!(names.all()[0].selection(), 3..14);
}

#[test]
fn the_extension_is_not_selected() {
    for (name, folder, stem) in [
        ("photos.tar.gz", false, 6),
        ("v1.2", true, 4),
        (".bashrc", false, 7),
        ("Makefile", false, 8),
    ] {
        let names = Fields::new([(Path::new("/x").join(name), folder)]);
        assert_eq!(names.all()[0].selection(), 0..stem, "{name}");
    }
}

#[test]
fn things_are_put_into_each_name() {
    let f = crate::fixture::Fixture::new("insert");
    let path = f.write("Trip/a.txt", "a");
    let day = time::from_local(2022, 3, 9, 12, 0, 0).unwrap();
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(time::from_seconds(day)).unwrap();
    let mut names = Fields::new([(path, false)]);
    let mut put = |what| {
        names.edit(Edit::SelectAll);
        names.insert_each(what);
        let text = names.all()[0].text();
        assert_eq!(names.all()[0].selection(), 0..text.chars().count());
        text
    };
    assert_eq!(put(Insert::Folder), "Trip");
    assert_eq!(put(Insert::Modified), "2022-03-09");
    assert_eq!(put(Insert::Original), "a.txt");
    assert_eq!(put(Insert::Today).len(), 10);
    let (one, two) = (put(Insert::Unique), put(Insert::Unique));
    assert!(one != two && one.len() == 6 && one.chars().all(|c| c.is_ascii_alphanumeric()));
    let mut many = fields(&["/x/a"; 12]);
    many.insert_each(Insert::Number);
    assert_eq!(
        (&*many.all()[0].text(), &*many.all()[11].text()),
        ("01", "12")
    );
}

#[test]
fn letters_and_words_are_changed_in_all_names() {
    let mut names = fields(&["/x/my photo.JPG", "/x/other.txt"]);
    names.change_case(Case::Title);
    assert_eq!(
        texts(&names),
        ["My Photo.JPG", "Other.txt"],
        "not the extension"
    );
    names.edit(Edit::NextPart);
    names.change_case(Case::Lower);
    assert_eq!(texts(&names), ["my photo.jpg", "other.txt"]);
    names.replace("o", "0");
    names.replace("", "x");
    assert_eq!(texts(&names), ["my ph0t0.jpg", "0ther.txt"]);
    assert_eq!(names.all()[1].caret(), 5);
}

#[test]
fn a_name_that_cannot_be_used_says_why() {
    let taken = |path: &Path| ["/x/a.txt", "/x/b.txt"].map(Path::new).contains(&path);
    let mut names = fields(&["/x/a.txt"]);
    let mut say = |text: &str| {
        names.edit(Edit::SelectAll);
        names.insert(text);
        names.reason(&taken)
    };
    assert_eq!(say("b.txt").unwrap(), "“b.txt” is already here");
    assert_eq!(
        say(" b.txt ").unwrap(),
        "“b.txt” is already here",
        "as it would be named"
    );
    assert_eq!(say("..").unwrap(), "“..” is the folder itself");
    assert_eq!(say(&"é".repeat(128)).unwrap(), "That name is too long");
    assert_eq!(
        (say("c.txt"), say("a.txt")),
        (None, None),
        "its own name is not taken"
    );
    names.edit(Edit::SelectAll);
    names.edit(Edit::Delete { word: false });
    assert_eq!(names.reason(&taken).unwrap(), "A name can't be empty");
    // Two may change names with each other, but not have the same one.
    let mut two = fields(&["/x/a.txt", "/x/b.txt"]);
    two.edit(Edit::SelectAll);
    two.paste("b.txt\na.txt").unwrap();
    assert_eq!(two.problems(&taken), [None, None]);
    let plan = two.plan();
    assert_eq!(
        plan[0],
        (PathBuf::from("/x/a.txt"), OsString::from("b.txt"))
    );
    two.edit(Edit::SelectAll);
    two.paste("b.txt\nb.txt").unwrap();
    assert_eq!(two.problems(&taken), [Some(Problem::Twin); 2]);
    assert_eq!(two.plan().len(), 1, "the other one has that name already");
    let mut apart = fields(&["/x/1", "/y/2"]);
    apart.insert("same");
    assert_eq!(apart.problems(NONE), [None, None], "in different folders");
}

#[test]
fn bytes_that_are_no_text_stay_in_a_name() {
    let path = Path::new("/x").join(OsStr::from_bytes(b"caf\xe9.txt"));
    let mut names = Fields::new([(path, false)]);
    assert_eq!(names.plan(), [], "nothing typed, nothing renamed");
    names.edit(Edit::Home { select: false });
    names.insert("My ");
    assert_eq!(names.plan()[0].1.as_bytes(), b"My caf\xe9.txt");
}
