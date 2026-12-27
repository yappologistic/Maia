use super::*;
use crate::testing::Folder;

fn text(markdown: &str) -> String {
    Page::read(markdown, None).text
}

#[test]
fn what_a_renderer_knows_stays_as_it_is() {
    let plain = "# Title\nA *b* **c** `<d>` <https://e.invalid> [f](g.md \"h\") [i][j] $x_1<y$\n\n\
        > quote\n> - one\n\n- [x] a\n- [ ] *b*\n\n3. a\n   - b\n\n| a | b |\n|:--|--:|\n| `c` | d\\|e |\n\n\
        ```html\n<img src=\"a.png\">\n[^1]\n```\n\n    <b>code</b>\n\n~~gone~~ 2 * 3\n\n***\n\n\
        ![k](l.png)\n\n[j]: m.md \"N\"\n";
    assert_eq!(text(plain), plain);
}

#[test]
fn data_at_the_head_is_shown_as_code() {
    let head = "---\ntitle: A\ntags: [b]\n---\n# C\n";
    assert_eq!(text(head), "```yaml\ntitle: A\ntags: [b]\n```\n\n# C\n");
    assert_eq!(
        text("+++\r\na = \"```\"\r\n+++\r\n"),
        "````toml\na = \"```\"\r\n````\n\n"
    );
    for other in ["---\nA text.\n---\n", "---\na: 1\n", "a\n---\nb: c\n---\n"] {
        assert_eq!(text(other), other);
    }
}

#[test]
fn alerts_have_their_title() {
    assert_eq!(
        text("> [!NOTE]\n> Read *this*.\n"),
        "> **Note**\\\n> Read *this*.\n"
    );
    assert_eq!(
        text("> [!warning]\n>\n> - a\n"),
        "> **Warning**\n>\n> - a\n"
    );
    assert_eq!(text("- > [!TIP]\n  > b\n"), "- > **Tip**\\\n  > b\n");
    assert_eq!(text("> [!OTHER]\n> c\n"), "> [!OTHER]\n> c\n");
}

#[test]
fn footnotes_are_numbered_and_linked() {
    let page = Page::read(
        "A[^b] c[^1], [d[^b]](e) and none[^x].\n\n[^1]:One\n[^b]: Two\n\n    More of it.\n\nEnd\n",
        None,
    );
    let expected = "A[²](#footnote-2) c[¹](#footnote-1), [d[²](#footnote-2)](e) and none[^x].\n\n\
        1) One\n2) Two\n\n    More of it.\n\nEnd\n";
    assert_eq!(page.text, expected);
    // Both are in the list, which is the block that can be gone to.
    let list = expected.find("1) One");
    assert_eq!(
        (page.place_of("footnote-1"), page.place_of("footnote-2")),
        (list, list)
    );
    assert_eq!(
        text("A[^1]\n***\n[^1]: b\n"),
        "A[¹](#footnote-1)\n***\n\n1) b\n"
    );
}

#[test]
fn html_blocks_become_markdown() {
    let cases = [
        (
            "<p align=\"center\"><img src=\"a b.png\" alt=\"The [w]\"></p>\n",
            "![The &#91;w&#93;](<a b.png>)\n",
        ),
        (
            "<h1>A &amp; <em>b</em></h1>\n<p>c<br>d_e_</p>\n",
            "# A &amp; *b*\n\nc\\\nd&#95;e&#95;\n",
        ),
        ("<ul>\n<li>a</li>\n<li><p>b</p></li>\n</ul>\n", "- a\n- b\n"),
        (
            "<div><a href='x?a&amp;b'>go</a> <b>now</b> <b>!</b></div>\n",
            "[go](<x?a&#38;b>) **now** !\n",
        ),
        ("<!-- not\nshown -->\n\ntext\n", "\n\ntext\n"),
        (
            "<div># no\n1. <c> <kbd>Ctrl</kbd></div>\n",
            "&#35; no 1. &#60;c> `Ctrl`\n",
        ),
        (
            "<pre><code class=\"x\">a &lt; b\n  ```\n</code></pre>\n",
            "````\na < b\n  ```\n````\n",
        ),
        (
            "<table><tr><td>a</td><td>b</td></tr><tr><td>c</td></tr></table>\n",
            "a b\\\nc\n",
        ),
        (
            "<details><summary>More</summary>\n\n*text*\n\n</details>\n",
            "**More**\n\n*text*\n\n\n",
        ),
        (
            "<style>p { color: red }</style>\n<div>a</STYLE></div><hr>\n",
            "\n\n\na\n\n***\n",
        ),
        ("<div title=\"a > b\">c</div>\n", "c\n"),
        (
            "<div><b.txt> <i@e.invalid></div>\n",
            "&#60;b.txt> &#60;i@e.invalid>\n",
        ),
        ("<div><b>a</b> b <i>c</i> d</div>\n", "**a** b *c* d\n"),
        ("<div title=\"open>c</div>\n", "c\n"),
        // The lines around it are not drawn into it, and it stays where it is.
        (
            "- a\n  <div>b\n  <hr>c</div>\n  d\n",
            "- a\n\n  b\n  \n  ***\n  \n  c\n  \n  d\n",
        ),
        ("> <div>a<br>b</div>\n> c\n", "> a\\\n> b\n> \n> c\n"),
        ("1. <div>a<p>b</div>\n", "1. a\n   \n   b\n"),
        ("a\n<div>b</div>\n", "a\n\nb\n"),
        ("<!-- a -->\n# B\n", "\n\n# B\n"),
    ];
    for (html, expected) in cases {
        assert_eq!(text(html), expected, "{html}");
    }
}

#[test]
fn html_in_a_line_becomes_markdown() {
    let cases = [
        ("a<br>b <br/>\nc", "a\\\nb \\\nc"),
        ("| a<br>b |\n|--|", "| a b |\n|--|"),
        (
            "Press <kbd>Ctrl</kbd> or <kbd>`</kbd>",
            "Press `Ctrl` or <kbd>`</kbd>",
        ),
        (
            "<b>a</b> <i>.b.</i> c<sub>2</sub>",
            "**a** <i>.b.</i> c<sub>2</sub>",
        ),
        ("Run <a href=\"b_c\">d *e*</a>.", "Run [d *e*](<b_c>)."),
        (
            "A <a href=\"b\">[c](d)</a> <a href=\"b\">]</a>",
            "A <a href=\"b\">[c](d)</a> <a href=\"b\">]</a>",
        ),
        ("cp <from> <to>, Vec<T>", "cp &lt;from> &lt;to>, Vec&lt;T>"),
        ("See <img src=\"a.png\" alt=\"b\">", "See ![b](<a.png>)"),
        ("<b>a\n\nb</b>", "<b>a\n\nb</b>"),
    ];
    for (html, expected) in cases {
        assert_eq!(text(html), expected, "{html}");
    }
}

#[test]
fn pictures_are_found_beside_the_document() {
    let folder = Folder::new();
    let file = folder.file("a b.png", "x");
    std::fs::create_dir(folder.at("docs")).unwrap();
    let read = |text: &str| Page::read(text, Some(folder.path()));
    let picture = |link: Option<&str>| Picture {
        path: file.clone(),
        link: link.map(str::to_owned),
    };

    let page =
        read("![a](a%20b.png?raw=true) ![b](gone.png) ![c](docs) ![d](https://e.invalid/a.png)");
    assert_eq!(
        page.pictures,
        HashMap::from([("a%20b.png?raw=true".to_owned(), picture(None))])
    );

    // One in a link is drawn, for the interface knows where it leads. A badge of the web is not.
    let page = read("[![a](<a b.png>)](x) [![CI](https://e.invalid/ci.svg)](y)");
    assert_eq!(
        page.text,
        "![a](<a b.png>) [![CI](https://e.invalid/ci.svg)](y)"
    );
    assert_eq!(page.pictures.get("a b.png"), Some(&picture(Some("x"))));
    for html in [
        "<a href=\"x\"><img src=\"a b.png\" alt=\"a\"></a>",
        "text <a href=\"x\"><img src=\"a b.png\" alt=\"a\"></a>",
        "<p><a href=\"x\">\n  <img src=\"a b.png\" alt=\"a\">\n</a></p>",
        "[<img src=\"a b.png\" alt=\"a\">](x)",
    ] {
        let page = read(html);
        assert_eq!(
            page.text.trim_start_matches("text "),
            "![a](<a b.png>)",
            "{html}"
        );
        assert_eq!(
            page.pictures.get("a b.png"),
            Some(&picture(Some("x"))),
            "{html}"
        );
    }
    let badges = read("<p><a href=\"x\"><img src=\"https://e.invalid\" alt=\"CI\"></a></p>");
    assert_eq!(badges.text, "[CI](<x>)");
    // With text beside it, the link stays.
    let mixed = "[![a](<a b.png>) more](x)";
    assert_eq!(read(mixed).text, mixed);
}

#[test]
fn links_find_their_place() {
    let source = "---\na: b\n---\n<a name=\"Top\"></a>\n\n# A *b* `c`: Größe!\n<br>\n\n## Same\n- # Same\n\n\
        <h2 id=\"own\">In <b>HTML</b></h2>\n\ntext<br>\n\n### Last";
    let page = Page::read(source, None);
    let place = |name: &str| {
        let at = page.place_of(name)?;
        page.text.get(at..)?.lines().next()
    };
    assert_eq!(place("a-b-c-größe"), Some("# A *b* `c`: Größe!"));
    assert_eq!(
        place("top"),
        Some("# A *b* `c`: Größe!"),
        "the next thing that is shown"
    );
    assert_eq!(
        (place("same"), place("same-1")),
        (Some("## Same"), Some("- # Same"))
    );
    assert_eq!(
        (place("own"), place("in-html")),
        (Some("## In **HTML**"), Some("## In **HTML**"))
    );
    assert_eq!((place("last"), place("none")), (Some("### Last"), None));
    // One that follows right after something that was written in another way.
    let page = Page::read("---\na: b\n---\n# C", None);
    assert_eq!(page.place_of("c"), page.text.find("# C"));
}

#[test]
fn addresses_lead_to_files_places_and_the_web() {
    let folder = Folder::new();
    let file = folder.file("a b.md", "x");
    std::fs::create_dir(folder.at("docs")).unwrap();
    let of = |address: &str| Destination::of(address, folder.path());
    let path = |path, is_folder| Some(Destination::Path { path, is_folder });
    assert_eq!(of("a%20b.md#part"), path(file.clone(), false));
    assert_eq!(of("docs/"), path(folder.at("docs/"), true));
    let whole = file.to_str().unwrap();
    let is_here = whole.starts_with('/');
    let expected = is_here.then(|| path(file.clone(), false)).flatten();
    assert_eq!(of(whole), expected, "no document names a disk");
    assert_eq!(of("gone.md"), None);
    let odd = folder.path().join("a b: c.md");
    if std::fs::write(&odd, "x").is_ok() && folder.names().len() == 3 {
        assert_eq!(of("a%20b:%20c.md"), path(odd, false), "that is no scheme");
    }
    assert_eq!(
        of("#user-content-Gr%C3%B6%C3%9Fe"),
        Some(Destination::Anchor("größe".into()))
    );
    for web in [
        "https://e.invalid/a",
        "HTTP://e.invalid",
        "mailto:a@e.invalid",
    ] {
        assert_eq!(of(web), Some(Destination::Web(web.into())));
    }
    for other in [
        "javascript:x",
        "file:///etc",
        "//e.invalid/a",
        "%2F%2Fe.invalid/a/b",
        r"\\e.invalid\a\b",
        "%5C%5Ce.invalid%5Ca%5Cb",
        "",
        "data:text/html,x",
    ] {
        assert_eq!(of(other), None, "{other}");
    }
}

/// Text made of the pieces that mean something, in any order, is read without harm, and what
/// comes out is not taken for something else the second time.
#[test]
fn any_text_can_be_read() {
    let pieces = [
        "\n",
        "\n\n",
        "    ",
        "> ",
        "- ",
        "1. ",
        "# ",
        "```",
        "`",
        "*",
        "[",
        "]",
        "(",
        ")",
        "!",
        "[^1]",
        "[^1]: ",
        "[!NOTE]",
        "<a href=\"x\">",
        "</a>",
        "<b>",
        "</b>",
        "<div>",
        "</div>",
        "<img src=a>",
        "<!--",
        "-->",
        "<pre>",
        "</pre>",
        "<a \"",
        "|",
        "|-|",
        "é",
        "\r\n",
        "&amp;",
        "\\",
        "---\n",
        "a: b\n",
        "text ",
        "<li>",
        "<br>",
        "<T>",
        "$",
        "\0",
        "\t",
        "<h1>",
    ];
    let mut state = 7_u64;
    for _ in 0..3000 {
        let mut source = String::new();
        for _ in 0..40 {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            source.push_str(pieces[(state >> 33) as usize % pieces.len()]);
        }
        let page = Page::read(&source, None);
        for (name, at) in &page.anchors {
            assert!(page.text.get(*at..).is_some(), "{name} of {source:?}");
        }
    }
}

#[test]
fn hostile_text_takes_no_time() {
    let long = |piece: &str| piece.repeat(MOST_BYTES / piece.len());
    let mut took = Vec::new();
    for piece in [
        "<a \"", "<div <", "<svg>", "<b>", "<br>", "</a", "[^1]", "[^a]:b\n", "<h1>a", "[", "[a](",
        "*a ", "**a", "_", "`a``", "> ", "- ", "|a", "![", "~~a ", "&", "\\",
    ] {
        let start = std::time::Instant::now();
        Page::read(&long(piece), None);
        Page::read(&format!("<div>{}", long(piece)), None);
        took.push((start.elapsed(), piece));
    }
    took.sort_unstable();
    let all: std::time::Duration = took.iter().map(|(time, _)| time).sum();
    assert!(all.as_secs() < 15, "{all:?}, the slowest last: {took:?}");
}

#[test]
fn hostile_text_does_not_grow() {
    // Every new line gets the marks of all quotes.
    let quotes = ">".repeat(8000);
    let blocks = [
        " <div>".to_owned() + &"<br>".repeat(8000),
        " a<br>b".repeat(8000),
    ];
    for block in blocks {
        let source = quotes.clone() + &block;
        let page = Page::read(&source, None);
        assert_eq!(page.text, source, "it is shown as it is written");
        let small = Page::read(&format!("{}{block}", ">".repeat(20)), None);
        assert!(small.text.len() < 60 * 8000 && !small.text.contains("<br>"));
    }
}

#[test]
fn many_names_and_edits_take_no_time() {
    let source = "# a<b>c</b>\n".repeat(MOST_BYTES / 12);
    let start = std::time::Instant::now();
    let page = Page::read(&source, None);
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
    let last = page.anchors.last().unwrap().1;
    assert_eq!(page.text.get(last..), Some("# a**c**\n"));
}

#[test]
fn a_long_document_is_cut_after_a_line() {
    let page = Page::read(&"A line of it.\n".repeat(40_000), None);
    assert!(page.is_cut && page.text.ends_with("it.\n") && page.text.len() <= MOST_BYTES);
}
