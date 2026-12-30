//! The terminal, drives, columns, the stack and what is chosen for other programs.

use maia_desktop::portal::{Choice, Filter, Mode, Pick, Rule};
use maia_term::Program;

use super::{Scene, go};
use crate::app::App;
use crate::tab::{Reach, Step};

pub(super) const ALL: &[Scene] = &[
    ("view-terminal", terminal),
    ("view-terminal-dark", terminal_dark),
    ("view-terminal-tabs", terminal_tabs),
    ("view-terminal-prompt", terminal_prompt),
    ("view-terminal-find", terminal_find),
    ("view-columns", columns),
    ("view-columns-dark", columns_dark),
    ("view-stack", stack),
    ("view-stack-dark", stack_dark),
    ("view-stack-plain", stack_plain),
    ("view-calendar", calendar),
    ("view-calendar-dark", calendar_dark),
    ("view-pick", pick),
    ("view-pick-dark", pick_dark),
    ("view-pick-save", pick_save),
];

/// Prints what a day in a terminal looks like, then waits as a shell does.
const PRINTED: &str = r#"
g='\033[32m' b='\033[1;34m' r='\033[31m' y='\033[33m' m='\033[35m' c='\033[36m' n='\033[0m' d='\033[2m'
p="${b}~/Documents${n} ${g}main${n} \$"
printf "$p ls -l\n"
printf "drwxr-xr-x 2 ada ada  4096 Mar  4 ${b}Letters${n}\n"
printf "%s\n" "-rw-r--r-- 1 ada ada 18211 Mar  3 Budget 2026.csv" "-rw-r--r-- 1 ada ada   942 Mar  1 Notes.md"
printf "$p git status --short\n"
printf " ${r}M${n} Notes.md\n${g}A${n}  Letters/To the bank.txt\n${r}??${n} drafts/\n"
printf "$p cargo test\n"
printf "${g}\033[1m   Compiling${n} notes v0.1.0\n"
printf "${y}\033[1mwarning${n}\033[1m: unused variable: \`title\`${n}\n"
printf "  ${b}-->${n} src/main.rs:42:9\n"
printf "   ${b}|${n}\n${b}42${n} ${b}|${n}     let title = \"漢字 and é\";\n   ${b}|${n}         ${y}^^^^^${n} help: use \`_title\`\n"
printf "┌────────────┬──────┐\n│ ${m}passed${n}     │   12 │\n│ ${c}\033[3mignored${n}    │    1 │\n└────────────┴──────┘ \033[7m done ${n} ${d}in 0.4 s${n}\n"
printf "$p "
exec cat
"#;

/// Prompts as themes for shells print them, with every shape that leads from one ground to the next.
const PROMPTS: &str = "\
n='\\033[0m' k='\\033[30m'
printf \"\\033[34m\u{e0b6}\\033[44m${k}~/Documents \\033[34;42m\u{e0b0}${k} \u{e0a0} main \\033[32;43m\u{e0b0}${k} \u{f07b} 3 \\033[0;33m\u{e0b4}${n}\\n\"
printf \"\\033[34m\u{e0b6}\\033[44m${k}~/Documents\\033[0;34m\u{e0b4}${n} \\033[35m\u{e0b2}\\033[45m${k} 12:04 \\033[0;35m\u{e0b0}${n}\\n\"
printf \"\\033[36m\u{e0ba}\\033[46m${k} one \\033[0;36m\u{e0bc}${n} \\033[36m\u{e0be}\\033[46m${k} two \\033[0;36m\u{e0b8}${n}\\n\"
printf \"a \u{e0b1} b \u{e0b3} c \u{e0b5} d \u{e0b7} e \u{e0b9} f \u{e0bb} g\\n\"
printf \"0123456789012345678901234567890123456789\\n\u{276f} \"
exec cat
";

fn show(app: &mut App, keys: bool, find: Option<&str>) {
    app.terminal_shows(keys, find);
}

fn made_up(app: &mut App) {
    go(app, "Documents");
    app.terminal_runs(Program::new("/bin/sh").args(["-c", PRINTED]));
    app.terminal.height = 330.0;
}

pub(super) fn terminal(app: &mut App) {
    made_up(app);
    show(app, true, None);
}

pub(super) fn terminal_dark(app: &mut App) {
    app.desktop_is(true);
    terminal(app);
}

pub(super) fn terminal_prompt(app: &mut App) {
    app.desktop_is(true);
    go(app, "Documents");
    app.terminal_runs(Program::new("/bin/bash").args(["-c", PROMPTS]));
    app.terminal.height = 260.0;
    show(app, true, None);
}

pub(super) fn terminal_tabs(app: &mut App) {
    made_up(app);
    show(app, false, None);
    show(app, false, None);
    show(app, false, None);
}

pub(super) fn terminal_find(app: &mut App) {
    made_up(app);
    show(app, false, None);
    show(app, false, Some("title"));
}

fn picks(app: &mut App, pick: Pick) {
    app.picks(pick);
    app.settle();
}

/// What a mail program asks for.
pub(super) fn pick(app: &mut App) {
    go(app, "Pictures");
    let filter = |name: &str, glob: &str| Filter {
        name: name.into(),
        rules: vec![Rule::Glob(glob.into())],
    };
    let question = |id: &str, label: &str, options: &[(&str, &str)]| Choice {
        id: id.into(),
        label: label.into(),
        options: options
            .iter()
            .map(|(id, words)| ((*id).into(), (*words).into()))
            .collect(),
        chosen: String::new(),
    };
    let sizes = [("full", "Full size"), ("small", "Small")];
    picks(
        app,
        Pick {
            title: "Attach Pictures".into(),
            accept_label: "Attach".into(),
            multiple: true,
            filters: vec![filter("Pictures", "*"), filter("Everything", "*")],
            choices: vec![
                question("place", "Without place", &[]),
                question("size", "Size", &sizes),
            ],
            ..Pick::default()
        },
    );
    app.tab_mut().step(Step::First, Reach::default());
}

pub(super) fn pick_dark(app: &mut App) {
    app.desktop_is(true);
    pick(app);
}

/// What an editor asks for.
pub(super) fn pick_save(app: &mut App) {
    go(app, "Documents");
    picks(
        app,
        Pick {
            mode: Mode::Save,
            current_name: "Letter to the bank.txt".into(),
            ..Pick::default()
        },
    );
}

/// A folder two below the home folder as columns, with a folder ahead.
fn columns(app: &mut App) {
    go(app, "Projects");
    app.tab_mut().settings.column_view = true;
    app.tab_mut().refresh();
    app.settle();
    app.tab_mut().step(Step::First, Reach::default());
    let id = app.panels.active();
    app.choice_moved(id);
    app.settle();
}

fn columns_dark(app: &mut App) {
    app.desktop_is(true);
    columns(app);
}

/// Pictures one at a time.
fn stack(app: &mut App) {
    stack_of(app, "Pictures");
}

/// The same of things that have none.
fn stack_plain(app: &mut App) {
    stack_of(app, "Documents");
}

fn stack_of(app: &mut App, folder: &str) {
    go(app, folder);
    app.tab_mut().settings.stack_view = true;
    app.tab_mut().refresh();
    app.settle();
    app.tab_mut().step(Step::First, Reach::default());
    app.tab_mut().step(Step::By(3), Reach::default());
    // Its pictures are there from the first frame on.
    let id = app.panels.active();
    if let Some(panel) = app.panels.get_mut(id) {
        panel.room = [952.0, 640.0];
    }
    app.stack_seen(id);
    app.settle();
}

fn stack_dark(app: &mut App) {
    app.desktop_is(true);
    stack(app);
}

/// The pictures of the home folder by day.
fn calendar(app: &mut App) {
    go(app, "Pictures");
    app.calendar_of_weeks();
    app.calendar_ready(true);
    app.settle();
}

fn calendar_dark(app: &mut App) {
    app.desktop_is(true);
    calendar(app);
}
