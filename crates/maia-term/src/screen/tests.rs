use std::path::Path;

use maia_base::text::Needle;

use super::read::{Place, Span};
use super::{CursorShape, Screen, Size};
use crate::cell::{Cell, Colour, Looks, Style};
use crate::emulator::Emulator;
use crate::history::HISTORY_BYTES;
use crate::mouse::{Button, Encoding, Modifiers, MouseEvent, Tracking};

fn size(columns: u16, rows: u16) -> Size {
    Size { columns, rows }
}

/// A terminal after a program wrote `bytes` to it.
fn terminal(columns: u16, rows: u16, bytes: impl AsRef<[u8]>) -> Emulator {
    let mut emulator = Emulator::new(size(columns, rows));
    emulator.feed(bytes.as_ref());
    emulator
}

/// The rows on screen as text.
fn rows(emulator: &Emulator) -> Vec<String> {
    let screen = &emulator.screen;
    let first = screen.history.next();
    (first..first + screen.rows.len() as u64)
        .map(|row| row_text(screen, row))
        .collect()
}

fn row_text(screen: &Screen, row: u64) -> String {
    screen.text(Span {
        from: Place { row, column: 0 },
        to: Place { row, column: 5000 },
    })
}

fn cell(emulator: &Emulator, column: usize, row: usize) -> Cell {
    emulator.screen.rows[row].cell(column)
}

fn cursor(emulator: &Emulator) -> (usize, usize) {
    (emulator.screen.cursor.x, emulator.screen.cursor.y)
}

fn at(row: u64, column: usize) -> Place {
    Place { row, column }
}

#[test]
fn it_writes_wraps_and_moves() {
    let t = terminal(10, 3, "hello world, wrap me");
    assert_eq!(rows(&t), ["hello worl", "d, wrap me", ""]);
    let both = Span::new(at(0, 0), at(1, 9));
    assert_eq!(
        t.screen.text(both),
        "hello world, wrap me",
        "a row that ran on copies as one line"
    );
    assert_eq!(
        cursor(&t),
        (9, 1),
        "the last column holds the cursor until the next character wraps"
    );
    assert_eq!(
        rows(&terminal(20, 3, "ab\x08c\r\nx\ty\x07")),
        ["ac", "x       y", ""]
    );
    let moved = terminal(10, 3, "\x1b[2;3Hx\x1b[Hy\x1b[3;9H\x1b[2Dz\x1b[A\x1b[Cw");
    assert_eq!(rows(&moved), ["y", "  x     w", "      z"]);
    assert_eq!(
        rows(&terminal(30, 1, "\x1b[2Ia\x1b[Zb")),
        ["                b"],
        "tab stops forth and back"
    );
    let t = terminal(10, 2, "1\r\n2\r\n3\r\n4");
    assert_eq!(rows(&t), ["3", "4"]);
    assert_eq!(
        (t.screen.history(), t.screen.text(both)),
        (2, "1\n2".to_owned())
    );
}

#[test]
fn without_wrapping_the_last_column_is_written_over() {
    assert_eq!(rows(&terminal(5, 2, "\x1b[?7labcdefgh")), ["abcdh", ""]);
    assert_eq!(rows(&terminal(5, 2, "\x1b[?7labcd漢")), ["abc漢", ""]);
}

#[test]
fn it_erases_inserts_and_deletes() {
    let one = |bytes: &str| rows(&terminal(10, 1, bytes)).remove(0);
    assert_eq!(one("abcdef\x1b[3D\x1b[K"), "abc");
    assert_eq!(one("abcdef\x1b[3D\x1b[1K"), "    ef");
    assert_eq!(one("abcdef\x1b[2K"), "");
    assert_eq!(one("abcdef\x1b[1;3H\x1b[2@"), "ab  cdef");
    assert_eq!(one("abcdef\x1b[1;2H\x1b[2P"), "adef");
    assert_eq!(one("abcdef\x1b[1;2H\x1b[2X"), "a  def");
    assert_eq!(one("abcdef\x1b[1;2H\x1b[4hXY\x1b[4lZ"), "aXYZcdef");
    assert_eq!(one("ab\x1b[5b"), "abbbbbb", "the last character again");
    let most = terminal(10, 4, "ab\x1b[65535b");
    assert_eq!(rows(&most)[..3], ["abbbbbbbbb", "bb", ""], "a row of it");
    assert_eq!(
        rows(&terminal(10, 3, "aa\r\nbbbb\r\ncc\x1b[2;3H\x1b[J")),
        ["aa", "bb", ""]
    );
    assert_eq!(
        rows(&terminal(10, 3, "aa\r\nbbbb\r\ncc\x1b[2;3H\x1b[1J")),
        ["", "   b", "cc"]
    );
    let mut t = terminal(10, 3, "1\r\n2\r\n3\x1b[2;1H\x1b[L");
    assert_eq!(rows(&t), ["1", "", "2"]);
    t.feed(b"\x1b[M");
    assert_eq!(rows(&t), ["1", "2", ""]);
    let t = terminal(10, 2, "\x1b[44m\x1b[K\x1b[2;3H\x1b[@\x1b[P");
    let blue = Colour::Palette(4);
    let papers = [
        cell(&t, 5, 0),
        cell(&t, 2, 1),
        cell(&t, 9, 1),
        cell(&t, 1, 1),
    ]
    .map(|cell| cell.style.paper);
    assert_eq!(
        papers,
        [blue, Colour::Default, blue, Colour::Default],
        "erased cells keep the background in use"
    );
}

/// The end of a row that ran on, once erased, ends its line.
#[test]
fn an_erased_edge_no_longer_runs_on() {
    let t = terminal(5, 3, "abcdefg\x1b[1;3H\x1b[K");
    assert_eq!(t.screen.text(t.screen.line(0)), "ab");
}

#[test]
fn a_region_scrolls_by_itself() {
    let mut t = terminal(10, 5, "1\r\n2\r\n3\r\n4\r\n5\x1b[2;4r\x1b[4;1H\n");
    assert_eq!(rows(&t), ["1", "3", "4", "", "5"]);
    assert_eq!(
        t.screen.history(),
        0,
        "a region's rows do not go to the history"
    );
    t.feed(b"\x1b[2;1H\x1bM");
    assert_eq!(rows(&t), ["1", "", "3", "4", "5"]);
    t.feed(b"\x1b[r\x1b[5;1H\n");
    assert_eq!(rows(&t), ["", "3", "4", "5", ""]);
    // Moving stops at the region's edges, and with an origin rows count from its top.
    t.feed(b"\x1b[2;4r\x1b[3;1H\x1b[9A^\x1b[9Bv\x1b[?6h\x1b[1;5Ho\x1b[6n");
    assert_eq!(
        rows(&t),
        ["", "^   o", "4", "5v", ""][..]
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    );
    assert_eq!(t.screen.take_replies(), b"\x1b[1;6R");
}

#[test]
fn the_alternate_screen_leaves_the_main_one_alone() {
    let mut t = terminal(10, 2, "main text");
    t.feed(b"\x1b[?1049h");
    assert!(t.screen.is_alternate());
    assert_eq!(rows(&t), ["", ""]);
    t.feed(b"vim\r\n\n\n\n");
    assert_eq!(t.screen.history(), 0);
    t.feed(b"\x1b[1;1Hx\x1b[?1049l");
    assert!(!t.screen.is_alternate());
    assert_eq!(rows(&t), ["main text", ""]);
    assert_eq!(cursor(&t), (9, 0));
}

#[test]
fn colours_and_looks() {
    let t = terminal(
        20,
        1,
        "\x1b[1;31mA\x1b[0m\x1b[38;5;123mB\x1b[48;2;255;0;7mC\x1b[38:2::0:255:9mD\x1b[7;3;4mE\x1b[0;95;102mF\x1b[mG\
         \x1b[1;2mH\x1b[22mI\x1b[4mJ\x1b[4:0mK\x1b[58;5;31mL\x1b[2mM",
    );
    let style = |column| cell(&t, column, 0).style;
    let (red, looks) = (Colour::Palette(1), |style: Style| style.looks);
    assert_eq!(
        style(0),
        Style {
            ink: red,
            looks: Looks::BOLD,
            ..Style::PLAIN
        }
    );
    assert_eq!(
        style(1),
        Style {
            ink: Colour::Palette(123),
            ..Style::PLAIN
        }
    );
    assert_eq!(
        style(2),
        Style {
            paper: Colour::Rgb(255, 0, 7),
            ..style(1)
        }
    );
    assert_eq!(style(3).ink, Colour::Rgb(0, 255, 9));
    assert_eq!(
        looks(style(4)),
        Looks::INVERSE.with(Looks::ITALIC).with(Looks::UNDERLINE)
    );
    assert_eq!(
        (style(5).ink, style(5).paper),
        (Colour::Palette(13), Colour::Palette(10))
    );
    assert_eq!(
        cell(&t, 6, 0),
        Cell {
            character: 'G',
            style: Style::PLAIN
        }
    );
    assert_eq!(looks(style(7)), Looks::BOLD.with(Looks::DIM));
    assert_eq!(
        (looks(style(8)), looks(style(9)), looks(style(10))),
        (Looks::PLAIN, Looks::UNDERLINE, Looks::PLAIN)
    );
    assert_eq!(
        style(11),
        Style::PLAIN,
        "the colour of an underline is not the text's"
    );
    assert_eq!(looks(style(12)), Looks::DIM);
}

#[test]
fn wide_characters_and_marks() {
    let mut t = terminal(10, 2, "a漢b");
    assert_eq!(rows(&t)[0], "a漢b");
    assert!(
        cell(&t, 1, 0).style.looks.has(Looks::WIDE)
            && cell(&t, 2, 0).style.looks.has(Looks::SPACER)
    );
    assert_eq!(cursor(&t), (4, 0));
    t.feed(b"\x1b[1;3Hx");
    assert_eq!(
        rows(&t)[0],
        "a xb",
        "writing over one half blanks the other"
    );
    t.feed("\x1b[1;1H漢漢\x1b[1;2Hyz".as_bytes());
    assert_eq!(rows(&t)[0], " yz", "both halves at once");
    let t = terminal(5, 2, "abcd漢");
    assert_eq!(
        rows(&t),
        ["abcd", "漢"],
        "one that does not fit starts the next row"
    );
    assert_eq!(
        t.screen.text(t.screen.line(0)),
        "abcd漢",
        "and is still on the same line"
    );
    assert_eq!(cursor(&t), (2, 1));
    // Marks stay with their character, on the screen, over the edge and in the history.
    let mut t = terminal(5, 2, "e\u{301}x漢\u{302}z\u{303}");
    let text = "e\u{301}x漢\u{302}z\u{303}";
    assert_eq!((rows(&t)[0].as_str(), cursor(&t)), (text, (4, 0)));
    t.feed(b"\r\n\r\n");
    assert_eq!(row_text(&t.screen, 0), text);
    assert_eq!(
        rows(&terminal(5, 1, "e\u{301}\rax")),
        ["ax"],
        "a new character comes without the old marks"
    );
    let again = terminal(5, 1, "e\u{301}\ra\u{302}x");
    assert_eq!(
        rows(&again),
        ["a\u{302}x"],
        "nor does one with marks of its own"
    );
    let zalgo = format!("a{}", "\u{301}".repeat(5000));
    assert!(
        rows(&terminal(5, 1, zalgo))[0].len() < 20,
        "a flood of marks is cut"
    );
    assert_eq!(
        rows(&terminal(9, 1, "a\u{202e}b\u{2066}")),
        ["ab"],
        "nothing turns the text around"
    );
}

/// Inserting and deleting never leaves half a wide character.
#[test]
fn moving_cells_keeps_wide_characters_whole() {
    let one = |bytes: &str| rows(&terminal(6, 1, bytes)).remove(0);
    assert_eq!(
        one("a漢b漢\x1b[1;3H\x1b[@"),
        "a   b",
        "the cut one is blank, the pushed out one gone"
    );
    assert_eq!(one("a漢b\x1b[1;3H\x1b[P"), "a b");
    assert_eq!(one("漢bc\x1b[1;1H\x1b[P"), " bc");
    assert_eq!(one("漢bc\x1b[1;1H\x1b[X"), "  bc");
}

#[test]
fn another_height() {
    let mut t = terminal(10, 4, "1\r\n2\r\n3\r\n4");
    t.screen.resize(size(10, 2));
    assert_eq!(
        (rows(&t), t.screen.history(), cursor(&t)),
        (vec!["3".to_owned(), "4".to_owned()], 2, (1, 1))
    );
    t.screen.resize(size(10, 4));
    assert_eq!((rows(&t).concat(), cursor(&t)), ("1234".to_owned(), (1, 3)));
    // Rows below the cursor go before any above it do.
    let mut t = terminal(10, 4, "x");
    t.screen.resize(size(10, 2));
    assert_eq!((rows(&t).concat(), t.screen.history()), ("x".to_owned(), 0));
    // The alternate screen and the main one behind it both fit.
    let mut t = terminal(10, 3, "a\r\nb\r\nc\x1b[?1049h1\r\n2\r\n3");
    t.screen.resize(size(4, 2));
    assert_eq!(rows(&t), ["2", "3"]);
    t.feed(b"\x1b[?1049l");
    assert_eq!(rows(&t), ["b", "c"]);
}

/// Another width wraps what was written anew, history included, and the cursor keeps its place
/// in its line; going back gives the old rows back.
#[test]
fn another_width() {
    let state = |t: &Emulator| (rows(t).join("|"), t.screen.history(), cursor(t));
    let is =
        |text: &str, history: usize, cursor: (usize, usize)| (text.to_owned(), history, cursor);
    let mut t = terminal(10, 4, "hello world, it wraps\r\n$ ");
    let before = is("hello worl|d, it wrap|s|$", 0, (2, 3));
    assert_eq!(state(&t), before);
    t.screen.resize(size(25, 4));
    assert_eq!(state(&t), is("hello world, it wraps|$||", 0, (2, 1)));
    t.screen.resize(size(10, 4));
    assert_eq!(state(&t), before);
    // Narrower than the screen holds: the top rows go into the history.
    t.screen.resize(size(6, 4));
    assert_eq!(state(&t), is("world,| it wr|aps|$", 1, (2, 3)));
    t.screen.resize(size(25, 4));
    assert_eq!(state(&t), is("hello world, it wraps|$||", 0, (2, 1)));
    t.feed(b"ls");
    assert_eq!(rows(&t)[1], "$ ls", "typing goes on where the cursor is");
    // A wide character that the edge pushed to the next row comes back to its line.
    let mut t = terminal(5, 2, "abcd漢");
    t.screen.resize(size(10, 2));
    assert_eq!(state(&t), is("abcd漢|", 0, (6, 0)));
    t.screen.resize(size(5, 2));
    assert_eq!(rows(&t), ["abcd", "漢"]);
    // The main screen is wrapped behind a full-screen program.
    let mut t = terminal(10, 3, "hello world\x1b[?1049h");
    t.screen.resize(size(20, 3));
    t.feed(b"\x1b[?1049l");
    assert_eq!((rows(&t)[0].as_str(), cursor(&t)), ("hello world", (11, 0)));
}

/// Rows are filled to the edge, whatever the characters.
#[test]
fn wrapped_rows_are_full() {
    let mut t = terminal(20, 6, "éabcdefgh漢漢");
    t.screen.resize(size(5, 6));
    assert_eq!(rows(&t), ["éabcd", "efgh", "漢漢", "", "", ""]);
    let mut t = terminal(20, 6, "abcdefgh");
    t.screen.resize(size(4, 6));
    assert_eq!(rows(&t)[..3], ["abcd", "efgh", ""]);
}

/// A line that ends in a wide character is as wide as both halves of it: one column less, and
/// the character goes to the next row.
#[test]
fn a_wide_character_at_the_end_of_a_line_is_not_lost() {
    let mut t = terminal(10, 3, "abcdefgh漢\r\n$ ");
    t.screen.resize(size(9, 3));
    assert_eq!(rows(&t), ["abcdefgh", "漢", "$"]);
    t.screen.resize(size(10, 3));
    assert_eq!(rows(&t), ["abcdefgh漢", "$", ""]);
}

/// Colours, links and marks survive the way into the history, another width and back.
#[test]
fn wrapping_keeps_how_text_looks() {
    let bytes = "ab\x1b[31mcdefgh\x1b[m漢 \x1b]8;;http://a.b/\x07link\x1b]8;;\x07 e\u{301}\x1b[44m end\x1b[m\r\n";
    let look = |t: &Emulator| {
        let line = t.screen.oldest();
        let mut seen = Vec::new();
        for row in line..=t.screen.line_of(line).1 {
            let row = t.screen.read(row).unwrap();
            for (column, cell) in row.said().iter().enumerate() {
                let link = row.link_at(column).map(|link| &*link.address);
                let marks: String = row.marks(column).collect();
                if !cell.style.looks.has(Looks::SPACER) {
                    let style = cell.style;
                    seen.push(format!(
                        "{}{marks} {:?} {:?} {link:?}\n",
                        cell.character, style.ink, style.paper
                    ));
                }
            }
        }
        seen.concat()
    };
    let mut t = terminal(40, 3, bytes);
    let before = look(&t);
    assert!(
        before.contains("c Palette(1) Default None")
            && before.contains("k Default Default Some(\"http://a.b/\")")
    );
    assert!(
        before.contains("e\u{301} Default Default None")
            && before.contains("d Default Palette(4) None")
    );
    for columns in [7, 5, 2, 3, 80, 13, 40] {
        t.screen.resize(size(columns, 3));
        assert_eq!(look(&t), before, "{columns} columns");
        t.feed(b"\r\n\r\n");
        assert_eq!(look(&t), before, "{columns} columns, in the history");
    }
}

#[test]
fn answers_and_modes() {
    let mut t = terminal(10, 5, "\x1b[3;5H\x1b[6n\x1b[5n\x1b[c\x1b[>c");
    assert_eq!(
        t.screen.take_replies(),
        b"\x1b[3;5R\x1b[0n\x1b[?62;22c\x1b[>0;10;1c"
    );
    t.feed(b"\x1b[?1h\x1b[?2004h\x1b[?25l\x1b[5 q");
    let screen = &mut t.screen;
    assert!(
        screen.application_cursor() && screen.bracketed_paste() && screen.shape == CursorShape::Bar
    );
    assert_eq!(screen.view().cursor, None);
    t.feed(b"\x1b]0;my\x01 title\x07");
    assert_eq!(t.screen.title(), "my title");
    t.feed("\x1b]0;a\u{202e}gpj\x07\x1b]8;;http://a/\u{202e}b\x07x".as_bytes());
    assert_eq!(t.screen.title(), "agpj", "nothing turns it round");
    assert!(t.screen.hyperlink(at(0, 0)).is_none());
    t.feed(b"\x1b]0;my title\x07");
    assert_eq!(
        rows(&terminal(10, 1, "\x1b(0lqk\x1b(Bq")),
        ["┌─┐q"],
        "boxes as ncurses draws them"
    );
}

/// What a program wrote never comes back as if it was typed, whatever it asks.
#[test]
fn nothing_a_program_wrote_is_sent_back() {
    let asks = "\x1b]0;rm -rf\x07\x1b[21t\x1b[20t\x1b]52;c;?\x07\x1b]52;c;aGk=\x07\x1b]4;1;?\x07\x1b]10;?\x07\x1bP$qm\x1b\\\x1bP+q544e\x1b\\\
                \x1b[?6n\x1b[>q\x1b[18t\x1b[?1$p\x05\x1b[?u";
    assert_eq!(terminal(20, 5, asks).screen.take_replies(), b"");
    let flood = terminal(20, 5, "\x1b[6n".repeat(100_000))
        .screen
        .take_replies();
    assert!(
        flood.len() < 5000,
        "answers nobody reads are not kept: {}",
        flood.len()
    );
}

/// The address of `folder`, on a computer with a name.
fn address_of(folder: &Path) -> String {
    maia_base::uri::from_path(folder).replacen("file://", "file://host", 1)
}

#[test]
fn a_shell_says_its_folder() {
    let folder = std::env::temp_dir().join("a b;c");
    let said = |command: String| {
        let screen = terminal(20, 2, format!("\x1b]{command}\x1b\\")).screen;
        screen.folder().map(Path::to_owned)
    };
    assert_eq!(
        said(format!("7;{}", address_of(&folder))),
        Some(folder.clone())
    );
    assert_eq!(said(format!("9;9;{}", folder.display())), Some(folder));
    assert_eq!(said("9;9;docs".to_owned()), None);
}

/// A prompt that comes over the network, say, is none of the shell that was started here.
#[test]
fn only_our_own_prompt_asks_for_certain() {
    let mut t = terminal(20, 2, "\x1b]133;A;aid=maia\x07");
    assert!(t.screen.is_asked_by_ours());
    assert_eq!(t.screen.command_sent(), 1);
    assert!(!t.screen.is_asked_by_ours());
    t.feed(b"\x1b]133;A;aid=other\x07");
    assert!(!t.screen.is_asked_by_ours());
    assert_eq!(t.screen.command_sent(), 2);
}

/// `reset` gives the terminal a fresh start, but its next prompt is still a new one.
#[test]
fn a_reset_does_not_uncount_the_prompts() {
    let mut t = terminal(20, 2, "\x1b]133;A\x07$ \r\n\x1b]133;A\x07$ ");
    let sent = t.screen.command_sent();
    t.feed(b"reset\r\n\x1bc\x1b]133;A\x07$ ");
    assert!(t.screen.marked() > Some(sent));
    // The next shell may be one that marks none.
    t.feed(b"exec sh\r\n\x1bc$ ");
    assert_eq!(t.screen.marked(), None);
}

/// Who types faster than the shell sends the next command before it asks for one.
#[test]
fn a_command_typed_ahead_is_one() {
    let mut t = terminal(20, 4, "");
    t.screen.command_sent();
    t.feed(b"half\r\n> \x1b]133;A;aid=maia\x07");
    assert!(t.screen.is_asked_by_ours());
    t.feed(b"findstr x");
    assert!(t.screen.is_asked_by_ours(), "it may still be typed");
    t.feed(b"\r\n");
    assert!(!t.screen.is_asked_by_ours());
}

/// A command longer than the parser keeps comes cut off. Half a folder is another folder.
#[test]
fn commands_that_were_cut_off_do_nothing() {
    let long = "x".repeat(9000);
    let folder = std::env::temp_dir().join("ok");
    let address = address_of(&folder);
    let t = terminal(
        20,
        2,
        format!("\x1b]7;{address}\x07\x1b]7;{address}{long}\x07\x1b]8;;http://h/{long}\x07a"),
    );
    assert_eq!(t.screen.folder(), Some(folder.as_path()));
    assert_eq!(t.screen.hyperlink(at(0, 0)), None);
    let many = ";a".repeat(40);
    assert_eq!(
        terminal(20, 2, format!("\x1b]8;;http://h/{many}\x07a"))
            .screen
            .hyperlink(at(0, 0)),
        None
    );
}

#[test]
fn the_history_is_bounded() {
    let mut t = Emulator::new(size(100, 2));
    let mut fed = 0;
    let mut lines = 0;
    while fed < 3 * HISTORY_BYTES {
        let line = format!(
            "\x1b[3{}mline\x1b[m {lines} {}\r\n",
            lines % 8,
            "x".repeat(lines % 60)
        );
        fed += line.len();
        lines += 1;
        t.feed(line.as_bytes());
        assert!(
            t.screen.history_size() <= HISTORY_BYTES,
            "{}",
            t.screen.history_size()
        );
    }
    assert!(
        t.screen.history_size() > HISTORY_BYTES / 2,
        "and most of the room is used"
    );
    let (first, end) = (t.screen.oldest(), t.screen.end());
    assert_eq!(end, lines as u64 + 1);
    for row in [first, first + 1, u64::midpoint(first, end), end - 2] {
        assert_eq!(
            row_text(&t.screen, row),
            format!("line {row} {}", "x".repeat(row as usize % 60)),
            "numbers last"
        );
    }
    // Addresses of links count too, though rows share them.
    let mut t = Emulator::new(size(10, 2));
    for number in 0..5000 {
        t.feed(
            format!(
                "\x1b]8;;http://h/{number}{}\x07a\x1b]8;;\x07\r\n",
                "y".repeat(3000)
            )
            .as_bytes(),
        );
    }
    assert!(t.screen.history_size() <= HISTORY_BYTES && t.screen.history() < 1500);
    let mut t = terminal(10, 2, "1\r\n2\r\n3\x1b[3J");
    assert_eq!(t.screen.history(), 0);
    t.screen.scroll(5);
    assert_eq!(t.screen.scrolled(), 0);
}

/// One line without an end, far longer than a block, is still kept within bounds.
#[test]
fn an_endless_line_is_bounded_too() {
    let mut t = Emulator::new(size(80, 5));
    for _ in 0..200 {
        t.feed(&vec![b'a'; 50_000]);
    }
    assert!(t.screen.history_size() <= HISTORY_BYTES);
    t.screen.resize(size(33, 5));
    assert!(t.screen.history_size() <= HISTORY_BYTES);
    assert_eq!(row_text(&t.screen, t.screen.oldest() + 7), "a".repeat(33));
}

#[test]
fn a_view_scrolled_back_stays_on_its_text() {
    let mut t = terminal(10, 3, "");
    (0..20).for_each(|n| t.feed(format!("{n}\r\n").as_bytes()));
    assert_eq!(
        t.screen
            .view()
            .cursor
            .map(|cursor| (cursor.column, cursor.row)),
        Some((0, 2))
    );
    t.screen.scroll(5);
    let view = t.screen.view();
    let texts = |view: &super::read::View| {
        view.lines
            .iter()
            .map(|line| line.text.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        (texts(&view), view.first, view.cursor),
        (vec!["13".into(), "14".into(), "15".into()], 13, None)
    );
    t.feed(b"more\r\nand more\r\n");
    let later = t.screen.view();
    assert_eq!(
        (texts(&later), later.first, later.scrolled),
        (texts(&view), 13, 7)
    );
    t.screen.scroll(-6);
    assert_eq!(texts(&t.screen.view()), ["19", "more", "and more"]);
    t.screen.show(2);
    let view = t.screen.view();
    assert!((view.first..view.first + 3).contains(&2));
    t.screen.scroll(isize::MIN);
    assert_eq!(t.screen.scrolled(), 0);
}

/// Lines that did not change are handed out again as they are.
#[test]
fn only_changed_lines_are_made_again() {
    let mut t = terminal(20, 4, "one\r\ntwo\r\nthree\r\nfour");
    let same = |before: &[std::sync::Arc<crate::line::Line>],
                after: &[std::sync::Arc<crate::line::Line>]| {
        before
            .iter()
            .map(|line| {
                after
                    .iter()
                    .position(|other| std::sync::Arc::ptr_eq(line, other))
            })
            .collect::<Vec<_>>()
    };
    let first = t.screen.view().lines;
    assert_eq!(
        same(&first, &t.screen.view().lines),
        [Some(0), Some(1), Some(2), Some(3)]
    );
    t.feed(b"\x1b[2;1HTWO");
    let second = t.screen.view().lines;
    assert_eq!(same(&first, &second), [Some(0), None, Some(2), Some(3)]);
    assert_eq!(second[1].text, "TWO");
    t.feed(b"\x1b[4;1H\n");
    let third = t.screen.view().lines;
    assert_eq!(
        same(&second, &third),
        [None, Some(0), Some(1), Some(2)],
        "scrolled"
    );
    t.screen.scroll(1);
    let kept = t.screen.view().lines;
    assert_eq!(
        same(&kept, &t.screen.view().lines),
        [Some(0), Some(1), Some(2), Some(3)]
    );
    t.screen.resize(size(2, 4));
    t.screen.scroll(-100);
    t.screen.scroll(100);
    assert_eq!(
        t.screen.view().lines[0].text,
        "on",
        "numbers mean other rows at another width"
    );
}

#[test]
fn a_line_says_how_to_draw_it() {
    let mut t = terminal(20, 2, "ab\x1b[1;31mcé漢d\x1b[m \u{e0b0}\x1b[7m  \x1b[m");
    let line = t.screen.view().lines.remove(0);
    assert_eq!(line.text, "abcé  d    ");
    let red = Style {
        ink: Colour::Palette(1),
        looks: Looks::BOLD,
        ..Style::PLAIN
    };
    let spans: Vec<_> = line
        .spans
        .iter()
        .map(|span| {
            (
                span.columns.clone(),
                line.text.get(span.bytes.clone()).unwrap(),
                span.style,
            )
        })
        .collect();
    assert_eq!(
        spans,
        [
            (2..7, "cé  d", red),
            (
                9..11,
                "  ",
                Style {
                    looks: Looks::INVERSE,
                    ..Style::PLAIN
                }
            )
        ]
    );
    let pinned: Vec<_> = line
        .pinned
        .iter()
        .map(|pinned| (pinned.column, pinned.columns, pinned.character))
        .collect();
    assert_eq!(pinned, [(4, 2, '漢'), (8, 1, '\u{e0b0}')]);
    let mut t = terminal(5, 3, "abcd漢fghe\u{301}");
    let lines = t.screen.view().lines;
    assert_eq!(
        [&lines[0], &lines[1], &lines[2]].map(|line| (line.runs_on, line.short)),
        [(true, true), (true, false), (false, false)]
    );
    assert_eq!(
        (lines[2].pinned[0].character, &lines[2].pinned[0].marks[..]),
        ('e', &['\u{301}'][..])
    );
}

/// The frame of a full-screen program is a few runs of text, not a character at a time.
#[test]
fn frames_are_text() {
    let mut t = terminal(8, 2, "┌─ é ─┐\r\n│▒⠿│");
    let lines = t.screen.view().lines;
    assert_eq!(lines[0].text, "┌─ é ─┐");
    assert_eq!(lines[0].pinned.len(), 0);
    let own: Vec<char> = lines[1].pinned.iter().map(|it| it.character).collect();
    assert_eq!((lines[1].text.as_str(), own), ("│▒ │", vec!['⠿']));
}

/// A link written with an identity and a bell, cut by what is written over it, and kept on its
/// text when the line is wrapped anew.
#[test]
fn hyperlinks() {
    let mut t = terminal(
        10,
        3,
        "go \x1b]8;id=x1;https://example.com/a;b\x07here and\x1b]8;;\x07 on",
    );
    let link = |t: &Emulator, row: u64, column: usize| {
        t.screen
            .hyperlink(at(row, column))
            .map(|(address, _)| address.to_string())
    };
    let address = Some("https://example.com/a;b".to_owned());
    // "go here an" and "d on": it runs on to the next row, and stops.
    assert_eq!(
        [
            link(&t, 0, 2),
            link(&t, 0, 3),
            link(&t, 1, 0),
            link(&t, 1, 1)
        ],
        [None, address.clone(), address.clone(), None]
    );
    t.screen.resize(size(20, 3));
    assert_eq!(rows(&t)[0], "go here and on");
    let row = t.screen.history.next();
    let linked: Vec<usize> = (0..20)
        .filter(|&column| link(&t, row, column) == address)
        .collect();
    assert_eq!(linked, (3..11).collect::<Vec<_>>());
    t.feed(b"\x1b[1;4HHE");
    assert_eq!(
        [link(&t, row, 3), link(&t, row, 4), link(&t, row, 5)],
        [None, None, address],
        "written over, it is no link"
    );
    let columns: Vec<_> = t.screen.view().lines[0]
        .links
        .iter()
        .map(|link| link.columns.clone())
        .collect();
    assert!(columns.len() == 1 && columns[0] == (5..11));
    t.feed(b"\x1b[1;7H\x1b[2@");
    let columns: Vec<_> = t.screen.view().lines[0]
        .links
        .iter()
        .map(|link| link.columns.clone())
        .collect();
    assert_eq!(columns, [5..6, 8..13], "cells put into it part it");
}

#[test]
fn the_mouse_in_every_mode() {
    let none = Modifiers::default();
    let mut t = terminal(300, 5, "");
    let report = |t: &Emulator, event, column, row, held| {
        t.screen
            .mouse()
            .report(event, column, row, held)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    };
    let is = |text: &str| Some(text.to_owned());
    let (press, release) = (
        MouseEvent::Press(Button::Left),
        MouseEvent::Release(Button::Right),
    );
    let drag = MouseEvent::Move(Some(Button::Left));
    assert_eq!(report(&t, press, 2, 3, none), None, "not asked for");
    t.feed(b"\x1b[?1006;1000h");
    assert_eq!(
        (t.screen.mouse().tracking, t.screen.mouse().encoding),
        (Tracking::Clicks, Encoding::Sgr)
    );
    assert_eq!(report(&t, press, 2, 3, none), is("\x1b[<0;3;4M"));
    assert_eq!(report(&t, release, 2, 3, none), is("\x1b[<2;3;4m"));
    assert_eq!(
        report(
            &t,
            MouseEvent::WheelUp,
            0,
            0,
            Modifiers { ctrl: true, ..none }
        ),
        is("\x1b[<80;1;1M")
    );
    assert_eq!(
        report(
            &t,
            MouseEvent::WheelDown,
            0,
            0,
            Modifiers {
                shift: true,
                alt: true,
                ..none
            }
        ),
        is("\x1b[<77;1;1M")
    );
    assert_eq!(report(&t, drag, 4, 0, none), None, "clicks only");
    t.feed(b"\x1b[?1002h");
    assert_eq!(report(&t, drag, 4, 0, none), is("\x1b[<32;5;1M"));
    assert_eq!(
        report(&t, MouseEvent::Move(None), 4, 0, none),
        None,
        "drags only"
    );
    t.feed(b"\x1b[?1003h");
    assert_eq!(
        report(&t, MouseEvent::Move(None), 4, 0, none),
        is("\x1b[<35;5;1M")
    );
    // xterm's own bytes, which cannot say a column past 223.
    t.feed(b"\x1b[?1006l");
    let bytes = |event, column, held| t.screen.mouse().report(event, column, 3, held);
    let right = MouseEvent::Press(Button::Right);
    assert_eq!(
        bytes(
            right,
            2,
            Modifiers {
                shift: true,
                ..none
            }
        ),
        Some(vec![0x1b, b'[', b'M', 38, 35, 36])
    );
    assert_eq!(
        bytes(release, 222, none),
        Some(vec![0x1b, b'[', b'M', 35, 255, 36])
    );
    assert_eq!(bytes(press, 223, none), None);
    t.feed(b"\x1b[?1015h");
    assert_eq!(
        report(&t, MouseEvent::Press(Button::Middle), 2, 3, none),
        is("\x1b[33;3;4M")
    );
    t.feed(b"\x1b[?1015l\x1b[?1005h");
    assert_eq!(report(&t, press, 250, 0, none), is("\x1b[M \u{11b}!"));
    // The oldest mode: presses only, and nothing about keys.
    t.feed(b"\x1b[?1005l\x1b[?9h");
    assert_eq!(
        report(&t, press, 0, 0, Modifiers { ctrl: true, ..none }),
        is("\x1b[M !!")
    );
    assert_eq!(report(&t, release, 0, 0, none), None);
    t.feed(b"\x1b[?9l");
    assert_eq!(report(&t, press, 0, 0, none), None);
}

/// Finding goes through the history and the screen, a line that ran on as one. A double click
/// takes a word, a path with its line number whole, and a triple click the line.
#[test]
fn it_finds_and_selects() {
    let mut t = terminal(
        10,
        3,
        "alpha one\r\n123456 Beta\r\nsee ~/src/main.rs:12, ok\r\n",
    );
    (0..20).for_each(|n| t.feed(format!("{n} beta\r\n").as_bytes()));
    let screen = &t.screen;
    let find = |query: &str, most| screen.find(&Needle::typed(query).unwrap(), most);
    let hits = find("beta", 100);
    assert_eq!(hits.len(), 21);
    assert_eq!(
        hits[0],
        Span {
            from: at(1, 7),
            to: at(2, 0)
        },
        "over the edge"
    );
    assert_eq!(screen.text(hits[0]), "Beta");
    assert!(hits.is_sorted_by_key(|hit| hit.from));
    assert_eq!(find("Beta", 100).len(), 1, "a capital makes case matter");
    assert_eq!(
        find("beta", 5),
        hits[16..],
        "the newest when there are too many"
    );
    assert_eq!(find("zzz", 100), []);
    let word = |row, column| {
        screen
            .word(at(row, column))
            .map(|span| screen.text(span))
            .unwrap_or_default()
    };
    assert_eq!(word(2, 0), "Beta");
    // "see ~/src/", "main.rs:12" and ", ok"
    assert_eq!(word(4, 2), "~/src/main.rs:12");
    assert_eq!(
        screen.word(at(1, 6)),
        Some(Span::new(at(1, 6), at(1, 6))),
        "a blank alone"
    );
    assert_eq!(word(5, 0), ",");
    assert_eq!(screen.text(screen.line(4)), "see ~/src/main.rs:12, ok");
    let t = terminal(30, 2, "read ~/notes.md. then a.b, c?");
    let word = |column| {
        t.screen
            .word(at(0, column))
            .map(|span| t.screen.text(span))
            .unwrap_or_default()
    };
    assert_eq!(
        [word(6), word(15), word(22), word(27)],
        ["~/notes.md", "~/notes.md.", "a.b", "c"]
    );
}

/// The line that starts in the history and ends on the screen is searched whole, and once.
#[test]
fn it_finds_what_lies_across_the_top_of_the_screen() {
    let mut t = terminal(5, 2, "xx needle and 漢needle end");
    let hits = t.screen.find(&Needle::typed("needle").unwrap(), 100);
    assert!(t.screen.history() > 0);
    assert_eq!(
        hits.iter()
            .map(|&hit| t.screen.text(hit))
            .collect::<Vec<_>>(),
        ["needle", "needle"]
    );
    t.feed(b"\r\n\n\n\n");
    assert_eq!(
        t.screen.find(&Needle::typed("needle").unwrap(), 100),
        hits,
        "all of it in the history"
    );
    let wide = t.screen.find(&Needle::typed("漢").unwrap(), 100);
    assert_eq!(
        wide[0].to.column,
        wide[0].from.column + 1,
        "both halves of a wide character"
    );
}

/// Numbers that look random and are the same every time.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below as u64) as usize
    }
}

/// Bits of output as hostile as they come, in any order and cut anywhere.
fn noise(dice: &mut Dice) -> Vec<u8> {
    const PIECES: [&[u8]; 34] = [
        b"plain text ",
        b"\r\n",
        b"\n",
        "漢字".as_bytes(),
        "e\u{301}".as_bytes(),
        "👩\u{200d}💻".as_bytes(),
        b"\x1b[31;44m",
        b"\x1b[m",
        b"\x1b[K",
        b"\x1b[1J",
        b"\x1b[2J",
        b"\x1b[3J",
        b"\x1b[5@",
        b"\x1b[3P",
        b"\x1b[2L",
        b"\x1b[M",
        b"\x1b[3;7r",
        b"\x1b[r",
        b"\x1b[?1049h",
        b"\x1b[?1049l",
        b"\x1b[999;999H",
        b"\x1b[H",
        b"\x1b[65535b",
        b"\x1b[65535S",
        b"\x1b[65535T",
        b"\x1bM",
        b"\x1b]8;;http://x/\x07",
        b"\x1b]8;;\x1b\\",
        b"\x1b[4h",
        b"\x1b[4l",
        b"\x1b[?6h",
        b"\x1b[?7l",
        b"\x1b[?7h",
        b"\x1bP+q\x9c",
    ];
    let mut bytes = Vec::new();
    for _ in 0..dice.roll(60) {
        match dice.roll(12) {
            0 => bytes.push(dice.roll(256) as u8),
            1 => bytes
                .extend_from_slice(format!("\x1b[{};{}H", dice.roll(12), dice.roll(30)).as_bytes()),
            2 => bytes.extend(std::iter::repeat_n(
                b'a' + dice.roll(26) as u8,
                dice.roll(200),
            )),
            _ => bytes.extend_from_slice(PIECES[dice.roll(PIECES.len())]),
        }
    }
    bytes
}

/// Whatever comes, nothing panics, every row stays as wide as the screen with its wide
/// characters whole, and output cut into pieces draws what it draws in one.
#[test]
fn any_output_leaves_a_sound_screen() {
    for seed in 1..400 {
        let mut dice = Dice(seed * 0x9e37_79b9);
        let (mut whole, mut cut) = (Emulator::new(size(20, 8)), Emulator::new(size(20, 8)));
        for _ in 0..6 {
            let bytes = noise(&mut dice);
            whole.feed(&bytes);
            let mut rest = &bytes[..];
            while !rest.is_empty() {
                let (now, later) = rest.split_at(1 + dice.roll(rest.len().min(9)));
                cut.feed(now);
                rest = later;
            }
            assert_eq!(
                rows(&whole),
                rows(&cut),
                "seed {seed}: {:?}",
                String::from_utf8_lossy(&bytes)
            );
            assert_eq!(cursor(&whole), cursor(&cut));
            let to = size(2 + dice.roll(40) as u16, 1 + dice.roll(12) as u16);
            whole.screen.resize(to);
            cut.screen.resize(to);
            check(&whole, seed);
            whole.screen.scroll(dice.roll(30) as isize - 10);
            let view = whole.screen.view();
            assert_eq!(view.lines.len(), usize::from(to.rows));
            whole.screen.text(whole.screen.everything());
            whole.screen.word(at(view.first, dice.roll(40)));
        }
    }
}

fn check(emulator: &Emulator, seed: u64) {
    let screen = &emulator.screen;
    assert!(screen.cursor.x < screen.columns && screen.cursor.y < screen.rows.len());
    assert_eq!(screen.rows.len(), usize::from(screen.size().rows));
    for row in &screen.rows {
        assert_eq!(row.cells().len(), screen.columns, "seed {seed}");
        for (column, cell) in row.cells().iter().enumerate() {
            let looks = cell.style.looks;
            let right =
                column + 1 < screen.columns && row.cell(column + 1).style.looks.has(Looks::SPACER);
            assert_eq!(
                looks.has(Looks::WIDE),
                right,
                "seed {seed}, column {column}"
            );
        }
        assert!(
            row.cells()[row.used().len()..]
                .iter()
                .all(|cell| *cell == Cell::BLANK),
            "seed {seed}"
        );
    }
}
