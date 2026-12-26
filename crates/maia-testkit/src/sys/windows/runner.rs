//! Gives the script that lies beside it, under the same name, to `sh`.

use std::env;
use std::path::PathBuf;
use std::process::{Command, exit};

fn main() {
    let script = env::current_exe().unwrap().with_extension("sh");
    // Unix programs take a name with `/` in it, and no `\\?\` before it.
    let script = script
        .to_str()
        .unwrap()
        .trim_start_matches(r"\\?\")
        .replace('\\', "/");
    let path = env::var_os("PATH").unwrap_or_default();
    let git = PathBuf::from(r"C:\Program Files\Git\usr\bin");
    let folders: Vec<PathBuf> = env::split_paths(&path).chain([git]).collect();
    let home = folders
        .iter()
        .find(|folder| folder.join("sh.exe").is_file());
    let home = home.expect("the shell of Git");
    // What the script calls is found before the programs of the system that share the name.
    let all = env::join_paths([home].into_iter().chain(&folders)).unwrap();
    let quoted = env::args()
        .skip(1)
        .map(|word| format!(" '{}'", word.replace('\'', r"'\''")));
    let given = format!("set --{}", quoted.collect::<String>());
    let status = Command::new(home.join("sh.exe"))
        .arg(script)
        .env("STAND_IN", given)
        .env("PATH", all)
        // What begins with `/` stays as it is on the way to other programs.
        .env("MSYS_NO_PATHCONV", "1")
        .status();
    exit(status.unwrap().code().unwrap_or(1));
}
