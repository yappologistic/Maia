//! Which package holds a program that Maia uses when it is there, and the command that
//! installs it on this computer.

use std::path::Path;

use maia_base::files::read_start;

/// A family of distributions with packages of the same names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "they say it themselves")]
pub enum Family {
    Arch,
    Debian,
    Fedora,
    Suse,
    Alpine,
    Void,
    Gentoo,
    Nix,
    /// One whose packages Maia does not know.
    Other,
}

/// The package on Arch, Debian, Fedora, openSUSE, Alpine, Void, Gentoo and NixOS. Empty where
/// there is none in the distribution's own packages, or it takes more than a package.
type Packages = [&'static str; 8];

const COREUTILS: Packages = [
    "coreutils",
    "coreutils",
    "coreutils",
    "coreutils",
    "coreutils",
    "coreutils",
    "sys-apps/coreutils",
    "coreutils",
];
const LIBARCHIVE: Packages = [
    "libarchive",
    "libarchive-tools",
    "bsdtar",
    "bsdtar",
    "libarchive-tools",
    "bsdtar",
    "app-arch/libarchive",
    "libarchive",
];
const FFMPEG: Packages = [
    "ffmpeg",
    "ffmpeg",
    "ffmpeg-free",
    "ffmpeg",
    "ffmpeg",
    "ffmpeg",
    "media-video/ffmpeg",
    "ffmpeg",
];
const POPPLER: Packages = [
    "poppler",
    "poppler-utils",
    "poppler-utils",
    "poppler-tools",
    "poppler-utils",
    "poppler-utils",
    "app-text/poppler",
    "poppler-utils",
];
const GLIB: Packages = [
    "glib2",
    "libglib2.0-bin",
    "glib2",
    "glib2-tools",
    "glib",
    "glib",
    "dev-libs/glib",
    "glib",
];
const CUPS: Packages = [
    "cups",
    "cups-client",
    "cups-client",
    "cups-client",
    "cups-client",
    "cups",
    "net-print/cups",
    "cups",
];

#[rustfmt::skip]
const PROGRAMS: [(&str, Packages); 41] = [
    ("7z", ["7zip", "7zip", "7zip", "7zip", "7zip", "7zip", "app-arch/7zip", "p7zip"]),
    ("android-file-transfer", ["android-file-transfer", "android-file-transfer", "", "", "", "", "", "android-file-transfer"]),
    ("b3sum", ["b3sum", "b3sum", "b3sum", "b3sum", "b3sum", "b3sum", "", "b3sum"]),
    ("bsdcat", LIBARCHIVE),
    ("bsdtar", LIBARCHIVE),
    ("cryptsetup", ["cryptsetup", "cryptsetup", "cryptsetup", "cryptsetup", "cryptsetup", "cryptsetup", "sys-fs/cryptsetup", "cryptsetup"]),
    ("curl", ["curl", "curl", "curl", "curl", "curl", "curl", "net-misc/curl", "curl"]),
    ("exiftool", ["perl-image-exiftool", "libimage-exiftool-perl", "perl-Image-ExifTool", "exiftool", "exiftool", "exiftool", "media-libs/exiftool", "exiftool"]),
    ("ffmpeg", FFMPEG),
    ("ffprobe", FFMPEG),
    ("fusermount3", ["fuse3", "fuse3", "fuse3", "fuse3", "fuse3", "fuse3", "sys-fs/fuse", ""]),
    ("gdbus", GLIB),
    ("gio", GLIB),
    ("go-mtpfs", ["", "go-mtpfs", "", "", "", "", "", "go-mtpfs"]),
    ("gphotofs", ["", "gphotofs", "", "", "", "", "", ""]),
    ("gvfs-fuse", ["gvfs", "gvfs-fuse", "gvfs-fuse", "gvfs-fuse", "gvfs-fuse", "gvfs", "", ""]),
    ("gvfs-gphoto2", ["gvfs-gphoto2", "gvfs-backends", "gvfs-gphoto2", "gvfs-backends", "gvfs-gphoto2", "gvfs-gphoto2", "", ""]),
    ("gvfs-mtp", ["gvfs-mtp", "gvfs-backends", "gvfs-mtp", "gvfs-backends", "gvfs-mtp", "gvfs-mtp", "", ""]),
    ("gvfs-smb", ["gvfs-smb", "gvfs-backends", "gvfs-smb", "gvfs-backend-samba", "gvfs-smb", "gvfs-smb", "", ""]),
    ("heif-dec", ["libheif", "libheif-examples", "libheif-tools", "", "libheif-tools", "", "media-libs/libheif", "libheif"]),
    ("ImageMagick", ["imagemagick", "imagemagick", "ImageMagick", "ImageMagick", "imagemagick", "ImageMagick", "media-gfx/imagemagick", "imagemagick"]),
    ("jmtpfs", ["", "jmtpfs", "jmtpfs", "", "", "jmtpfs", "sys-fs/jmtpfs", "jmtpfs"]),
    ("lp", CUPS),
    ("lpstat", CUPS),
    ("lsblk", ["util-linux", "util-linux", "util-linux", "util-linux", "lsblk", "util-linux", "sys-apps/util-linux", "util-linux"]),
    ("md5sum", COREUTILS),
    ("mkfs.exfat", ["exfatprogs", "exfatprogs", "exfatprogs", "exfatprogs", "exfatprogs", "exfatprogs", "sys-fs/exfatprogs", "exfatprogs"]),
    ("mkfs.vfat", ["dosfstools", "dosfstools", "dosfstools", "dosfstools", "dosfstools", "dosfstools", "sys-fs/dosfstools", "dosfstools"]),
    ("pdfinfo", POPPLER),
    ("pdftoppm", POPPLER),
    ("pkexec", ["polkit", "pkexec", "polkit", "polkit", "polkit", "polkit", "sys-auth/polkit", ""]),
    ("rclone", ["rclone", "rclone", "rclone", "rclone", "rclone", "rclone", "net-misc/rclone", "rclone"]),
    ("sha1sum", COREUTILS),
    ("sha256sum", COREUTILS),
    ("sha512sum", COREUTILS),
    ("simple-mtpfs", ["", "", "simple-mtpfs", "", "", "simple-mtpfs", "sys-fs/simple-mtpfs", "simple-mtpfs"]),
    ("sqlite3", ["sqlite", "sqlite3", "sqlite", "sqlite3", "sqlite", "sqlite", "dev-db/sqlite", "sqlite"]),
    ("sshfs", ["sshfs", "sshfs", "fuse-sshfs", "sshfs", "sshfs", "fuse-sshfs", "net-fs/sshfs", "sshfs"]),
    ("udisksctl", ["udisks2", "udisks2", "udisks2", "udisks2", "udisks2", "udisks2", "sys-fs/udisks", ""]),
    ("xdg-desktop-portal", ["xdg-desktop-portal", "xdg-desktop-portal", "xdg-desktop-portal", "xdg-desktop-portal", "xdg-desktop-portal", "xdg-desktop-portal", "sys-apps/xdg-desktop-portal", ""]),
    ("xdg-email", ["xdg-utils", "xdg-utils", "xdg-utils", "xdg-utils", "xdg-utils", "xdg-utils", "x11-misc/xdg-utils", "xdg-utils"]),
];

impl Family {
    /// The family of the system below `root`, which is `/`.
    pub fn of_system(root: &Path) -> Self {
        let about = ["etc/os-release", "usr/lib/os-release"];
        let about = about
            .iter()
            .find_map(|name| read_start(&root.join(name), 64 << 10));
        Self::named_in(&String::from_utf8_lossy(&about.unwrap_or_default()))
    }

    /// The one that an `os-release` file names: what the system is, else what it is like.
    fn named_in(os_release: &str) -> Self {
        let field = |key: &str| {
            let mut lines = os_release.lines();
            let value = lines.find_map(|line| line.strip_prefix(key)?.strip_prefix('='));
            value
                .unwrap_or_default()
                .trim()
                .trim_matches(['"', '\''])
                .to_ascii_lowercase()
        };
        let words = field("ID") + " " + &field("ID_LIKE");
        let family = words.split_whitespace().find_map(|word| {
            Some(match word {
                "arch" | "cachyos" | "manjaro" | "endeavouros" | "garuda" | "artix" => Self::Arch,
                "debian" | "ubuntu" | "linuxmint" | "pop" | "elementary" | "zorin" | "kali"
                | "raspbian" => Self::Debian,
                "fedora" | "rhel" | "centos" | "rocky" | "almalinux" | "nobara" => Self::Fedora,
                "suse" | "sles" => Self::Suse,
                word if word.starts_with("opensuse") => Self::Suse,
                "alpine" | "postmarketos" => Self::Alpine,
                "void" => Self::Void,
                "gentoo" | "funtoo" => Self::Gentoo,
                "nixos" => Self::Nix,
                _ => return None,
            })
        });
        family.unwrap_or(Self::Other)
    }

    /// The package with `program`, when it is known.
    pub fn package(self, program: &str) -> Option<&'static str> {
        let (_, packages) = PROGRAMS.iter().find(|(name, _)| *name == program)?;
        let package = packages.get(self as usize).copied()?;
        (!package.is_empty()).then_some(package)
    }

    /// The command that installs `program`, for the person to run.
    pub fn command(self, program: &str) -> Option<String> {
        let package = self.package(program)?;
        let with = match self {
            Self::Arch => "sudo pacman -S ",
            Self::Debian => "sudo apt install ",
            Self::Fedora => "sudo dnf install ",
            Self::Suse => "sudo zypper install ",
            Self::Alpine => "sudo apk add ",
            Self::Void => "sudo xbps-install -S ",
            Self::Gentoo => "sudo emerge --ask ",
            Self::Nix => "nix profile install nixpkgs#",
            Self::Other => return None,
        };
        Some(format!("{with}{package}"))
    }
}

/// The program that a message says is missing (“Sending folders needs bsdtar”), when it is one
/// whose package is known: the message can then offer the way to install it.
pub fn program_in(message: &str) -> Option<&'static str> {
    let after = |verb: &str| message.split_once(verb).map(|(_, rest)| rest);
    let rest = after(" needs ").or_else(|| after(" need ")).or_else(|| {
        let name = message.strip_suffix(" is not installed")?;
        name.rsplit(' ').next()
    })?;
    let word = rest.split_whitespace().next()?;
    let word = word.trim_end_matches(['.', ',', ';', ':', ')']);
    let mut names = PROGRAMS.iter().map(|(name, _)| *name);
    names.find(|name| name.eq_ignore_ascii_case(word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dbus::testing::{folder, put};

    #[test]
    fn the_family_is_told_from_the_system() {
        let of = Family::named_in;
        assert_eq!(
            of("NAME=\"CachyOS Linux\"\nID=cachyos\nID_LIKE=arch\n"),
            Family::Arch
        );
        assert_eq!(of("ID=\"ubuntu\"\nID_LIKE=debian\n"), Family::Debian);
        assert_eq!(of("ID=new\nID_LIKE=\"ubuntu debian\"\n"), Family::Debian);
        assert_eq!(
            of("ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n"),
            Family::Suse
        );
        assert_eq!(
            of("ID_LIKE=arch\nID=fedora\n"),
            Family::Fedora,
            "what it is comes first"
        );
        assert_eq!(of("ID=nixos\n"), Family::Nix);
        assert_eq!(of("VERSION_ID=arch\n"), Family::Other);
        let root = folder("needs");
        assert_eq!(Family::of_system(&root), Family::Other);
        put(&root.join("usr/lib/os-release"), "ID=alpine\n");
        assert_eq!(Family::of_system(&root), Family::Alpine);
        put(&root.join("etc/os-release"), "ID=void\n");
        assert_eq!(Family::of_system(&root), Family::Void);
    }

    #[test]
    fn a_missing_program_has_a_command() {
        let command = |family: Family, program| family.command(program).unwrap_or_default();
        assert_eq!(
            command(Family::Debian, "bsdtar"),
            "sudo apt install libarchive-tools"
        );
        assert_eq!(
            command(Family::Fedora, "ffmpeg"),
            "sudo dnf install ffmpeg-free"
        );
        assert_eq!(
            command(Family::Suse, "exiftool"),
            "sudo zypper install exiftool"
        );
        assert_eq!(command(Family::Arch, "gvfs-mtp"), "sudo pacman -S gvfs-mtp");
        assert_eq!(
            command(Family::Gentoo, "sshfs"),
            "sudo emerge --ask net-fs/sshfs"
        );
        assert_eq!(
            command(Family::Nix, "sshfs"),
            "nix profile install nixpkgs#sshfs"
        );
        assert_eq!(command(Family::Other, "bsdtar"), "");
        assert_eq!(
            command(Family::Arch, "jmtpfs"),
            "",
            "not in its own packages"
        );
        assert_eq!(program_in("Sending folders needs bsdtar"), Some("bsdtar"));
        assert_eq!(program_in("Encrypted 7z archives need 7z."), Some("7z"));
        assert_eq!(program_in("bsdtar is not installed"), Some("bsdtar"));
        assert_eq!(program_in("Compare needs two panels"), None);
        assert_eq!(program_in("Copied notes.txt"), None);
    }
}
