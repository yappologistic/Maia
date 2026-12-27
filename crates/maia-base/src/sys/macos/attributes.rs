//! What a disk keeps of a file besides its bytes, name, dates and rights: extended attributes, with
//! what the Finder knows and the person's tags among them, and access lists.

use std::os::fd::{AsRawFd, BorrowedFd};

use crate::files::Attributes;

/// Copies them. The system labels nothing for the folder it is in, so a copy gets them all.
pub(crate) fn copy(from: BorrowedFd<'_>, to: BorrowedFd<'_>, which: Attributes) {
    let what = match which {
        Attributes::All | Attributes::OfACopy => libc::COPYFILE_XATTR | libc::COPYFILE_ACL,
        Attributes::Tags => libc::COPYFILE_XATTR,
    };
    // SAFETY: both are open through the call, which takes no state when that is null.
    unsafe { libc::fcopyfile(from.as_raw_fd(), to.as_raw_fd(), std::ptr::null_mut(), what) };
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::os::fd::AsFd;
    use std::path::Path;

    use super::*;
    use crate::tool::Tools;

    /// What `ls` and `chmod` answer.
    fn ask(tool: &str, words: &[&str], file: &Path) -> String {
        let tool = Tools::system().tool(tool).unwrap();
        let answer = tool.args(words).args([file]).run().unwrap();
        assert!(answer.ok(), "{}", answer.complaint);
        answer.text().into_owned()
    }

    #[test]
    fn an_access_list_goes_along_unless_the_owner_is_another() {
        let folder = std::env::temp_dir().join(format!("maia-attributes-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (from, to) = (folder.join("from"), folder.join("to"));
        let source = File::create(&from).unwrap();
        ask("chmod", &["+a", "everyone allow read"], &from);
        for (which, wanted) in [
            (Attributes::All, true),
            (Attributes::OfACopy, true),
            (Attributes::Tags, false),
        ] {
            let target = File::create(&to).unwrap();
            copy(source.as_fd(), target.as_fd(), which);
            let list = ask("ls", &["-le"], &to);
            assert_eq!(list.contains("everyone allow read"), wanted, "{list}");
            fs::remove_file(&to).unwrap();
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
