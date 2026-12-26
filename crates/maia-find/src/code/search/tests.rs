use super::*;
use crate::testing::{Tree, until};

fn bare(folder: PathBuf) -> Place {
    Place {
        folder,
        project: false,
        home: PathBuf::from("/home/nobody"),
        ignore: None,
    }
}

fn finish(search: &Search) -> Vec<FileHits> {
    until(|| search.done().then_some(()));
    search.take()
}

fn query(text: &str) -> Query {
    Query {
        text: text.into(),
        ..Query::default()
    }
}

fn found(folder: PathBuf, query: &Query) -> Vec<String> {
    let search = Search::start(bare(folder), query, Wake::none()).unwrap();
    finish(&search)
        .into_iter()
        .map(|file| file.relative)
        .collect()
}

fn project() -> Tree {
    let tree = Tree::new(&format!("code-{:?}", std::thread::current().id()));
    for (path, text) in [
        (".git/info/exclude", "secret.txt\n"),
        (".git/needle", "needle in git itself\n"),
        (".gitignore", "target/\n*.log\n"),
        ("src/main.rs", "fn main() {\n    let needle = 1;\n}\n"),
        ("src/lib.rs", "// needle in lib\n"),
        ("src/.gitignore", "gen.rs\n!keep.log\n"),
        ("src/gen.rs", "needle generated\n"),
        ("src/keep.log", "needle kept\n"),
        ("notes.log", "needle in a log\n"),
        ("target/debug/out.rs", "needle built\n"),
        (".hidden/h.rs", "needle hidden\n"),
        ("secret.txt", "needle excluded\n"),
        ("docs/guide.md", "the needle, in prose\n"),
        ("blob.bin", "\0\u{1}needle\u{2}"),
        ("mine", "needle of the person's own rules\n"),
    ] {
        tree.file(path, text);
    }
    tree.link("src/main.rs", "link.rs");
    tree
}

#[test]
fn ignored_hidden_and_binary_files_are_passed_over_unless_asked_for() {
    let tree = project();
    let root = tree.root().to_path_buf();
    let mine = tree.file("../maia-find-mine", "mine\n");
    let mut place = bare(root.clone());
    place.ignore = Some(mine.clone());
    let search = Search::start(place, &query("needle"), Wake::none()).unwrap();
    let files: Vec<String> = finish(&search)
        .into_iter()
        .map(|file| file.relative)
        .collect();
    std::fs::remove_file(mine).unwrap();
    assert_eq!(
        files,
        ["docs/guide.md", "src/keep.log", "src/lib.rs", "src/main.rs"]
    );

    let all = Query {
        all: true,
        ..query("needle")
    };
    let search = Search::start(bare(root), &all, Wake::none()).unwrap();
    let files = finish(&search);
    let names: Vec<&str> = files.iter().map(|file| &*file.relative).collect();
    assert_eq!(
        names,
        [
            ".hidden/h.rs",
            "blob.bin",
            "docs/guide.md",
            "mine",
            "notes.log",
            "secret.txt",
            "src/gen.rs",
            "src/keep.log",
            "src/lib.rs",
            "src/main.rs",
            "target/debug/out.rs",
        ]
    );
    let blob = &files[1];
    assert!(
        blob.binary && blob.hits.is_empty() && blob.total == 1,
        "listed without lines"
    );
}

#[test]
fn types_and_globs_choose_the_files() {
    let tree = project();
    let root = tree.root().to_path_buf();
    for (files, wanted) in [
        ("rust", &["src/lib.rs", "src/main.rs"][..]),
        ("!*.rs, !docs/", &["mine", "src/keep.log"]),
        ("src/**", &["src/keep.log", "src/lib.rs", "src/main.rs"]),
        (".md", &["docs/guide.md"]),
    ] {
        let query = Query {
            files: files.into(),
            ..query("needle")
        };
        assert_eq!(found(root.clone(), &query), wanted, "{files}");
    }
}

#[test]
fn inside_a_repository_the_rules_above_still_hold() {
    let tree = project();
    tree.file("src/deep/x.log", "needle\n");
    assert_eq!(
        found(tree.path("src/deep"), &query("needle")),
        Vec::<String>::new()
    );
    assert_eq!(
        found(tree.path("src"), &query("needle")),
        ["deep/x.log", "keep.log", "lib.rs", "main.rs"]
            .into_iter()
            .filter(|path| *path != "deep/x.log")
            .collect::<Vec<_>>()
    );
    let mut whole = bare(tree.path("src"));
    whole.project = true;
    let search = Search::start(whole, &query("needle"), Wake::none()).unwrap();
    assert_eq!(finish(&search).len(), 5);
    assert_eq!(search.root(), Some(tree.root()));
}

#[test]
fn a_search_stops_at_its_bound_with_the_same_lines_each_time() {
    let tree = Tree::new("code-cap");
    tree.file("big.txt", "needle\n".repeat(PER_FILE + 50));
    let one = Search::start(
        bare(tree.root().to_path_buf()),
        &query("needle"),
        Wake::none(),
    )
    .unwrap();
    let files = finish(&one);
    assert_eq!(
        (files[0].hits.len(), files[0].total),
        (PER_FILE, PER_FILE + 50)
    );
    assert!(!one.capped());
    for n in 0..MAX_MATCHES / 40 + 100 {
        tree.file(&format!("many/f{n:04}.txt"), "a needle\n".repeat(40));
    }
    let mut before = None;
    for _ in 0..5 {
        let search = Search::start(
            bare(tree.root().to_path_buf()),
            &query("needle"),
            Wake::none(),
        )
        .unwrap();
        let files = finish(&search);
        assert!(search.capped());
        assert_eq!(
            files.iter().map(|file| file.hits.len()).sum::<usize>(),
            MAX_MATCHES
        );
        assert_eq!(files[1].relative, "many/f0000.txt");
        assert_eq!(files.last().unwrap().relative, "many/f0047.txt");
        assert_eq!(*before.get_or_insert(files.clone()), files);
    }
}

#[test]
fn large_files_are_read_to_their_end_and_enormous_ones_not_at_all() {
    let tree = Tree::new("code-large");
    let mut text = "x\n".repeat(BLOCK);
    text += "needle\n";
    tree.file("large", &text);
    tree.file("exact", format!("{}needle", "x".repeat(BLOCK - 6)));
    tree.file("enormous", "needle ".repeat(MAX_BYTES / 7 + 10));
    let search = Search::start(
        bare(tree.root().to_path_buf()),
        &query("needle"),
        Wake::none(),
    )
    .unwrap();
    let files = finish(&search);
    let names: Vec<&str> = files.iter().map(|file| &*file.relative).collect();
    assert_eq!(names, ["exact", "large"]);
    assert_eq!(files[1].hits[0].line, BLOCK as u32 + 1);
    assert_eq!(search.searched(), 3);
}

#[test]
fn what_is_left_to_do_is_counted_by_its_tag() {
    let tree = Tree::new("code-tags");
    tree.file(
        "a.rs",
        "// TODO: one\nfn x() {} // FIXME: two\n// todo: no\n// TODOS: no\n",
    );
    tree.file(
        "b.py",
        "# HACK: three\n# XXX four about the cache\n# TODO cache too\n",
    );
    let mut query = Query {
        todo: true,
        ..Query::default()
    };
    let look = |query: &Query| {
        let search = Search::start(bare(tree.root().to_path_buf()), query, Wake::none()).unwrap();
        finish(&search)
            .into_iter()
            .map(|file| (file.hits.iter().map(|hit| hit.line).collect(), file.tags))
            .collect::<Vec<(Vec<u32>, _)>>()
    };
    assert_eq!(
        look(&query),
        [(vec![1, 2], [1, 1, 0, 0]), (vec![1, 2, 3], [1, 0, 1, 1])]
    );
    query.text = "cache".into();
    assert_eq!(look(&query), [(vec![2, 3], [1, 0, 0, 1])]);
}

#[test]
fn a_bad_expression_is_an_error_at_once() {
    let query = Query {
        regex: true,
        ..query("(")
    };
    let error = Search::start(bare(PathBuf::from("/nowhere")), &query, Wake::none()).unwrap_err();
    assert_ne!(error, "");
}
