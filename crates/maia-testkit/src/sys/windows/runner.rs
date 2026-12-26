//! Gives the script that lies beside it, under the same name, to `sh`.

use std::env;
use std::path::PathBuf;
use std::process::{Command, exit};

fn main() {
    let script = env::current_exe().unwrap().with_extension("sh");
    // Unix programs take a name with `/` in it, and no `\\?\` before it.
    let script = script.to_str().unwrap().trim_start_matches(r"\\?\").replace('\\', "/");
    let path = env::var_os("PATH").unwrap_or_default();
    let git = PathBuf::from(r"C:\Program Files\Git\usr\bin");
    let folders: Vec<PathBuf> = env::split_paths(&path).chain([git]).collect();
    let home = folders.iter().find(|folder| folder.join("sh.exe").is_file());
    let home = home.expect("the shell of Git");
    // What the script calls is found before the programs of the system that share the name.
    let all = env::join_paths([home].into_iter().chain(&folders)).unwrap();
    let status = Command::new(home.join("sh.exe"))
        .arg(script)
        .args(env::args_os().skip(1))
        .env("PATH", all)
        // Its arguments are names, not patterns.
        .env("MSYS", "noglob")
        .status();
    exit(status.unwrap().code().unwrap_or(1));
}
