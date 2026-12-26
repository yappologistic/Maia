//! Checksums by the programs that every system has for them.

use std::fs::File;
use std::io;
use std::time::Duration;

use maia_base::tool::Tools;
use maia_base::work::Cancel;

use super::super::system::checksum::program;
use crate::checksum::Kind;

const LONGEST: Duration = Duration::from_hours(24);

/// The digits for what is in `file`, as a program prints them.
pub(crate) fn digits(file: File, kind: Kind, tools: &Tools, cancel: &Cancel) -> io::Result<String> {
    let (name, args) = program(kind);
    let tool = tools.tool(name)?.args(args).input_file(file);
    let tool = tool.timeout(LONGEST).cancel(cancel).most_output(4 << 10);
    let answer = tool.run()?.or_complaint()?;
    let answer = String::from_utf8_lossy(&answer);
    let digits = answer.split_whitespace().next().unwrap_or_default();
    Ok(digits.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Fixture;

    #[test]
    fn a_program_that_is_not_there_is_named() {
        let f = Fixture::new("no-checksum");
        let file = File::open(f.write("a", "a")).unwrap();
        let none = Tools::stand_ins(f.root());
        let error = digits(file, Kind::Md5, &none, &Cancel::new()).unwrap_err();
        assert!(error.to_string().contains(program(Kind::Md5).0));
    }
}
