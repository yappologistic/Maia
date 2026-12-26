use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use maia_base::folder::{self, Folder, Kind, Names};

use crate::listing::About;

/// What the file at `index` of the `names` of `folder` says about itself, which the system told
/// along with the names; a link says what its target does, or what it does itself when that is
/// missing.
pub(crate) fn about(folder: &Folder, names: &Names, index: usize) -> io::Result<About> {
    let own = names.look(folder, index)?;
    let link = own.kind == Kind::Link;
    let about = if link {
        folder.target(names.os(index)).unwrap_or(own)
    } else {
        own
    };
    Ok(About {
        mode: mode(&about, names.os(index).as_ref()),
        link,
        hidden: own.is_hidden,
        // A folder with a sign of its own is marked as the system's too, and is no secret.
        system: own.is_hidden && own.is_system,
        owner: u32::MAX,
        size: about.size,
        modified: Some(time(about.modified)),
        created: about.created.map(time),
        accessed: Some(time(about.accessed)),
    })
}

/// Its type as lists write it, and whether the system runs it, which goes by its name.
fn mode(about: &folder::About, name: &Path) -> u32 {
    const PROGRAMS: [&str; 4] = ["exe", "com", "bat", "cmd"];
    match about.kind {
        Kind::Folder => 0o040_755,
        Kind::Link => 0o120_777,
        Kind::Special => 0o140_644,
        Kind::File | Kind::Unknown => {
            let kind = name.extension().unwrap_or_default();
            let is_program = PROGRAMS.iter().any(|one| kind.eq_ignore_ascii_case(one));
            if is_program { 0o100_755 } else { 0o100_644 }
        }
    }
}

fn time(at: SystemTime) -> i64 {
    match at.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_nanos()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_nanos()).map_or(i64::MIN + 1, |ago| -ago),
    }
}
