use super::*;
use crate::place::Folders;
use crate::portal::{Choice, Filter};
use crate::testing::{folder, put};

fn picker(pick: Pick) -> Picker {
    let types = Types::load(&Folders::below(Path::new("/nowhere")));
    Picker::new(pick, Arc::new(types), Path::new("/home/u"))
}

fn item(path: &Path, folder: bool) -> Item {
    Item {
        path: path.to_owned(),
        folder,
    }
}

fn picked(step: Step) -> Vec<PathBuf> {
    let Step::Close(answer, _) = step else {
        panic!("{step:?}");
    };
    assert_eq!(answer.ending, Ending::Picked);
    let paths = answer.addresses.iter();
    paths
        .map(|address| uri::to_path(address).unwrap())
        .collect()
}

/// A folder with a file, a taken name and a folder in it.
fn place(name: &str) -> PathBuf {
    let at = folder(name);
    put(&at.join("a.png"), "x");
    put(&at.join("keep.txt"), "x");
    put(&at.join("sub/inner.txt"), "x");
    at
}

fn at(folder: &Path) -> Shown<'_> {
    Shown {
        folder: Some(folder),
        in_archive: false,
        has_below: false,
        selected: &[],
        cursor: None,
    }
}

#[test]
fn a_filter_lets_through_what_was_asked() {
    let at = folder("picker-filter");
    let folders = Folders::below(&at);
    let table = "50:image/jpeg:*.jpg\n50:text/x-csrc:*.c\n";
    put(&folders.data.join("mime/globs2"), table);
    let types = Arc::new(Types::load(&folders));
    let filter = |rules: Vec<Rule>| Filter {
        name: "x".into(),
        rules,
    };
    let mut pick = Pick {
        filters: vec![
            filter(vec![
                Rule::Glob("*.[pP][nN][gG]".into()),
                Rule::Type("IMAGE/jpeg".into()),
            ]),
            filter(vec![Rule::Type("text/plain".into())]),
            filter(vec![Rule::Other(7, "?".into())]),
        ],
        ..Pick::default()
    };
    let fits = |pick: &Pick, filter, name| {
        let accept = Accept::new(pick, Some(filter), &types).unwrap();
        accept.fits(name, Shape::File)
    };
    assert!(fits(&pick, 0, "a.PnG") && fits(&pick, 0, "b.JPG") && !fits(&pick, 0, "c.c"));
    assert!(fits(&pick, 1, "c.c") && !fits(&pick, 1, "a.png"));
    assert!(
        Accept::new(&pick, Some(2), &types).is_none(),
        "hides nothing"
    );
    assert!(Accept::new(&pick, None, &types).is_none());
    let accept = Accept::new(&pick, Some(1), &types).unwrap();
    assert!(accept.fits("sub", Shape::Folder), "to walk into");
    pick.directory = true;
    let accept = Accept::new(&pick, Some(0), &types).unwrap();
    assert!(accept.fits("sub", Shape::Folder) && !accept.fits("a.png", Shape::File));
}

#[test]
fn files_are_picked_and_folders_gone_into() {
    let here = place("picker-open");
    let items = [
        item(&here.join("sub"), true),
        item(&here.join("a.png"), false),
        item(&here.join("keep.txt"), false),
    ];
    let shown = Shown {
        selected: &items,
        ..at(&here)
    };
    let one = picker(Pick::default());
    assert_eq!(picked(one.go(&shown)), [here.join("a.png")]);
    assert_eq!(one.summary(&shown), ("a.png".into(), true));
    let several = picker(Pick {
        multiple: true,
        ..Pick::default()
    });
    let both = [here.join("a.png"), here.join("keep.txt")];
    assert_eq!(picked(several.go(&shown)), both);
    assert_eq!(several.summary(&shown), ("2 files".into(), true));
    let folder_only = Shown {
        selected: &items[..1],
        ..shown
    };
    let mut one = one;
    assert_eq!(one.go(&folder_only), Step::Enter(here.join("sub")));
    assert_eq!(one.enter(&folder_only), None);
    assert_eq!(one.go(&at(&here)), Step::Stay);
    assert_eq!(one.activate(&items[0], &shown), None);
    let step = one.activate(&items[2], &shown).unwrap();
    assert_eq!(picked(step), [here.join("keep.txt")]);
    let inside = Shown {
        in_archive: true,
        folder: None,
        ..shown
    };
    assert!(matches!(one.go(&inside), Step::Say(_)));
}

#[test]
fn a_dialog_for_folders_answers_the_one_shown() {
    let here = place("picker-folders");
    let sub = item(&here.join("sub"), true);
    let mut picker = picker(Pick {
        directory: true,
        ..Pick::default()
    });
    let shown = Shown {
        cursor: Some(&sub),
        ..at(&here)
    };
    assert_eq!(
        picked(picker.go(&shown)),
        std::slice::from_ref(&here),
        "the cursor is no choice"
    );
    assert_eq!(picker.summary(&shown), (words(&here), true));
    let shown = Shown {
        selected: std::slice::from_ref(&sub),
        ..at(&here)
    };
    assert_eq!(picked(picker.enter(&shown).unwrap()), [here.join("sub")]);
    let nowhere = Shown {
        folder: None,
        ..at(&here)
    };
    assert!(matches!(picker.go(&nowhere), Step::Say(_)));
}

#[test]
fn saving_asks_before_it_replaces() {
    let here = place("picker-save");
    let mut picker = picker(Pick {
        mode: Mode::Save,
        current_name: "new file.txt".into(),
        choices: vec![Choice {
            id: "ro".into(),
            chosen: "true".into(),
            ..Choice::default()
        }],
        ..Pick::default()
    });
    let shown = at(&here);
    let Step::Close(answer, folder) = picker.go(&shown) else {
        panic!("nothing is there");
    };
    assert_eq!(
        answer.addresses,
        [uri::from_path(&here.join("new file.txt"))]
    );
    assert_eq!(answer.choices, [("ro".to_owned(), "true".to_owned())]);
    assert_eq!(folder.as_deref(), Some(here.as_path()));
    let kept = item(&here.join("keep.txt"), false);
    picker.select(Some(&kept));
    let Step::AskReplace {
        message, answer, ..
    } = picker.go(&shown)
    else {
        panic!("it is taken");
    };
    assert!(message.contains("keep.txt"));
    assert_eq!(answer.addresses, [uri::from_path(&kept.path)]);
    // What is typed after the click stays.
    picker.name = "typed".into();
    picker.select(Some(&kept));
    assert_eq!(picker.name, "typed");
    picker.name = "sub".into();
    assert_eq!(picker.go(&shown), Step::Enter(here.join("sub")));
    assert!(picker.entered() && picker.name.is_empty());
    assert_eq!(picker.go(&shown), Step::AskName);
    picker.name = "no/such/x".into();
    assert!(matches!(picker.go(&shown), Step::Say(_)));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/nowhere/else", here.join("link")).unwrap();
        picker.name = "link".into();
        assert!(matches!(picker.go(&shown), Step::AskReplace { .. }));
    }
    picker.name = here.join("x").to_str().unwrap().to_owned();
    let nowhere = Shown {
        folder: None,
        ..shown
    };
    assert_eq!(
        picked(picker.go(&nowhere)),
        [here.join("x")],
        "a whole path"
    );
    assert_eq!(
        fs::read_to_string(&kept.path).unwrap(),
        "x",
        "nothing is written"
    );
}

/// A tree shows what is in the folders below as well, under the same names.
#[test]
fn saving_over_a_file_of_a_folder_below_means_that_one() {
    let here = place("picker-save-below");
    put(&here.join("inner.txt"), "above");
    let below = here.join("sub/inner.txt");
    let inner = item(&below, false);
    let mut picker = picker(Pick {
        mode: Mode::Save,
        ..Pick::default()
    });
    let one = std::slice::from_ref(&inner);
    let marked = Shown {
        selected: one,
        ..at(&here)
    };
    let under = Shown {
        cursor: Some(&inner),
        ..at(&here)
    };
    let sub = Path::new(here.file_name().unwrap()).join("sub");
    let sub = maia_base::names::shown(&sub);
    let asked = |step: Option<Step>| match step {
        Some(Step::AskReplace {
            message, answer, ..
        }) => {
            assert_eq!(message, format!("“inner.txt” is already there, in “{sub}”"));
            answer.addresses
        }
        other => panic!("{other:?}"),
    };
    let meant = [uri::from_path(&below)];
    assert_eq!(asked(picker.activate(&inner, &at(&here))), meant);
    assert_eq!(asked(picker.enter(&marked)), meant);
    assert_eq!(asked(picker.enter(&under)), meant);
    picker.select(Some(&inner));
    assert_eq!(asked(Some(picker.go(&marked))), meant);
    // Another name, or nothing chosen any more, is for the folder shown.
    picker.name = "other.txt".into();
    assert_eq!(picked(picker.go(&marked)), [here.join("other.txt")]);
    picker.name = "inner.txt".into();
    let Step::AskReplace {
        message, answer, ..
    } = picker.go(&at(&here))
    else {
        panic!("it is taken");
    };
    assert_eq!(message, "“inner.txt” is already there");
    assert_eq!(answer.addresses, [uri::from_path(&here.join("inner.txt"))]);
}

/// Whatever is chosen, the question says which file is written over: no two that the list can have
/// read the same.
#[test]
fn the_question_tells_files_of_one_name_apart() {
    let here = folder("picker-apart").join("in");
    let folders = ["", "in", "a/in", "b/in", "a", "in/in"];
    // As the list has them: with the one sign between folders that this system uses.
    let files = folders.map(|folder| {
        let folder = folder.split('/').collect::<PathBuf>();
        here.join(folder).join("letter.txt")
    });
    for file in &files {
        put(file, "x");
    }
    let asked = |file: &Path| {
        let mut picker = picker(Pick {
            mode: Mode::Save,
            ..Pick::default()
        });
        let shown = Shown {
            has_below: true,
            ..at(&here)
        };
        match picker.activate(&item(file, false), &shown) {
            Some(Step::AskReplace {
                message, answer, ..
            }) => {
                assert_eq!(answer.addresses, [uri::from_path(file)]);
                message
            }
            other => panic!("{other:?}"),
        }
    };
    let said: Vec<String> = files.iter().map(|file| asked(file)).collect();
    let ways = ["in", "in/in", "in/a/in", "in/b/in", "in/a", "in/in/in"];
    for (said, way) in said.iter().zip(ways) {
        let way = way.replace('/', std::path::MAIN_SEPARATOR_STR);
        assert_eq!(*said, format!("“letter.txt” is already there, in “{way}”"));
    }
}

#[test]
fn an_application_cannot_choose_the_folder() {
    let into = Path::new("/home/u/Pictures");
    let path = |name: &str| save_path(into, OsStr::new(name));
    assert_eq!(path("scan 1.png"), Some(into.join("scan 1.png")));
    assert_eq!(
        path("../../.config/autostart/x.desktop"),
        Some(into.join("x.desktop"))
    );
    assert_eq!(path("/etc/cron.d/job"), Some(into.join("job")));
    assert_eq!(path("shots/./"), Some(into.join("shots")));
    for nothing in ["../..", "/", ""] {
        assert_eq!(path(nothing), None, "{nothing:?}");
    }
    let save = picker(Pick {
        mode: Mode::Save,
        current_name: "../../.bashrc".into(),
        ..Pick::default()
    });
    assert_eq!(save.name, ".bashrc");
}

#[test]
fn several_files_go_into_one_folder() {
    let here = place("picker-several");
    let picker = picker(Pick {
        mode: Mode::SaveFiles,
        files: vec!["x.txt".into(), "keep.txt".into()],
        ..Pick::default()
    });
    let Step::AskReplace {
        message, answer, ..
    } = picker.go(&at(&here))
    else {
        panic!("one is taken");
    };
    assert_eq!(message, "“keep.txt” is already there");
    let both = [here.join("x.txt"), here.join("keep.txt")];
    assert_eq!(answer.addresses, both.map(|path| uri::from_path(&path)));
    let sub = [item(&here.join("sub"), true)];
    let shown = Shown {
        selected: &sub,
        ..at(&here)
    };
    assert_eq!(picked(picker.go(&shown)).len(), 2, "nothing is taken there");
}

#[test]
fn questions_filters_and_the_place_to_begin() {
    let here = place("picker-begin");
    let options = vec![("a".into(), "A".into()), ("b".into(), "B".into())];
    let mut picker = picker(Pick {
        choices: vec![
            Choice {
                options,
                ..Choice::default()
            },
            Choice::default(),
        ],
        filters: vec![Filter::default(), Filter::default()],
        current_folder: Some(here.clone()),
        current_file: Some(here.join("gone")),
        ..Pick::default()
    });
    assert_eq!(picker.chosen(), ["a", "false"]);
    picker.choose(0, 1);
    picker.choose(0, 9);
    picker.answer_yes_or_no(1, true);
    assert_eq!(picker.chosen(), ["b", "true"]);
    picker.set_filter(1);
    picker.set_filter(2);
    assert_eq!(picker.filter(), Some(1));
    assert_eq!(picker.start(None), here);
    picker.pick.current_file = Some(here.join("a.png"));
    assert_eq!(picker.start(None), here.join("a.png"));
    picker.pick = Pick::default();
    assert_eq!(picker.start(Some(here.clone())), here);
    assert_eq!(picker.start(Some(here.join("gone"))), Path::new("/home/u"));
    let memory = here.join("memory");
    remember_folder(&memory, &here);
    assert_eq!(last_folder(&memory), Some(here));
    put(&memory, "relative");
    assert_eq!(last_folder(&memory), None);
}
