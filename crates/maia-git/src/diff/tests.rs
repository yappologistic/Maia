use super::*;

const PATCH: &str = "\
diff --git a/a.rs b/a.rs
index 1111111..2222222 100644
--- a/a.rs
+++ b/a.rs
@@ -3,4 +3,4 @@ fn main() {
 \tkeep
-\tlet old = 1;
+\tlet new = 1;
+\tlet more = 2;
 same
--- a line of dashes
@@ -20 +21 @@
-last
\\ No newline at end of file
+last\r
";

fn read(patch: &str) -> Diff {
    Diff::parse(patch.as_bytes().to_vec(), false, true)
}

fn kinds(diff: &Diff) -> String {
    let sign = |line: &Line| match line.kind {
        LineKind::Same => ' ',
        LineKind::Removed => '-',
        LineKind::Added => '+',
    };
    diff.lines().iter().map(sign).collect()
}

#[test]
fn lines_have_their_numbers_and_counterparts() {
    let diff = read(PATCH);
    assert_eq!(kinds(&diff), " -++ --+");
    let numbers: Vec<_> = diff
        .lines()
        .iter()
        .map(|line| (line.old, line.new))
        .collect();
    assert_eq!(
        numbers,
        [
            (3, 3),
            (4, 0),
            (0, 4),
            (0, 5),
            (5, 6),
            (6, 0),
            (20, 0),
            (0, 21)
        ]
    );
    assert_eq!(diff.hunks().len(), 2);
    assert_eq!(diff.hunks()[0].heading, "fn main() {");
    assert_eq!(diff.hunks()[1].lines, 6..8);
    assert_eq!(diff.text(1), "    let old = 1;");
    assert_eq!(diff.text(5), "-- a line of dashes", "no heading of a file");
    assert_eq!(*diff.changed(1), *std::slice::from_ref(&(8..11)));
    assert_eq!(*diff.changed(2), *std::slice::from_ref(&(8..11)));
    assert!(diff.changed(3).is_empty() && diff.changed(0).is_empty());
    assert_eq!(
        diff.text(7),
        "last\u{240d}",
        "how the line ends is the change"
    );
    assert_eq!(diff.counts(), (3, 3));
}

#[test]
fn sides_put_a_line_level_with_what_replaced_it() {
    let rows = read(PATCH).sides();
    let both = |old, new| SideRow::Lines(old, new);
    assert_eq!(
        rows,
        [
            SideRow::Hunk(0),
            both(Some(0), Some(0)),
            both(Some(1), Some(2)),
            both(None, Some(3)),
            both(Some(4), Some(4)),
            both(Some(5), None),
            SideRow::Hunk(1),
            both(Some(6), Some(7)),
        ]
    );
}

#[test]
fn what_has_no_lines_says_why() {
    let of = |text: &str| Diff::parse(text.as_bytes().to_vec(), false, true).nothing;
    let binary = "diff --git a/x b/x\nindex 1..2 100644\nBinary files a/x and b/x differ\n";
    assert_eq!(of(binary), Some(Nothing::Binary));
    let mode = "diff --git a/x b/x\nold mode 100644\nnew mode 100755\n";
    assert_eq!(of(mode), Some(Nothing::NoTextChanged));
    assert_eq!(of(PATCH), None);
    assert_eq!(Diff::of_new_file(b"", false).nothing, Some(Nothing::Empty));
    let zero = Diff::of_new_file(b"a\0b", false);
    assert_eq!(zero.nothing, Some(Nothing::Binary));
}

#[test]
fn a_new_file_is_one_hunk_that_goes_as_a_whole() {
    let diff = Diff::of_new_file(b"one\n\ntwo", false);
    assert_eq!(kinds(&diff), "+++");
    assert_eq!((diff.text(1), diff.text(2)), ("".into(), "two".into()));
    assert_eq!(diff.lines()[2].new, 3);
    assert!(diff.patch(0, Direction::Stage).is_none());
}

#[test]
fn a_cut_diff_keeps_its_whole_hunks_usable() {
    let cut = PATCH.rfind("-last").unwrap();
    let diff = Diff::parse(PATCH.as_bytes()[..cut + 3].to_vec(), true, true);
    assert!(diff.is_cut);
    assert!(diff.patch(0, Direction::Stage).is_some());
    assert!(diff.patch(1, Direction::Stage).is_none());
}

#[test]
fn long_lines_are_cut_where_a_character_ends() {
    let text = "\u{e9}".repeat(3000);
    let diff = Diff::of_new_file(text.as_bytes(), false);
    let shown = diff.text(0);
    assert!(shown.ends_with('\u{2026}') && shown.len() < 2010);
}

#[test]
fn nothing_git_could_print_is_a_panic() {
    let mut seed = 3_u64;
    let mut next = move || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as usize
    };
    let odd = [
        "@@ -1,4294967295 +1,4294967295 @@\n",
        "@@ -4294967295,2 +0,0 @@\n",
        "@@ -0,0 +0,0 @@\n",
        "\\ No newline\n",
        "@@@ -1 -1 +1 @@@\n",
    ];
    for _ in 0..3000 {
        let mut text = PATCH.as_bytes().to_vec();
        for _ in 0..next() % 4 {
            let (at, what) = (next() % text.len(), odd[next() % odd.len()]);
            text.splice(at..at, what.bytes());
            let cut = next() % text.len();
            text.truncate(cut.max(1));
        }
        let diff = Diff::parse(text, next() % 2 == 0, true);
        let all: Vec<usize> = (0..diff.lines().len()).collect();
        for hunk in 0..diff.hunks().len() {
            let _ = diff.patch(hunk, Direction::Stage);
            let _ = diff.patch_of_lines(hunk, &all, Direction::Unstage);
        }
        let _ = diff.sides();
        for line in all {
            let _ = diff.changed(line);
        }
    }
}

#[test]
fn what_turns_text_round_is_seen() {
    let diff = read("@@ -1 +1 @@\n-“a”\n+a\u{202e}b\u{2066}\n");
    assert_eq!(diff.text(0), "“a”");
    assert_eq!(diff.text(1), "a<U+202E>b<U+2066>");
}

#[test]
fn a_patch_that_came_to_harm_brings_nothing_down() {
    maia_testkit::cases(400, |dice| {
        let raw = match dice.below(4) {
            0 => dice.bytes(200),
            _ => dice.damaged(PATCH.as_bytes()),
        };
        let diff = Diff::parse(raw, dice.once_in(2), true);
        let count = diff.lines().len();
        for at in 0..count {
            let text = diff.text(at);
            for part in diff.changed(at) {
                assert!(text.get(part).is_some(), "a part of {text:?}");
            }
        }
        // Side by side there is every line, once or on both sides.
        let mut seen = vec![0; count];
        for row in diff.sides() {
            if let SideRow::Lines(old, new) = row {
                let sides = old.into_iter().chain(new.filter(|new| Some(*new) != old));
                sides.for_each(|at| seen[at] += 1);
            }
        }
        assert!(seen.iter().all(|times| *times == 1), "{seen:?}");
        for hunk in 0..diff.hunks().len() {
            let lines = diff.hunks()[hunk].lines.clone();
            assert!(lines.start <= lines.end && lines.end <= count);
            diff.splits(hunk);
            diff.patch(hunk, Direction::Stage);
        }
    });
}
