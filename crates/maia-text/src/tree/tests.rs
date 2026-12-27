use super::*;

fn read(format: Format, text: &str) -> Tree {
    format
        .read(text)
        .unwrap_or_else(|wrong| panic!("{wrong}: {text}"))
}

/// The whole tree as text: a row for each value, two spaces for each level.
fn outline(tree: &Tree) -> String {
    let line = |node| {
        let row = tree.row(node);
        format!("{}{}\n", "  ".repeat(row.depth.into()), row.text)
    };
    let lines: Vec<_> = (0..tree.nodes.len() as u32).map(line).collect();
    lines.concat()
}

/// A value of a small tree, by its path.
fn find(tree: &Tree, path: &str) -> u32 {
    let nodes = 0..tree.nodes.len() as u32;
    let found = nodes.into_iter().find(|&node| tree.path(node) == path);
    found.unwrap_or_else(|| panic!("no {path} in\n{}", outline(tree)))
}

fn wrong(format: Format, text: &str) -> String {
    match format.read(text) {
        Ok(tree) => panic!("read as\n{}", outline(&tree)),
        Err(wrong) => wrong.to_string(),
    }
}

const SETTINGS: &str = r#"{
    // As an editor keeps them.
    "name": "atlas",
    "id": 12345678901234567890, /* exact */
    "scripts": {"build": "make \"all\"", "test": "make check"},
    "nothing": null, "on": true,
    "nested": {"deeper": {"deepest": [1, -3e2, {"odd key": []}]}},
}"#;

#[test]
fn json_keeps_its_order_and_its_numbers() {
    let tree = read(Format::Json, SETTINGS);
    let expected = r#"name: "atlas"
id: 12345678901234567890
scripts
  build: "make \"all\""
  test: "make check"
nothing: null
on: true
nested
  deeper
    deepest
      0: 1
      1: -3e2
      2
        "odd key"  []
"#;
    assert_eq!(outline(&tree), expected);
    assert_eq!(
        tree.path(find(&tree, ".nested.deeper.deepest[2][\"odd key\"]")),
        ".nested.deeper.deepest[2][\"odd key\"]"
    );
    let kinds: Vec<_> = [".name", ".id", ".scripts", ".nothing", ".on"]
        .map(|path| tree.nodes[find(&tree, path) as usize].kind)
        .to_vec();
    assert_eq!(
        kinds,
        [
            Kind::Text,
            Kind::Number,
            Kind::Map,
            Kind::Null,
            Kind::Boolean
        ]
    );
    assert_eq!(
        outline(&read(Format::Json, "\u{feff} 7 ")),
        "7\n",
        "one value is a row without a name"
    );
    assert_eq!(outline(&read(Format::Json, "{}")), "");
}

#[test]
fn json_undoes_escapes() {
    let tree = read(
        Format::Json,
        r#"["a\"\\\/\n\té", "😀", "\ud83d!", "\ud83d\u0041"]"#,
    );
    let texts: Vec<_> = (0..4).map(|node| tree.text_of(node)).collect();
    assert_eq!(texts, ["a\"\\/\n\té", "😀", "\u{fffd}!", "\u{fffd}A"]);
    assert_eq!(tree.row(0).text, r#"0: "a\"\/\n\té""#);
}

#[test]
fn json_says_where_it_is_wrong() {
    let json = |text: &str| wrong(Format::Json, text);
    assert_eq!(json("{\"a\": 1,, }"), "Expected a key on line 1");
    assert_eq!(json("{\n\"a\" 1}"), "Expected ':' on line 2");
    assert_eq!(json("[1 2]"), "Expected ',' or ']' on line 1");
    assert_eq!(json("{\"a\": 1 \"b\": 2}"), "Expected ',' or '}' on line 1");
    assert_eq!(json("[1]\n\n]"), "Text after the value on line 3");
    assert_eq!(json("[\"a\n\n\n"), "Text without an end on line 1");
    assert_eq!(json(""), "Unexpected end on line 1");
    assert_eq!(json("[+1]"), "'+1' is not a value on line 1");
    assert_eq!(json("[1.]"), "'1.' is not a value on line 1");
    assert_eq!(json("<html>"), "Unexpected character on line 1");
    assert_eq!(json(&"[".repeat(1_000_000)), "Nested too deeply on line 1");
    assert_eq!(json(r#"["\u00g1"]"#), "Not a character on line 1");
}

#[test]
fn json_lines_are_a_list() {
    let lines = |text: &str| read(Format::JsonLines, text);
    let tree = lines("{\"a\": 1}\n\n  [2]\n\"three\"\n");
    assert_eq!(outline(&tree), "0\n  a: 1\n1\n  0: 2\n2: \"three\"\n");
    assert_eq!(
        wrong(Format::JsonLines, "1\n{]\n3\n"),
        "Expected a key on line 2"
    );
    assert_eq!(
        wrong(Format::JsonLines, "1 2\n"),
        "Text after the value on line 1"
    );
    // The last line is still being written.
    let tree = lines("{\"a\": 1}\n{\"b\": {\"c\": [1, 2");
    assert_eq!(outline(&tree), "0\n  a: 1\n");
    let tree = lines(&"{\"a\": 1}\n".repeat(5000));
    assert_eq!(
        (tree.nodes.len(), tree.note().as_deref()),
        (2000, Some("First 2,000 values"))
    );
}

const MANIFEST: &str = r#"title = "Atlas \"dev\""
when = 1979-05-27T07:32:00Z # a comment
day = 1979-05-27 07:32:00
hex = 0xdead_beef
site."example.org".open = true

[server]
port = 8080
hosts = [
  "alpha", # first
  'beta',
]
path = '''
C:\raw\path
'''
[[plugin]]
name = "one"
[[plugin]]
name = "two"
inline = { a = 1, b.c = true }
[plugin.more]
x = -inf
[server.deeper]
text = """
one \
    two "quoted""""
"#;

#[test]
fn toml_tables_come_in_the_order_they_are_written() {
    let tree = read(Format::Toml, MANIFEST);
    let expected = r#"title: "Atlas \"dev\""
when: 1979-05-27T07:32:00Z
day: 1979-05-27 07:32:00
hex: 0xdead_beef
site
  example.org
    open: true
server
  port: 8080
  hosts
    0: "alpha"
    1: "beta"
  path: "C:\raw\path\n"
  deeper
    text: "one two \"quoted\""
plugin
  0
    name: "one"
  1
    name: "two"
    inline
      a: 1
      b
        c: true
    more
      x: -inf
"#;
    assert_eq!(outline(&tree), expected);
    assert_eq!(tree.nodes[1].kind, Kind::Date);
    assert_eq!(tree.path(6), ".site[\"example.org\"].open");
    assert_eq!(
        outline(&read(Format::Toml, "a = \"\\u00e9\\t\"\r\n\"\" = 'x'\r\n")),
        "a: \"é\\t\"\n\"\": \"x\"\n"
    );
}

#[test]
fn toml_says_where_it_is_wrong() {
    let toml = |text: &str| wrong(Format::Toml, text);
    assert_eq!(toml("a = 1\na = 2\n"), "'a' is defined twice on line 2");
    assert_eq!(
        toml("a = {b = 1, b = 2}\n"),
        "'b' is defined twice on line 1"
    );
    assert_eq!(toml("[x]\nk = \n"), "Expected a value on line 2");
    assert_eq!(toml("s = \"open\n"), "Text without an end on line 1");
    assert_eq!(toml("k = 1 2\n"), "Expected the end of the line on line 1");
    assert_eq!(toml("k = maybe\n"), "'maybe' is not a value on line 1");
    assert_eq!(toml("a = 1\n[a.b]\n"), "Key is not a table on line 2");
    assert_eq!(
        toml("a = 1\n[[a]]\n"),
        "Key is not an array of tables on line 2"
    );
    assert_eq!(toml("[a\n"), "Expected ']' on line 1");
    assert_eq!(toml(". = 1"), "Expected a key on line 1");
    assert_eq!(
        toml(&format!("a = {}", "[".repeat(100_000))),
        "Nested too deeply on line 1"
    );
    assert_eq!(
        toml(&format!("{} = 1", vec!["a"; 100_000].join("."))),
        "Nested too deeply on line 1"
    );
}

const PIPELINE: &str = "\
name: checks
on:
  push: {branches: [main, 'release/*']}
defaults: &base
  image: debian
  timeout: 30
jobs:
  build:
    <<: *base
    steps:
      - run: |
          make
          make check
      - when: 2026-10-16
        ok: yes
        none: ~
        text: !!str 12
        ? [a, b]
        : pair
";

#[test]
fn yaml_shows_what_an_alias_names() {
    let tree = read(Format::Yaml, PIPELINE);
    let expected = r#"name: "checks"
on
  push
    branches
      0: "main"
      1: "release/*"
defaults
  image: "debian"
  timeout: 30
jobs
  build
    <<
      image: "debian"
      timeout: 30
    steps
      0
        run: "make\nmake check\n"
      1
        when: 2026-10-16
        ok: "yes"
        none: null
        text: "12"
        […]: "pair"
"#;
    assert_eq!(outline(&tree), expected);
    assert_eq!(
        outline(&read(Format::Yaml, "a: 1\n---\nb: 2\n")),
        "0\n  a: 1\n1\n  b: 2\n"
    );
    assert_eq!(
        outline(&read(Format::Yaml, "just a word")),
        "\"just a word\"\n"
    );
    assert_eq!(outline(&read(Format::Yaml, "# nothing\n")), "");
    assert!(wrong(Format::Yaml, "a: [1, 2\nb: 3\n").ends_with("on line 2"));
}

#[test]
fn yaml_types_plain_words_only() {
    let kind = |word: &str| read(Format::Yaml, &format!("- {word}")).nodes[0].kind;
    for word in ["12", "-1.5e3", "0x1F", "0o17", ".inf", "-.Inf", ".5"] {
        assert_eq!(kind(word), Kind::Number, "{word}");
    }
    for word in [
        "1.2.3",
        "0o18",
        "1e",
        "'12'",
        "no",
        "2026-1-1",
        "2026-10-16x",
        "infinity",
        "nan",
    ] {
        assert_eq!(kind(word), Kind::Text, "{word}");
    }
    assert_eq!(
        [kind("2026-10-16 10:00:00"), kind("True"), kind("~")],
        [Kind::Date, Kind::Boolean, Kind::Null]
    );
}

/// Aliases of aliases grow without end from a few lines, and one inside what it names has none.
#[test]
fn a_yaml_bomb_goes_off_small() {
    let mut bomb = "a0: &a0 [x, x, x, x, x, x, x, x, x]\n".to_owned();
    for n in 1..12 {
        let alias = format!("*a{}", n - 1);
        let line = format!("a{n}: &a{n} [{}]\n", [alias.as_str(); 9].join(", "));
        bomb.push_str(&line);
    }
    let tree = read(Format::Yaml, &bomb);
    assert!(tree.nodes.len() <= MOST_VALUES && tree.note().is_some());
    assert_eq!(
        outline(&read(Format::Yaml, "&a [1, *a]")),
        "0: 1\n1: null\n"
    );
    let deep = "- ".repeat(3000) + "x";
    assert!(wrong(Format::Yaml, &deep).starts_with("Nested too deeply"));
}

#[test]
fn a_huge_file_shows_what_fits() {
    let numbers: Vec<_> = (0..300_000).map(|n| n.to_string()).collect();
    let numbers = numbers.join(",");
    let sources = [
        (Format::Json, format!("[{numbers}]")),
        (Format::Toml, format!("a = [{numbers}]\n")),
        (Format::Yaml, format!("[{numbers}]")),
    ];
    for (format, text) in sources {
        let tree = read(format, &text);
        let first = tree.note().unwrap_or_default();
        assert!(
            ["First 200,000 values", "First 199,999 values"].contains(&&*first),
            "{format:?}: {first}"
        );
    }
    let many: Vec<_> = (0..250_000).map(|n| format!("[t{n}]\n")).collect();
    assert_eq!(read(Format::Toml, &many.concat()).rows().len(), MOST_VALUES);
}

#[test]
fn it_folds_and_the_arrow_keys_walk_it() {
    let mut tree = read(Format::Json, SETTINGS);
    let all = tree.rows().len();
    assert_eq!(all, tree.nodes.len(), "a small one is open");
    let scripts = find(&tree, ".scripts");
    assert_eq!(tree.step(scripts, Step::Out), scripts);
    assert_eq!(tree.rows().len(), all - 2);
    assert_eq!(tree.row(scripts).text, "scripts  {…} 2 keys");
    assert_eq!(
        tree.step(scripts, Step::Down),
        find(&tree, ".nothing"),
        "past what is folded"
    );
    assert_eq!(
        tree.step(scripts, Step::Out),
        scripts,
        "at the top there is nothing around it"
    );
    assert_eq!(tree.step(scripts, Step::In), scripts);
    let build = tree.step(scripts, Step::In);
    assert_eq!(
        tree.path(build),
        ".scripts.build",
        "opened, then stepped into"
    );
    assert_eq!(tree.step(build, Step::Out), scripts);
    assert_eq!(tree.step(build, Step::In), build);
    assert_eq!(
        [tree.step(build, Step::First), tree.step(build, Step::Last)],
        [0, all as u32 - 1]
    );
    assert_eq!(
        [tree.step(2, Step::PageDown), tree.step(5, Step::PageUp)],
        [all as u32 - 1, 0]
    );
    let large = format!("[{}]", ["{\"a\": [1]}"; 500].join(","));
    let mut tree = read(Format::Json, &large);
    assert_eq!(tree.rows().len(), 1000, "a large one shows two levels");
    tree.toggle(1);
    assert_eq!(tree.rows().len(), 1001);
}

#[test]
fn values_are_copied_as_they_are() {
    let long = "é\n".repeat(1000);
    let text = format!(
        "{{\"long\": \"{}\", \"list\": [1, {{\"a\": [2]}}]}}",
        long.replace('\n', "\\n")
    );
    let mut tree = read(Format::Json, &text);
    assert_eq!(tree.text_of(0), long, "all of it, with its line breaks");
    let shown = tree.row(0);
    assert!(shown.text.len() < 1000 && shown.value().unwrap().ends_with("…\""));
    let list = find(&tree, ".list");
    assert_eq!(tree.text_of(list), "list\n  0: 1\n  1\n    a\n      0: 2");
    let selection = Selection::new(
        Place::new(list as usize + 2, 1),
        Place::new(list as usize, 2),
    );
    assert_eq!(tree.selected(&selection), "st\n  0: 1\n  1");
    tree.toggle(list + 2);
    assert_eq!(tree.text_of(list), "list\n  0: 1\n  1  {…} 1 key");
}

/// Whatever the bytes are, reading ends without a panic and the tree is sound.
#[test]
fn any_text_is_read_or_refused() {
    let pieces = [
        "{",
        "}",
        "[",
        "]",
        "[[",
        "]]",
        "\"",
        "'",
        "'''",
        "\"\"\"",
        ":",
        ": ",
        ",",
        "=",
        ".",
        "#",
        "//",
        "/*",
        "\\",
        "\\u",
        "\\ud800",
        "\n",
        "\r\n",
        "  ",
        "\t",
        "a",
        "é",
        "1",
        "1979-05-27",
        " 0",
        "true",
        "- ",
        "? ",
        "&a ",
        "*a",
        "!!str ",
        "---\n",
        "|\n",
        "> ",
        "%",
        "@",
        "\u{feff}",
        "0x",
        "+",
        "<<",
    ];
    let mut seed = 7_u64;
    for _ in 0..4000 {
        let mut text = String::new();
        for _ in 0..24 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            text += pieces[(seed % pieces.len() as u64) as usize];
        }
        for format in [Format::Json, Format::JsonLines, Format::Toml, Format::Yaml] {
            let Ok(tree) = format.read(&text) else {
                continue;
            };
            for (at, node) in tree.nodes.iter().enumerate() {
                assert!(
                    node.parent.is_none_or(|parent| (parent as usize) < at),
                    "{text:?}"
                );
                assert!(node.end as usize > at && node.end as usize <= tree.nodes.len());
                tree.row(at as u32);
                tree.path(at as u32);
            }
        }
    }
}
