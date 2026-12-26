//! Starts the program that the list beside it names, or gives the script there to `sh`. Both have
//! its own name.

use std::path::PathBuf;
use std::process::{Command, exit};
use std::{env, fs};

fn main() {
    let itself = env::current_exe().unwrap();
    if let Ok(lent) = fs::read_to_string(itself.with_extension("lent")) {
        let mut lines = lent.lines();
        let mut program = Command::new(lines.next().unwrap());
        program.args(env::args_os().skip(1));
        program.envs(lines.filter_map(|line| line.split_once('=')));
        end_as(&mut program);
    }
    let script = itself.with_extension("sh");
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
    end_as(
        Command::new(home.join("sh.exe"))
            .arg(script)
            .env("STAND_IN", given)
            .env("PATH", all)
            // What begins with `/` stays as it is on the way to other programs.
            .env("MSYS_NO_PATHCONV", "1"),
    );
}

fn end_as(program: &mut Command) -> ! {
    exit(program.status().unwrap().code().unwrap_or(1));
}
