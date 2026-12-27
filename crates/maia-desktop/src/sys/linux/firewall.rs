//! Whether a firewall of this computer turns phones away. It is only asked: letting them in is
//! for the person to decide.

use std::path::Path;
use std::time::Duration;

use maia_base::files::read_start;
use maia_base::tool::Tools;

/// The command that lets phones in when the firewall is known to turn them away from `port`.
/// `None` when it does not, or cannot be asked.
pub(crate) fn in_the_way(tools: &Tools, port: u16) -> Option<String> {
    told_by(tools, Path::new("/etc"), port)
}

fn told_by(tools: &Tools, etc: &Path, port: u16) -> Option<String> {
    let read = |name| {
        let bytes = read_start(&etc.join(name), 4 << 20).unwrap_or_default();
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let is_set = |line: &str| line.trim() == "ENABLED=yes";
    if read("ufw/ufw.conf").lines().any(is_set) {
        let policy = read("default/ufw");
        let mut policy = policy.lines().map(str::trim);
        let policy = policy.find_map(|line| line.strip_prefix("DEFAULT_INPUT_POLICY="));
        let drops = policy.is_none_or(|policy| policy.trim_matches('"') != "ACCEPT");
        let blocked = drops && !ufw_allows(&read("ufw/user.rules"), port);
        return blocked.then(|| format!("sudo ufw allow {port}/tcp"));
    }
    let ask = |question: &str| {
        let tool = tools.tool("firewall-cmd").ok()?.arg(question);
        // Its service may hang, and then it cannot be asked.
        let answer = tool.timeout(Duration::from_secs(2)).run().ok()?;
        answer.status.code()
    };
    if ask("--state") == Some(0) && ask(&format!("--query-port={port}/tcp")) == Some(1) {
        let add = format!("sudo firewall-cmd --permanent --add-port={port}/tcp");
        return Some(format!("{add} && sudo firewall-cmd --reload"));
    }
    None
}

/// Whether one of ufw's rules lets TCP in to `port`: by its number, in a list or a range, or
/// because the rule is for every port.
fn ufw_allows(rules: &str, port: u16) -> bool {
    let holds = |ports: &str| {
        ports.split(',').any(|part| {
            let (from, to) = part.split_once(':').unwrap_or((part, part));
            let (from, to) = (from.parse::<u16>(), to.parse::<u16>());
            matches!((from, to), (Ok(from), Ok(to)) if (from..=to).contains(&port))
        })
    };
    rules.lines().any(|line| {
        let mut words = line.split_whitespace();
        if words.next() != Some("-A") || words.next() != Some("ufw-user-input") {
            return false;
        }
        let words: Vec<&str> = words.collect();
        let after = |option: &str| {
            let at = words.iter().position(|word| *word == option)?;
            words.get(at + 1).copied()
        };
        let ports = after("--dport").or_else(|| after("--dports"));
        after("-j") == Some("ACCEPT")
            && after("-p").is_none_or(|protocol| matches!(protocol, "tcp" | "all"))
            && ports.is_none_or(holds)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{folder, put, stand_in};

    #[test]
    fn rules_of_ufw_are_understood() {
        let udp = "-A ufw-user-input -p tcp --dport 22 -j ACCEPT\n\
                   -A ufw-user-input -p udp --dport 47250 -j ACCEPT\n";
        assert!(!ufw_allows(udp, 47250) && ufw_allows(udp, 22));
        for (rule, allows) in [
            ("-A ufw-user-input -p tcp --dport 47250 -j ACCEPT", true),
            ("-A ufw-user-input -p tcp --dport 47250 -j DROP", false),
            (
                "-A ufw-user-input -p tcp -m multiport --dports 80,47000:48000 -j ACCEPT",
                true,
            ),
            (
                "-A ufw-user-input -p tcp -m multiport --dports 80,47000:47249 -j ACCEPT",
                false,
            ),
            ("-A ufw-user-input -s 192.168.1.0/24 -j ACCEPT", true),
            ("-A ufw-user-output -p tcp --dport 47250 -j ACCEPT", false),
        ] {
            assert_eq!(ufw_allows(rule, 47250), allows, "{rule}");
        }
    }

    #[test]
    fn the_command_is_for_the_firewall_that_runs() {
        let at = folder("firewall");
        let tools = Tools::stand_ins(&at);
        let asked = || told_by(&tools, &at, 47250);
        assert_eq!(asked(), None, "there is none");
        stand_in(&at, "firewall-cmd", "[ \"$1\" = --state ]");
        assert!(asked().unwrap().contains("--add-port=47250/tcp && "));
        stand_in(&at, "firewall-cmd", "exit 0");
        assert_eq!(asked(), None, "it lets them in");
        stand_in(&at, "firewall-cmd", "exit 252");
        assert_eq!(asked(), None, "it does not run");
        put(&at.join("ufw/ufw.conf"), "# x\nENABLED=yes\n");
        assert_eq!(asked().as_deref(), Some("sudo ufw allow 47250/tcp"));
        put(
            &at.join("ufw/user.rules"),
            "-A ufw-user-input -p tcp --dport 47250 -j ACCEPT\n",
        );
        assert_eq!(asked(), None);
        put(&at.join("ufw/user.rules"), "");
        put(&at.join("default/ufw"), "DEFAULT_INPUT_POLICY=\"ACCEPT\"\n");
        assert_eq!(asked(), None);
    }
}
