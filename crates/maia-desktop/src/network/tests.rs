use std::cell::RefCell;
use std::fs;
use std::path::Path;

use super::*;
use crate::dbus::testing::{calls, folder, put, stand_in};
use address::Parts;
use gio::reason;

fn network(at: &Path) -> Network {
    Network {
        tools: Tools::stand_ins(at),
        bridges: vec![at.join("bridge")],
        data: vec![at.join("data")],
        own: at.join("own dir"),
        usb: at.join("usb"),
        mountinfo: at.join("mountinfo"),
        folders: Arc::default(),
    }
}

/// Puts a device, or a part of one, into the list of the bus.
fn plug(at: &Path, name: &str, files: &[(&str, &str)]) {
    for (file, text) in files {
        put(&at.join("usb").join(name).join(file), format!("{text}\n"));
    }
}

fn plug_phone(at: &Path) {
    plug(
        at,
        "1-2",
        &[
            ("manufacturer", "Google"),
            ("product", "Pixel 7"),
            ("serial", "2A091FDH"),
            ("busnum", "1"),
            ("devnum", "5"),
        ],
    );
    plug(
        at,
        "1-2:1.0",
        &[("bInterfaceClass", "ff"), ("interface", "MTP")],
    );
}

fn plug_camera(at: &Path) {
    let camera = [
        ("manufacturer", "Canon"),
        ("product", "Canon Digital Camera"),
        ("busnum", "3"),
        ("devnum", "4"),
    ];
    plug(at, "3-1", &camera);
    plug(at, "3-1:1.0", &[("bInterfaceClass", "06")]);
}

const NOBODY: Ask<'static> = &|question| panic!("{question:?}");

fn open(network: &Network, address: &str) -> Result<Opened, Failure> {
    network.open(address, &Login::default(), NOBODY)
}

#[test]
fn what_gio_lists_becomes_places() {
    let text = "Drive(0): Micron\n  Type: GProxyDrive (GProxyVolumeMonitorUDisks2)\n  Volume(0): 681 GB Volume\n    can_mount=1\n\
        Volume(0): Pixel 7\n  Type: GProxyVolume (GProxyVolumeMonitorMTP)\n  activation_root=mtp://Google_Pixel_7_2A09/\n  can_mount=1\n\
        Volume(1): Camera\n  activation_root=gphoto2://Canon_EOS/\n  Mount(0): Camera -> gphoto2://Canon_EOS/\n    Type: GProxyShadowMount\n\
        Mount(1): Camera -> gphoto2://Canon_EOS/\n  Type: GDaemonMount\nMount(2): media on nas -> smb://nas/media/\n  Type: GDaemonMount\n\
        Mount(3): host -> sftp://me@host/\nMount(4): Stick -> file:///run/media/me/Stick\n";
    let places = gio::places(text);
    let short = |place: &Place| (place.address.clone(), place.kind, place.is_mounted);
    let got: Vec<_> = places.iter().map(short).collect();
    assert_eq!(
        got,
        [
            ("mtp://Google_Pixel_7_2A09/".into(), Kind::Phone, false),
            ("gphoto2://Canon_EOS/".into(), Kind::Camera, true),
            ("smb://nas/media/".into(), Kind::Share, true),
            ("sftp://me@host/".into(), Kind::Share, true),
        ]
    );
    assert_eq!(places[0].name, "Pixel 7");
    assert_eq!(
        gio::places("garbage\nMount(\nVolume(3)\nactivation_root=smb://x\n"),
        []
    );
}

#[test]
fn addresses_are_told_from_paths_and_names() {
    for text in [
        "smb://nas/media",
        "SFTP://me@host",
        " dav://host/x ",
        "mtp://Pixel/",
    ] {
        assert!(is_address(text), "{text}");
    }
    for text in [
        "/home/me",
        "smb://",
        "http://x",
        "file:///x",
        "usb-mtp://1-2",
        "smb://a\nb",
        "--help",
    ] {
        assert!(!is_address(text), "{text}");
    }
    assert_eq!(
        typed(" ssh://me@host/srv ").unwrap().0,
        "sftp://me@host/srv"
    );
    let (address, login) = typed("SMB://me:p%40ss:w@nas/media").unwrap();
    assert_eq!(address, "smb://me@nas/media", "the password is not in it");
    assert!(login.user == "me" && login.password == Secret::new("p@ss:w".into()));
    assert_eq!(typed("smb://nas/a@b").unwrap().0, "smb://nas/a@b");
    assert_eq!(label("smb://nas/my%20media/"), "my media on nas");
    assert_eq!(label("sftp://me@host/srv"), "me@host");
    let parts = Parts::of("dav://me@[fe80::1]:8080/a%20b/").unwrap();
    assert_eq!(
        (parts.host.as_str(), parts.port, parts.path.as_str()),
        ("[fe80::1]", Some(8080), "a b")
    );
    for odd in [
        "sftp://-oProxyCommand=x/",
        "sftp://-x@host/",
        "sftp://ho st/",
        "sftp://h:x/",
        "ftp://h/%0Ax",
    ] {
        assert!(Parts::of(odd).is_none(), "{odd}");
    }
}

#[test]
fn devices_that_gvfs_does_not_list_are_found_on_the_bus() {
    let at = folder("network-usb");
    plug_phone(&at);
    plug_camera(&at);
    plug(
        &at,
        "1-2:1.1",
        &[("bInterfaceClass", "ff"), ("interface", "ADB Interface")],
    );
    let phone = |port: &str, maker: &str, model: &str, serial: &str, number: &str| {
        plug(
            &at,
            port,
            &[
                ("manufacturer", maker),
                ("product", model),
                ("serial", serial),
                ("busnum", "1"),
                ("devnum", number),
            ],
        );
        plug(
            &at,
            &format!("{port}:1.0"),
            &[("bInterfaceClass", "ff"), ("interface", "MTP")],
        );
    };
    phone("1-3", "Samsung", "Galaxy S21", "R58M3XQ", "6");
    phone("1-4", "Google", "Pixel 7", "2A091FDH9", "8");
    phone("1-5", "Google", "Pixel 7", "2A091FDH_9", "9");
    plug(&at, "3-4", &[("busnum", "3"), ("devnum", "7")]);
    plug(&at, "3-4:1.0", &[("bInterfaceClass", "06")]);
    plug(
        &at,
        "2-1",
        &[("manufacturer", "Logitech"), ("product", "USB Keyboard")],
    );
    plug(&at, "2-1:1.0", &[("bInterfaceClass", "03")]);
    plug(&at, "usb1", &[("product", "xHCI Host Controller")]);
    let network = network(&at);
    let got: Vec<_> = network
        .list()
        .into_iter()
        .map(|place| {
            assert!(!place.is_mounted && place.folder.is_none());
            (place.address, place.name, place.kind)
        })
        .collect();
    let expected = [
        ("usb-mtp://1-2", "Google Pixel 7", Kind::Phone),
        ("usb-mtp://1-3", "Samsung Galaxy S21", Kind::Phone),
        ("usb-mtp://1-4", "Google Pixel 7", Kind::Phone),
        ("usb-mtp://1-5", "Google Pixel 7", Kind::Phone),
        ("usb-ptp://3-1", "Canon Digital Camera", Kind::Camera),
        ("usb-ptp://3-4", "Phone", Kind::Camera),
    ];
    assert_eq!(
        got,
        expected.map(|(address, name, kind)| (address.into(), name.into(), kind))
    );

    // One that GVFS lists hides the device that it is, and no other.
    let left = |address: &str| {
        let place = Place {
            name: "x".into(),
            address: address.into(),
            kind: Kind::of(address).unwrap(),
            is_mounted: false,
            folder: None,
        };
        let rest = usb::unlisted(&[place], usb::plugged(&network.usb));
        rest.iter()
            .map(|device| device.address().split_once("://").unwrap().1.to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        left("mtp://Google_Pixel_7_2A091FDH/"),
        ["1-3", "1-4", "1-5", "3-1", "3-4"]
    );
    assert_eq!(
        left("mtp://Google_Pixel_7_2A091FDH9/"),
        ["1-2", "1-3", "1-5", "3-1", "3-4"]
    );
    assert_eq!(
        left("mtp://Google_Pixel_7_2A091FDH_9/"),
        ["1-2", "1-3", "1-4", "3-1", "3-4"]
    );
    assert_eq!(
        left("mtp://Google_Pixel_7/"),
        ["1-3", "3-1", "3-4"],
        "any of that model"
    );
    assert_eq!(left("mtp://Google_Pixel_70_X/").len(), 6, "another model");
    assert_eq!(
        left("mtp://[usb:001,006]/"),
        ["1-2", "1-4", "1-5", "3-1", "3-4"]
    );
    assert_eq!(
        left("gphoto2://[usb:003,004]/"),
        ["1-2", "1-3", "1-4", "1-5", "3-4"]
    );
    assert_eq!(
        left("gphoto2://Canon_EOS/"),
        ["1-2", "1-3", "1-4", "1-5"],
        "nothing tells them apart"
    );
    assert_eq!(left("smb://nas/media/").len(), 6);
    plug(&at, "3-1", &[("serial", "00008030000A1B2C")]);
    assert!(
        !left("afc://00008030-000A1B2C/").contains(&"3-1".into()),
        "an iPhone"
    );
}

/// A stand-in for gio that has one phone and one share.
const GIO: &str = r#"case "$1 $2" in
  "mount -l") cat "$D/list" 2>/dev/null;;
  "mount -u") rm -f "$D/list";;
  "info -a") [ -e "$D/bridge/x" ] && printf 'display name: x\nlocal path: %s/bridge/x\n' "$D";;
  *) echo 'Volume(0): Pixel 7
  activation_root=mtp://Google_Pixel_7_2A091FDH/
  Mount(0): Pixel 7 -> mtp://Google_Pixel_7_2A091FDH/' > "$D/list";;
esac"#;

#[test]
fn a_phone_opens_through_gvfs() {
    let at = folder("network-gvfs");
    plug_phone(&at);
    stand_in(&at, "gio", GIO);
    put(
        &at.join("list"),
        "Volume(0): Pixel 7\n  activation_root=mtp://Google_Pixel_7_2A091FDH/\n",
    );
    put(&at.join("data/gvfs/mounts/mtp.mount"), "");
    let network = network(&at);
    let places = network.list();
    assert_eq!(places.len(), 1, "{places:?}");
    assert!(places[0].address.starts_with("mtp://") && !places[0].is_mounted);
    fs::create_dir_all(at.join("bridge/x")).unwrap();
    let opened = open(&network, &places[0].address).unwrap();
    assert_eq!(
        opened,
        Opened {
            folder: at.join("bridge/x"),
            advice: Some(PHONE_ADVICE)
        }
    );
    put(&at.join("bridge/x/Internal storage/a"), "");
    assert_eq!(open(&network, &places[0].address).unwrap().advice, None);
    calls(&at);
    assert_eq!(network.list()[0].folder, Some(at.join("bridge/x")));
    let open_now = network.list().remove(0);
    assert_eq!(
        calls(&at)
            .iter()
            .filter(|call| call.contains("info"))
            .count(),
        1,
        "asked once"
    );
    network.close(&open_now).unwrap();
    assert!(!network.list()[0].is_mounted);
    // Only its name says where it is while it is too busy to answer.
    fs::rename(
        at.join("bridge/x"),
        at.join("bridge/mtp:host=Google_Pixel_7_2A091FDH"),
    )
    .unwrap();
    let opened = open(&network, "mtp://Google_Pixel_7_2A091FDH/").unwrap();
    assert!(opened.folder.ends_with("mtp:host=Google_Pixel_7_2A091FDH"));
}

#[test]
fn a_phone_that_gvfs_does_not_list_is_opened_by_its_numbers() {
    let at = folder("network-numbers");
    plug_phone(&at);
    stand_in(&at, "gio", GIO);
    put(&at.join("data/gvfs/mounts/mtp.mount"), "");
    fs::create_dir_all(at.join("bridge/x")).unwrap();
    let network = network(&at);
    assert_eq!(network.list()[0].address, "usb-mtp://1-2");
    calls(&at);
    assert_eq!(
        open(&network, "usb-mtp://1-2").unwrap().folder,
        at.join("bridge/x")
    );
    assert_eq!(calls(&at)[0], "gio mount mtp://[usb:001,005]/");
    // Without the bridge nobody would see it.
    fs::remove_dir(at.join("bridge/x")).unwrap();
    let words = open(&network, "usb-mtp://1-2").unwrap_err().to_string();
    assert_eq!(
        crate::needs::program_in(&words),
        Some("gvfs-fuse"),
        "{words}"
    );
    assert!(calls(&at).contains(&"gio mount -u mtp://[usb:001,005]/".into()));
    stand_in(
        &at,
        "gio",
        "echo 'gio: mtp://x/: Unable to open MTP device “001,005”' >&2; exit 2",
    );
    let words = open(&network, "usb-mtp://1-2").unwrap_err().to_string();
    assert!(
        words.starts_with("Unable to open MTP device “001,005”. Unlock the phone"),
        "{words}"
    );
}

/// Mounts by writing a line into the list of mounts; the folder is the last argument.
const MOUNTS: &str = r#"for folder; do :; done
folder=$(printf %s "$folder" | sed 's/ /\\040/g')
printf '9 1 0:9 / %s rw - fuse x rw\n' "$folder" >> "$D/mountinfo""#;

#[test]
fn phones_and_cameras_open_without_gvfs() {
    let at = folder("network-own");
    plug_phone(&at);
    plug_camera(&at);
    let network = network(&at);
    let missing = |address| {
        let words = open(&network, address).unwrap_err().to_string();
        crate::needs::program_in(&words)
    };
    assert_eq!(missing("usb-mtp://1-2"), Some("gvfs-mtp"));
    assert_eq!(missing("usb-ptp://3-1"), Some("gvfs-gphoto2"));
    assert_eq!(
        open(&network, "usb-mtp://9-9").unwrap_err(),
        "It is no longer plugged in".into()
    );

    let folder = at.join("own dir/usb-mtp%3A%2F%2F1-2/Google Pixel 7");
    for (program, args) in [
        ("simple-mtpfs", "--device 1"),
        ("aft-mtp-mount", "-D 2A091FDH"),
        ("go-mtpfs", "-dev 2A091FDH"),
        ("jmtpfs", "-device=1,5"),
    ] {
        stand_in(&at, program, MOUNTS);
        put(&at.join("mountinfo"), "");
        calls(&at);
        assert_eq!(open(&network, "usb-mtp://1-2").unwrap().folder, folder);
        assert_eq!(
            calls(&at),
            [format!("{program} {args} {}", folder.display())]
        );
    }
    assert_eq!(
        open(&network, "usb-mtp://1-2").unwrap().folder,
        folder,
        "it is there already"
    );
    assert_eq!(calls(&at), [""; 0]);
    stand_in(&at, "gphotofs", MOUNTS);
    let camera = open(&network, "usb-ptp://3-1").unwrap().folder;
    assert!(calls(&at)[0].starts_with("gphotofs --port usb:003,004 "));

    let places = network.list();
    let expected = [
        ("usb-mtp://1-2", "Google Pixel 7", &folder),
        ("usb-ptp://3-1", "Canon Digital Camera", &camera),
    ];
    assert_eq!(places.len(), 2);
    for (place, (address, name, folder)) in places.iter().zip(expected) {
        assert_eq!(
            (place.address.as_str(), place.name.as_str()),
            (address, name)
        );
        assert!(place.is_mounted && place.folder.as_ref() == Some(folder));
    }
    stand_in(
        &at,
        "fusermount3",
        "grep -v Pixel \"$D/mountinfo\" > \"$D/m\"; mv \"$D/m\" \"$D/mountinfo\"",
    );
    network.close(&places[0]).unwrap();
    assert_eq!(
        calls(&at),
        [format!("fusermount3 -u -- {}", folder.display())]
    );
    assert!(!folder.exists() && !folder.parent().unwrap().exists() && at.join("own dir").exists());

    // The camera is pulled out: its folder goes.
    fs::remove_dir_all(at.join("usb/3-1:1.0")).unwrap();
    assert_eq!(network.list().len(), 1);
    assert_eq!(
        calls(&at),
        [format!("fusermount3 -u -z -- {}", camera.display())]
    );
}

#[test]
fn a_phone_that_refuses_says_what_to_do() {
    let at = folder("network-refuses");
    plug_phone(&at);
    stand_in(&at, "jmtpfs", "echo \"Can't open device\" >&2; exit 1");
    let network = network(&at);
    let words = open(&network, "usb-mtp://1-2").unwrap_err().to_string();
    assert!(
        words.starts_with("Can't open device. Unlock the phone and choose File transfer"),
        "{words}"
    );
    assert_eq!(
        fs::read_dir(at.join("own dir")).unwrap().count(),
        0,
        "no empty folder is left"
    );
}

/// Asks the way gio does.
const ASKS: &str = r#"printf 'Authentication Required\nEnter password for share on nas:\n'
printf 'User [me]: '; read user; printf 'Domain [WORKGROUP]: '; read domain; printf 'Password: '; read password; echo
[ "$user/$domain/$password" = "anna//open sesame" ] && exit 0
printf 'Password: '; read password; exit 2"#;

#[test]
fn a_share_asks_who_is_there() {
    let at = folder("network-login");
    stand_in(
        &at,
        "gio",
        &format!("case \"$1 $2\" in 'info -a') echo \"local path: $D\"; exit;; esac\n{ASKS}"),
    );
    let network = network(&at);
    let login = |password: &str| Login {
        user: "anna".into(),
        password: Secret::new(password.into()),
        is_anonymous: false,
    };
    let open = |password| network.open("smb://nas/share", &login(password), NOBODY);
    assert_eq!(
        open("open sesame").unwrap(),
        Opened {
            folder: at.clone(),
            advice: None
        }
    );
    assert_eq!(open("x").unwrap_err(), Failure::Login);
    assert_eq!(open("open\nsesame").unwrap_err(), Failure::Login);
    let said = calls(&at);
    assert!(said.iter().all(|call| !call.contains("sesame")), "{said:?}");
    let nobody = Login {
        is_anonymous: true,
        ..Login::default()
    };
    let _ = network.open("smb://nas/share", &nobody, NOBODY);
    assert_eq!(calls(&at)[0], "gio mount -a smb://nas/share");
}

#[test]
fn a_new_server_is_for_the_person_to_judge() {
    let at = folder("network-question");
    let asks = r#"printf 'Identity Verification Failed\nThe key of “host” is SHA256:x\n[1] Log In Anyway\n[2] Cancel Login\nChoice: '; read choice; echo; [ "$choice" = 1 ] || { echo 'gio: sftp://host/: Login dialog cancelled' >&2; exit 2; }"#;
    stand_in(
        &at,
        "gio",
        &format!("case \"$1 $2\" in 'info -a') echo \"local path: $D\"; exit;; esac\n{asks}"),
    );
    let network = network(&at);
    let asked = RefCell::new(Vec::new());
    let open = |answer| {
        let ask = |question: &Question| {
            asked.borrow_mut().push(question.clone());
            answer
        };
        network.open("sftp://host/", &Login::default(), &ask)
    };
    assert_eq!(open(Some(0)).unwrap().folder, at);
    assert_eq!(open(Some(1)).unwrap_err(), Failure::Cancelled);
    assert_eq!(open(None).unwrap_err(), Failure::Cancelled);
    assert_eq!(open(Some(7)).unwrap_err(), Failure::Cancelled);
    let question = Question {
        text: "Identity Verification Failed\nThe key of “host” is SHA256:x".into(),
        choices: vec!["Log In Anyway".into(), "Cancel Login".into()],
    };
    assert_eq!(asked.borrow()[0], question);
}

#[test]
fn shares_open_without_gvfs() {
    let at = folder("network-shares");
    let network = network(&at);
    let login = Login {
        user: "anna".into(),
        password: Secret::new("sesame".into()),
        is_anonymous: false,
    };
    let open = |address: &str| network.open(address, &login, NOBODY);
    let missing = |address| open(address).unwrap_err().to_string();
    assert!(
        missing("sftp://host/").ends_with("gvfs or sshfs")
            && missing("smb://nas/x").ends_with("gvfs or rclone")
    );
    assert_eq!(missing("afp://nas/x"), "Opening this needs gvfs");
    stand_in(&at, "sshfs", &format!("cat > \"$D/typed\"\n{MOUNTS}"));
    let folder = open("sftp://host:2222/srv/my%20files").unwrap().folder;
    let call = calls(&at).remove(0);
    assert!(
        call.contains(
            "StrictHostKeyChecking=yes,port=2222,password_stdin anna@host:/srv/my files "
        ),
        "{call}"
    );
    assert_eq!(fs::read_to_string(at.join("typed")).unwrap(), "sesame\n");
    let places = network.list();
    assert_eq!(
        (places[0].kind, places[0].address.as_str()),
        (Kind::Share, "sftp://host:2222/srv/my%20files")
    );
    assert_eq!(places[0].folder, Some(folder));

    let rclone = format!(
        "case $1 in obscure) tr a-z b-za; exit;; lsf) env | grep ^RCLONE_ | sort > \"$D/env\"; exit;; esac\n{MOUNTS}"
    );
    stand_in(&at, "rclone", &rclone);
    open("smb://bob@nas/media/films").unwrap();
    let said = calls(&at);
    assert_eq!(
        said[1],
        "rclone lsf --max-depth 1 --retries 1 --contimeout 15s -- :smb:media/films"
    );
    assert!(
        said[2].starts_with("rclone mount --daemon --vfs-cache-mode writes -- :smb:media/films /")
    );
    assert!(
        said.iter()
            .all(|call| !call.contains("sesame") && !call.contains("tftbnf")),
        "{said:?}"
    );
    let environment = || fs::read_to_string(at.join("env")).unwrap();
    assert_eq!(
        environment(),
        "RCLONE_CONFIG=/dev/null\nRCLONE_SMB_HOST=nas\nRCLONE_SMB_PASS=tftbnf\nRCLONE_SMB_USER=bob\n"
    );
    open("davs://host:8443/dav").unwrap();
    assert!(environment().contains("RCLONE_WEBDAV_URL=https://host:8443\n"));
    stand_in(
        &at,
        "rclone",
        "[ $1 = obscure ] && exit; echo '2026/01/02 03:04:05 ERROR : : error listing: 401 Unauthorized' >&2; exit 1",
    );
    assert_eq!(open("dav://host/x").unwrap_err(), Failure::Login);
    let odd = Login {
        user: "-oProxyCommand=x".into(),
        ..Login::default()
    };
    assert_eq!(
        network.open("sftp://other/", &odd, NOBODY).unwrap_err(),
        Failure::Login
    );
}

#[test]
fn what_gio_complains_is_put_shortly() {
    let host = "gio: smb://nas/x/: Failed to mount Windows share: No such file or directory\n";
    assert_eq!(reason(host), "No server or share by that name");
    assert_eq!(reason("x\n"), "X");
    let at = folder("network-complains");
    stand_in(
        &at,
        "gio",
        "echo 'gio: smb://nas/x: volume doesn’t implement mount' >&2; exit 2",
    );
    let words = open(&network(&at), "smb://nas/x").unwrap_err().to_string();
    assert_eq!(crate::needs::program_in(&words), Some("gvfs-smb"));
    stand_in(
        &at,
        "gio",
        "echo 'gio: smb://nas/x: Connection refused' >&2; exit 2",
    );
    assert_eq!(
        open(&network(&at), "smb://nas/x").unwrap_err(),
        "Connection refused".into()
    );
    stand_in(
        &at,
        "gio",
        "echo 'gio: smb://nas/x: Location is already mounted' >&2; exit 2",
    );
    fs::create_dir_all(at.join("bridge")).unwrap();
    let words = open(&network(&at), "smb://nas/x").unwrap_err().to_string();
    assert!(words.contains("gvfs-fuse"), "{words}");
}
