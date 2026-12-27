//! Reading from the network, with curl: it is on nearly every system, knows the system's
//! certificates and proxies, and keeps a TLS library out of Maia.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use maia_base::say;
use maia_base::tool::Tools;

/// Gets an address, into a file or back as bytes.
pub(crate) type Fetch = dyn Fn(&str, Option<&Path>) -> Result<Vec<u8>, String> + Send + Sync;

/// The one that uses curl.
pub(crate) fn with(tools: &Tools) -> Arc<Fetch> {
    let tools = tools.clone();
    Arc::new(move |address, to| get(&tools, address, to))
}

/// A build is a few megabytes and a package not much more; anything near this is neither.
pub(crate) const LARGEST: u64 = 64 << 20;
/// The longest a download takes. One that stalls ends sooner.
const LONGEST: Duration = Duration::from_mins(15);

/// What curl is given for one request. `-q` comes first: no `~/.curlrc` with other settings or
/// credentials is read.
pub(crate) fn arguments(address: &str, to: Option<&Path>) -> Vec<std::ffi::OsString> {
    let options = "-q --silent --show-error --fail --globoff --location --max-redirs 5 \
                   --proto =https --proto-redir =https --connect-timeout 10 \
                   --speed-limit 500 --speed-time 30 --user-agent Maia";
    let mut arguments: Vec<_> = options.split_whitespace().map(Into::into).collect();
    let mut add = |option: &str, value: std::ffi::OsString| {
        arguments.extend([option.into(), value]);
    };
    add("--max-time", LONGEST.as_secs().to_string().into());
    add("--max-filesize", LARGEST.to_string().into());
    if address.starts_with("https://api.github.com/") {
        add("--header", "Accept: application/vnd.github+json".into());
    }
    if let Some(path) = to {
        add("--output", path.into());
    }
    add("--url", address.into());
    arguments
}

/// Gets what is at `address`, into the file `to` or back as bytes.
fn get(tools: &Tools, address: &str, to: Option<&Path>) -> Result<Vec<u8>, String> {
    if !address.starts_with("https://") {
        return Err("This is no secure address".into());
    }
    let tool = tools.tool("curl");
    let tool = tool.map_err(|_| "Checking for updates needs curl".to_owned())?;
    let answer = tool
        .args(arguments(address, to))
        .timeout(LONGEST + Duration::from_secs(10))
        // A list of files; the files themselves go to the disk.
        .most_output(8 << 20)
        .run();
    let answer = answer.and_then(maia_base::tool::Answer::or_complaint);
    answer.map_err(|error| format!("Couldn't reach GitHub: {}", say::error(&error)))
}
