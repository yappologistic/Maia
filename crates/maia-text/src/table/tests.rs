use super::*;

fn rows(table: &Table) -> Vec<Vec<&str>> {
    let row = |row| {
        (0..table.columns())
            .map(|column| table.cell(row, column))
            .collect()
    };
    (0..table.rows()).map(row).collect()
}

fn read(text: &str, name: &str) -> Table {
    Table::read(text.to_owned(), name, false)
}

const PEOPLE: &str = "id,name,joined,score\n1,Ada,2021-02-03,9.5\n\
    2,\"Grace \"\"Amazing\"\" Hopper\",2020-01-01,\n3,\"Line\nbreak\",2019-05-05,-1e3\n";

#[test]
fn a_table_is_read() {
    let table = read(PEOPLE, "people.csv");
    let titles: Vec<_> = (0..4).map(|column| table.title(column).unwrap()).collect();
    assert_eq!(titles, ["id", "name", "joined", "score"]);
    assert_eq!(table.cell(1, 1), "Grace \"Amazing\" Hopper");
    assert_eq!(table.cell(2, 1), "Line\nbreak");
    assert_eq!(
        (table.cell(1, 3), table.cell(9, 0), table.cell(0, 9)),
        ("", "", "")
    );
    let numeric: Vec<_> = (0..5).map(|column| table.is_numeric(column)).collect();
    assert_eq!(
        numeric,
        [true, false, false, true, false],
        "an empty cell does not count"
    );
    assert_eq!((table.rows(), table.columns(), table.note()), (3, 4, None));
    let mixed = read("a,b\n1,2\nx,3\n", "mixed.csv");
    assert_eq!([mixed.is_numeric(0), mixed.is_numeric(1)], [false, true]);
    assert_eq!(table.widths(), [3, 22, 10, 5]);
}

#[test]
fn quotes_are_read_as_they_are_meant() {
    let split = |text: &str| {
        let table = Table::split(text.to_owned(), b',', Titles::None, false);
        rows(&table)
            .concat()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    };
    assert_eq!(split("\"a,b\",c"), ["a,b", "c"]);
    assert_eq!(split("\"\"\"\",\"\""), ["\"", ""]);
    assert_eq!(split("\"é\"\"漢\",x"), ["é\"漢", "x"]);
    assert_eq!(split("a\"b\",c"), ["a\"b\"", "c"]);
    assert_eq!(split("\"a\"b\"c,d"), ["ab\"c", "d"]);
    assert_eq!(split("\"open, to\nthe end"), ["open, to\nthe end"]);
    assert_eq!(split("\"open\"\""), ["open\""]);
    assert_eq!(split("a,"), ["a", ""]);
    assert_eq!(split(","), ["", ""]);
    assert_eq!(split("\""), [""; 0]);
}

#[test]
fn records_end_in_every_way() {
    let table = Table::split(
        "1,2\r\n\r\n3,4\r5\n\n6,7,8".to_owned(),
        b',',
        Titles::Guess,
        false,
    );
    let expected = [
        vec!["1", "2", ""],
        vec!["3", "4", ""],
        vec!["5", "", ""],
        vec!["6", "7", "8"],
    ];
    assert_eq!(rows(&table), expected);
    assert_eq!((table.title(0), table.heading(1)), (None, "B".into()));
    let empty = read("", "a.csv");
    assert_eq!((empty.rows(), empty.columns(), empty.all()), (0, 0, None));
    let titles = Table::split("a,b\n".to_owned(), b',', Titles::First, false);
    assert_eq!(
        (titles.rows(), titles.columns(), titles.all()),
        (0, 2, None)
    );
}

#[test]
fn the_delimiter_is_found() {
    let columns = |text, name| read(text, name).columns();
    assert_eq!(columns("a|b|c\n1|2|3\n", "x.txt"), 3);
    assert_eq!(
        columns(
            "name;city\n\"Doe, J\";Paris\nRoe, A;Rome\nPoe;Bonn\n",
            "x.csv"
        ),
        2
    );
    assert_eq!(columns("a\tb,c\td\n1\t2,3\t4\n", "x.csv"), 3);
    assert_eq!(columns("a,b\n1,2\n", "prices.TSV"), 1, "its name decides");
    assert_eq!(columns("one\ntwo\n", "x.csv"), 1);
}

#[test]
fn numbers_are_told_from_words() {
    for number in [
        "1",
        "-1.5",
        "+3",
        " 1,234.5 ",
        "1_000",
        "12%",
        "1e9",
        "2.5E-3",
        ".5",
    ] {
        assert!(is_number(number), "{number}");
    }
    for word in [
        "",
        "-",
        "2021-02-03",
        "1.2.3",
        "e5",
        "1e",
        "1e+",
        "0x1f",
        "5 kg",
        ",",
        "é",
    ] {
        assert!(!is_number(word), "{word}");
    }
}

#[test]
fn cells_are_copied_for_a_spreadsheet() {
    let table = read(
        "name,note\nAda,\"a\tb\"\nBo,\"say \"\"hi\"\"\"\nCy,\n",
        "x.csv",
    );
    let cells = |anchor, head, by| table.selected(&Cells { anchor, head, by });
    assert_eq!(
        cells((1, 1), (0, 0), By::Cells),
        "Ada\t\"a\tb\"\nBo\t\"say \"\"hi\"\"\""
    );
    assert_eq!(cells((2, 0), (2, 1), By::Rows), "Cy\t");
    assert_eq!(cells((0, 0), (2, 0), By::Columns), "name\nAda\nBo\nCy");
    assert_eq!(cells((0, 0), (99, 99), By::Cells).lines().count(), 3);
    let all = table.selected(&table.all().unwrap());
    assert!(all.starts_with("name\tnote\nAda\t") && all.ends_with("\nCy\t"));
    let some = Cells {
        anchor: (2, 0),
        head: (1, 0),
        by: By::Cells,
    };
    assert!(some.has(1, 0) && some.has(2, 0) && !some.has(1, 1) && !some.has(0, 0));
}

#[test]
fn what_is_too_much_is_left_out() {
    let table = read(&("n\n".to_owned() + &"1\n".repeat(MOST_ROWS)), "x.csv");
    assert_eq!((table.rows(), table.note()), (MOST_ROWS, None));
    let table = read(&"1\n".repeat(MOST_ROWS + 1), "x.csv");
    assert_eq!(
        (table.rows(), table.note().as_deref()),
        (MOST_ROWS, Some("First 100,000 rows"))
    );
    let cut = Table::read("1,2\n3,4\n".to_owned(), "x.csv", true);
    assert_eq!(cut.note().as_deref(), Some("First 2 rows"));
    let wide = read(&",".repeat(5_000_000), "x.csv");
    assert_eq!((wide.rows(), wide.columns()), (1, MOST_COLUMNS));
    assert_eq!(wide.note().as_deref(), Some("First 16,384 columns"));
    let line = ",".repeat(999) + "\n";
    let many = read(&line.repeat(3000), "x.csv");
    assert_eq!((many.rows(), many.note().is_some()), (1999, true));
}

#[test]
fn a_cell_fits_on_a_line() {
    assert!(matches!(one_line("plain"), Cow::Borrowed("plain")));
    assert_eq!(one_line("a\r\nb\nc\td"), "a ↵ b ↵ c d");
    let long = "é".repeat(5000);
    assert_eq!(one_line(&long).len(), SHOWN + 3);
    let names = [0, 25, 26, 51, 701, 702].map(letters);
    assert_eq!(names, ["A", "Z", "AA", "AZ", "ZZ", "AAA"]);
}
