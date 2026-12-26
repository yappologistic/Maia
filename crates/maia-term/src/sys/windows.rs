//! None of these shells tells the system which folder it is in or when it waits for a command. So
//! each is asked to say both with its prompt, in the way that terminals agreed on. It says it last:
//! whoever hears that the shell waits finds the prompt on the screen.

use std::env;
use std::path::{Path, PathBuf};

use maia_base::tool::Tools;

use crate::Program;

/// Has PowerShell say it. The prompt of the person comes before it as it was, and sees how the last
/// command ended.
const PROMPT: &str = r#"
$global:maiaPrompt = $function:prompt
function global:prompt {
  $was = & $global:maiaPrompt
  $here = $executionContext.SessionState.Path.CurrentFileSystemLocation.ProviderPath
  $e = [char]27
  "$was$e]9;9;$here$e\$e]133;A;aid=maia$e\"
}"#;

/// The shell for the person: the PowerShell that is installed apart, else the one that every
/// Windows has.
pub(crate) fn shell() -> Program {
    let path = newer_powershell().or_else(|| Tools::system().find("powershell"));
    path.map_or_else(cmd, powershell)
}

pub(crate) fn powershell(path: PathBuf) -> Program {
    Program::new(path).args(["-NoLogo", "-NoExit", "-Command", PROMPT.trim()])
}

fn newer_powershell() -> Option<PathBuf> {
    let on_path = || Tools::system().find("pwsh");
    let folder = env::var_os("ProgramFiles")?;
    let usual = Path::new(&folder).join(r"PowerShell\7\pwsh.exe");
    on_path().or_else(|| usual.is_file().then_some(usual))
}

pub(crate) fn cmd() -> Program {
    let root = env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let prompt = env::var("PROMPT").unwrap_or_else(|_| "$P$G".to_owned());
    let prompt = format!(r"{prompt}$e]9;9;$P$e\$e]133;A;aid=maia$e\");
    Program::new(Path::new(&root).join(r"System32\cmd.exe")).env("PROMPT", prompt)
}
