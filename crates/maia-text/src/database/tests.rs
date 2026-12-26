use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;

use maia_base::tool::Tool;

use super::*;
use crate::testing::{Folder, wait_for};

/// A program that writes down what it is asked, a line in one go, and gives fixed answers.
const STAND_IN: &str = r#"#!/bin/sh
asked=$(printf '%s ' "$*" | tr '\n' ' ')
printf '%s\n' "$asked" >> "$0.log"
case "$*" in
  *-version*) echo "VERSION 2025-09-22";;
  *sqlite_master*) printf 'table,"odd ""name"""\ntable,people\nview,adults\n';;
  *count*people*) echo 3;;
  *count*) exit 1;;
  *pragma_table_info*people*) printf 'id\nname\n"with, comma"\n';;
  *'FROM "people"'*) printf '1,Ada,<12 bytes>\n2,"Line\nbreak",NULL\n';;
  *) echo "no such thing" >&2; exit 1;;
esac
"#;

fn stand_ins(folder: &Folder, version: &str) -> (Tools, PathBuf) {
    let program = folder.file("tools/sqlite3", STAND_IN.replace("VERSION", version));
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    (
        Tools::stand_ins(program.parent().unwrap()),
        folder.path().join("tools/sqlite3.log"),
    )
}

fn entries(database: &Database) -> Arc<Vec<Entry>> {
    wait_for("the entries", || database.entries()).unwrap()
}

fn rows(database: &mut Database, entry: usize) -> Result<Arc<Table>, Unreadable> {
    database.show(entry);
    wait_for("the rows", || database.rows(entry))
}

#[test]
fn a_database_is_asked_only_to_be_read() {
    let folder = Folder::new("database");
    let (tools, log) = stand_ins(&folder, "3.50.6");
    let path = folder.file("x.db", "");
    let mut database = Database::open(&path, &tools, Wake::none());
    let listed = entries(&database);
    let names: Vec<_> = listed
        .iter()
        .map(|entry| (entry.name.as_str(), entry.kind))
        .collect();
    let (table, view) = (Kind::Table, Kind::View);
    assert_eq!(
        names,
        [("odd \"name\"", table), ("people", table), ("adults", view)]
    );
    wait_for("the count", || {
        entries(&database)[1].rows.filter(|&rows| rows == 3)
    });
    let people = rows(&mut database, 1).unwrap();
    assert_eq!(
        [people.title(0), people.title(2)],
        [Some("id"), Some("with, comma")]
    );
    assert_eq!(
        (people.rows(), people.cell(1, 1), people.note()),
        (2, "Line\nbreak", None)
    );
    assert_eq!(rows(&mut database, 0).unwrap_err(), Unreadable::Table);
    assert!(database.rows(1).is_none(), "only one is kept");
    drop(database);
    let log = fs::read_to_string(log).unwrap();
    let asked: Vec<_> = log
        .lines()
        .filter(|line| !line.contains("-version"))
        .collect();
    assert!(asked.len() >= 5);
    for line in asked {
        assert!(
            line.starts_with("-readonly -batch -bail -init /dev/null -csv -safe "),
            "{line}"
        );
        assert!(line.contains("x.db?mode=ro&immutable=1 SELECT "), "{line}");
    }
}

#[test]
fn views_are_left_alone_without_safe_mode() {
    let folder = Folder::new("database-old");
    let (tools, _) = stand_ins(&folder, "3.36.0");
    let database = Database::open(&folder.file("x.db", ""), &tools, Wake::none());
    assert!(
        entries(&database)
            .iter()
            .all(|entry| entry.kind == Kind::Table)
    );
    let none = Tools::stand_ins(folder.path());
    let database = Database::open(&folder.file("x.db", ""), &none, Wake::none());
    let entries = wait_for("the answer", || database.entries());
    assert_eq!(entries, Err(Unreadable::NoProgram));
}

/// With the real program, where there is one.
#[test]
fn a_real_database_is_read_and_left_as_it_is() {
    let Some(program) = Tools::system().find("sqlite3") else {
        return;
    };
    let folder = Folder::new("database-real");
    symlink(&program, folder.at("tools/sqlite3")).unwrap();
    let tools = Tools::stand_ins(&folder.path().join("tools"));
    let path = folder.at("real?.db");
    let make = "CREATE TABLE people(id INTEGER PRIMARY KEY, name TEXT, photo BLOB); \
        INSERT INTO people VALUES(1, 'Ada', x'00ff00ff'), (2, 'Grace, R.', NULL); \
        CREATE TABLE sqliteish(x); CREATE TABLE empty(a, \"b c\"); \
        CREATE TABLE many(n); INSERT INTO many WITH RECURSIVE c(n) AS \
        (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < 501) SELECT n FROM c; \
        CREATE TABLE long(t); INSERT INTO long VALUES(printf('%.*c', 20000000, 'x')); \
        CREATE VIEW named AS SELECT name FROM people; \
        CREATE VIEW written AS SELECT writefile('/dev/null', 'x');";
    let made = Tool::program(&program)
        .unwrap()
        .arg(&path)
        .arg(make)
        .run()
        .unwrap();
    assert!(made.ok(), "{}", made.complaint);
    let before = fs::read(&path).unwrap();
    let mut database = Database::open(&path, &tools, Wake::none());
    let names: Vec<_> = entries(&database)
        .iter()
        .map(|entry| entry.name.clone())
        .collect();
    let expected = [
        "empty",
        "long",
        "many",
        "people",
        "sqliteish",
        "named",
        "written",
    ];
    assert_eq!(names, expected);
    let people = rows(&mut database, 3).unwrap();
    let all = people.selected(&people.all().unwrap());
    assert_eq!(
        all,
        "id\tname\tphoto\n1\tAda\t<4 bytes>\n2\tGrace, R.\tNULL"
    );
    let empty = rows(&mut database, 0).unwrap();
    assert_eq!((empty.rows(), empty.title(1)), (0, Some("b c")));
    let many = rows(&mut database, 2).unwrap();
    assert_eq!(
        (many.rows(), many.note().as_deref()),
        (500, Some("First 500 rows"))
    );
    assert_eq!(rows(&mut database, 1).unwrap().cell(0, 0).len(), 2000);
    assert_eq!(rows(&mut database, 5).unwrap().rows(), 2);
    assert_eq!(
        rows(&mut database, 6).unwrap_err(),
        Unreadable::Table,
        "it may not write"
    );
    wait_for("the counts", || {
        entries(&database)[2].rows.filter(|&rows| rows == 501)
    });
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(
        folder.names(),
        ["real?.db", "tools"],
        "nothing was made beside it"
    );
    assert!(!database.is_behind());
    folder.file("real?.db-wal", "x");
    assert!(Database::open(&path, &tools, Wake::none()).is_behind());
    let broken = Database::open(
        &folder.file("broken.db", "no database ".repeat(99)),
        &tools,
        Wake::none(),
    );
    let entries = wait_for("the answer", || broken.entries());
    assert_eq!(entries, Err(Unreadable::Database));
}

#[test]
fn databases_are_known_by_name_or_start() {
    assert!(is_database_name("Notes.SQLITE3") && is_database_name("a.db"));
    assert!(!is_database_name("db") && !is_database_name("a.dbx"));
    assert!(is_database(b"SQLite format 3\0\x10\0") && !is_database(b"SQLite format 3"));
}
