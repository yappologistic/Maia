//! What programs have open, as `lsof` tells it. The system has it, and lets everybody see their
//! own programs with it.

use maia_base::tool::Tools;
use maia_base::work::Cancel;

/// Something a program has open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Open {
    /// The number of the program.
    pub(super) pid: u32,
    /// What it is to it: `cwd` for the folder it works in, `txt` for a program or a library, a
    /// number for a file it opened.
    pub(super) place: String,
    /// `REG`, `DIR`, `IPv4`.
    pub(super) kind: String,
    /// `TCP` or `UDP`.
    pub(super) protocol: String,
    /// Whether it is a socket that listens.
    pub(super) listens: bool,
    /// Its path, or its address.
    pub(super) name: Vec<u8>,
}

/// What it lists when it is asked with `args`, in its order.
pub(super) fn list(args: &[&str], cancel: &Cancel) -> Vec<Open> {
    let Ok(tool) = Tools::system().tool("lsof") else {
        return Vec::new();
    };
    // No question to a disk or a server that may not answer, numbers as numbers, and one field a
    // line. It says that it failed whenever something was left out.
    let tool = tool.args(["-b", "-w", "-n", "-P", "-F", "pftPTn"]);
    let answer = tool.args(args).cancel(cancel).run();
    answer.map_or_else(|_| Vec::new(), |answer| read(&answer.out))
}

/// Each line is a letter for what it tells and the rest. `p` begins a program, `f` a file of it.
fn read(text: &[u8]) -> Vec<Open> {
    let mut pid = 0;
    let mut all: Vec<Open> = Vec::new();
    for line in text.split(|&byte| byte == b'\n') {
        let Some((letter, rest)) = line.split_first() else {
            continue;
        };
        let said = || String::from_utf8_lossy(rest).into_owned();
        match letter {
            b'p' => pid = said().parse().unwrap_or(0),
            b'f' => all.push(Open {
                pid,
                place: said(),
                ..Open::default()
            }),
            _ => {
                let Some(open) = all.last_mut() else { continue };
                match letter {
                    b't' => open.kind = said(),
                    b'P' => open.protocol = said(),
                    b'T' => open.listens |= rest == b"ST=LISTEN",
                    b'n' => open.name = plain(rest),
                    _ => {}
                }
            }
        }
    }
    all
}

/// A name as it is, which is told with `\n`, `\t`, `\r` and `\xc3` for what may not be printed.
fn plain(told: &[u8]) -> Vec<u8> {
    let mut name = Vec::with_capacity(told.len());
    let mut rest = told;
    while let Some((&byte, after)) = rest.split_first() {
        let (letter, used) = match (byte, after) {
            (b'\\', [b'x', high, low, ..]) => match (digit(*high), digit(*low)) {
                (Some(high), Some(low)) => (high << 4 | low, 3),
                _ => (byte, 0),
            },
            (b'\\', [b'\\', ..]) => (b'\\', 1),
            (b'\\', [b'n', ..]) => (b'\n', 1),
            (b'\\', [b't', ..]) => (b'\t', 1),
            (b'\\', [b'r', ..]) => (b'\r', 1),
            _ => (byte, 0),
        };
        name.push(letter);
        rest = after.get(used..).unwrap_or_default();
    }
    name
}

fn digit(letter: u8) -> Option<u8> {
    let digit = char::from(letter).to_digit(16)?;
    u8::try_from(digit).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_read_as_it_is_printed() {
        let text = b"p41\nfcwd\ntDIR\nn/Users/ada/caf\\xc3\\xa9\nf7\ntIPv4\nPTCP\nTST=LISTEN\n\
                     TQR=0\nn*:8080\np42\nf3\ntREG\nn/a\\\\b\\nc\n";
        let all = read(text);
        let of = |at: usize| (all[at].pid, &*all[at].place, &*all[at].kind);
        assert_eq!(all.len(), 3);
        assert_eq!(of(0), (41, "cwd", "DIR"));
        assert_eq!(all[0].name, "/Users/ada/caf\u{e9}".as_bytes());
        assert_eq!(of(1), (41, "7", "IPv4"));
        assert!(all[1].listens && !all[2].listens && all[1].protocol == "TCP");
        assert_eq!((of(2), &*all[2].name), ((42, "3", "REG"), &b"/a\\b\nc"[..]));
        assert_eq!(read(b"nnobody has this\n\nx\n"), []);
    }
}
