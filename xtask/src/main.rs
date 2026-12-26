//! `cargo xtask`: checks and tools of this repository that Cargo has no command for.
//!
//! It has no dependencies and never uses the network, so it can be read whole and trusted to
//! judge a change from someone unknown.

mod tidy;

use std::path::Path;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or(Path::new("."));
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("tidy") => tidy(root),
        Some("check") => check(root),
        _ => {
            say("cargo xtask tidy    the rules of the repository");
            say("cargo xtask check   everything that has to pass before a change goes in");
            ExitCode::FAILURE
        }
    }
}

#[expect(clippy::print_stdout, reason = "a tool of the command line")]
fn say(words: &str) {
    println!("{words}");
}

fn tidy(root: &Path) -> ExitCode {
    match tidy::check(root) {
        Ok(problems) if problems.is_empty() => {
            say("tidy: nothing found");
            ExitCode::SUCCESS
        }
        Ok(problems) => {
            for problem in &problems {
                say(problem);
            }
            say(&format!("tidy: {} found", problems.len()));
            ExitCode::FAILURE
        }
        Err(error) => {
            say(&format!("tidy: {error}"));
            ExitCode::FAILURE
        }
    }
}

/// Format, lints, tests and tidy, one after the other; stops at the first that fails.
fn check(root: &Path) -> ExitCode {
    const STEPS: [&[&str]; 6] = [
        &["fmt", "--all", "--check"],
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--all-features",
            "--",
            "-D",
            "warnings",
        ],
        // As it is released, without what only tests and pictures use.
        &["clippy", "--workspace", "--", "-D", "warnings"],
        &["test", "--workspace"],
        &["test", "--workspace", "--doc"],
        &["xtask", "tidy"],
    ];
    for step in STEPS {
        say(&format!("cargo {}", step.join(" ")));
        #[expect(
            clippy::disallowed_methods,
            reason = "this is no part of Maia, and uses nothing of it"
        )]
        let ran = Command::new(env!("CARGO"))
            .args(step)
            .current_dir(root)
            .status();
        if !ran.is_ok_and(|status| status.success()) {
            say(&format!("failed: cargo {}", step.join(" ")));
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
