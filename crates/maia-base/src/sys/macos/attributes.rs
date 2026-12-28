//! What a disk keeps of a file besides its bytes, name, dates and rights: extended attributes, with
//! what the Finder knows and the person's tags among them, and access lists.

use std::ffi::{c_int, c_void};
use std::os::fd::{AsRawFd, BorrowedFd};
use std::ptr::null_mut;

use rustix::fs::{Access, access, getpath};
use rustix::io::Errno;

use crate::files::Attributes;

/// Copies them. The system labels nothing for the folder it is in, so a copy gets them all.
pub(crate) fn copy(from: BorrowedFd<'_>, to: BorrowedFd<'_>, which: Attributes) {
    let what = match which {
        Attributes::All | Attributes::OfACopy => libc::COPYFILE_XATTR | libc::COPYFILE_ACL,
        Attributes::Tags => libc::COPYFILE_XATTR,
    };
    // SAFETY: both are open through the call, which takes no state when that is null.
    unsafe { libc::fcopyfile(from.as_raw_fd(), to.as_raw_fd(), null_mut(), what) };
    if what & libc::COPYFILE_ACL != 0 {
        let_go(to);
    }
}

/// What `sys/acl.h` has.
const EXTENDED: c_int = 0x100;
const FIRST: c_int = 0;
const NEXT: c_int = -1;
const DENY: c_int = 2;
const DELETE: u64 = 1 << 4;
/// What `sys/unistd.h` has, for [`access`].
const DELETE_OK: c_int = 1 << 12;

unsafe extern "C" {
    fn acl_get_fd_np(file: c_int, kind: c_int) -> *mut c_void;
    fn acl_set_fd_np(file: c_int, list: *mut c_void, kind: c_int) -> c_int;
    fn acl_get_entry(list: *mut c_void, which: c_int, entry: *mut *mut c_void) -> c_int;
    fn acl_get_tag_type(entry: *mut c_void, tag: *mut c_int) -> c_int;
    fn acl_get_permset_mask_np(entry: *mut c_void, mask: *mut u64) -> c_int;
    fn acl_set_permset_mask_np(entry: *mut c_void, mask: u64) -> c_int;
    fn acl_free(list: *mut c_void) -> c_int;
}

/// Takes the ban on deleting it from the access list of a copy, where that keeps us from it.
///
/// The system has "everyone deny delete" on Documents, Pictures and the like, which keeps them in
/// their place. Their copy is only a folder: with the ban it could not get its name, nor be taken
/// away again, by us or by the person. A ban that is only for others stays, as somebody put it on.
fn let_go(copy: BorrowedFd<'_>) {
    let file = copy.as_raw_fd();
    // SAFETY: the descriptor is open through the call, which takes nothing else but a number.
    let list = unsafe { acl_get_fd_np(file, EXTENDED) };
    if list.is_null() {
        // It has none.
        return;
    }
    let (mut which, mut changed) = (FIRST, false);
    loop {
        let (mut entry, mut tag, mut mask) = (null_mut(), 0, 0);
        // SAFETY: the list lives until it is freed below, and an entry as long as its list. Each
        // call writes one value to where it points, and says so by returning 0.
        unsafe {
            if acl_get_entry(list, which, &raw mut entry) != 0 {
                break;
            }
            which = NEXT;
            if acl_get_tag_type(entry, &raw mut tag) == 0
                && tag == DENY
                && acl_get_permset_mask_np(entry, &raw mut mask) == 0
                && mask & DELETE != 0
            {
                changed |= acl_set_permset_mask_np(entry, mask & !DELETE) == 0;
            }
        }
    }
    // SAFETY: as above, and the list is not used after it was freed.
    unsafe {
        if changed && is_stuck(copy) {
            acl_set_fd_np(file, list, EXTENDED);
        }
        acl_free(list);
    }
}

/// Whether we may neither delete nor rename it.
fn is_stuck(file: BorrowedFd<'_>) -> bool {
    let may_go = getpath(file).and_then(|path| access(path, Access::from_bits_retain(DELETE_OK)));
    may_go == Err(Errno::ACCESS)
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
        answer.text()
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

    #[test]
    fn a_ban_on_deleting_stays_when_it_is_for_others() {
        let folder = std::env::temp_dir().join(format!("maia-others-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (from, to) = (folder.join("from"), folder.join("to"));
        let source = File::create(&from).unwrap();
        for (who, stays) in [("nobody", true), ("everyone", false)] {
            ask("chmod", &["+a", &format!("{who} deny delete")], &from);
            for which in [Attributes::All, Attributes::OfACopy] {
                let target = File::create(&to).unwrap();
                copy(source.as_fd(), target.as_fd(), which);
                let list = ask("ls", &["-le"], &to);
                assert_eq!(list.contains("deny delete"), stays, "{which:?} {list}");
                fs::remove_file(&to).unwrap();
            }
            ask("chmod", &["-N"], &from);
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_copy_of_what_must_stay_in_its_place_can_go() {
        let folder = std::env::temp_dir().join(format!("maia-stays-{}", std::process::id()));
        let (from, to) = (folder.join("from"), folder.join("to"));
        fs::create_dir_all(&from).unwrap();
        fs::create_dir(&to).unwrap();
        ask("chmod", &["+a", "everyone deny delete,writeextattr"], &from);
        ask("chmod", &["+a", "everyone allow list"], &from);
        assert!(fs::rename(&from, folder.join("moved")).is_err());
        let open = |path: &Path| File::open(path).unwrap();
        copy(open(&from).as_fd(), open(&to).as_fd(), Attributes::OfACopy);
        let list = ask("ls", &["-lde"], &to);
        assert!(list.contains("everyone deny writeextattr"), "{list}");
        assert!(list.contains("everyone allow list"), "{list}");
        fs::rename(&to, folder.join("moved")).unwrap();
        ask("chmod", &["-N"], &from);
        fs::remove_dir_all(folder).unwrap();
    }
}
