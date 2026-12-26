use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use maia_base::time;
use maia_base::tool::Tool;

use super::zip::{Entry, Kind, Zip};
use super::*;
use crate::testing::{folder, put, until};

/// Takes the word "SECRET" out of files called `.jpg`, and cannot do `.heic`.
struct Words;

impl Cleaner for Words {
    fn applies(&self, path: &Path) -> bool {
        let extension = path.extension().unwrap_or_default();
        extension == "jpg" || extension == "heic"
    }

    fn clean(&self, path: &Path) -> Result<Vec<u8>, String> {
        if path.extension().unwrap_or_default() == "heic" {
            return Err("needs exiftool".into());
        }
        let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
        Ok(text.replace("SECRET", "").into())
    }
}

fn offer(at: &Path, names: &[&str], clean: bool) -> Offer {
    let item = |name: &&str| {
        let path = at.join(name);
        let about = path.metadata().unwrap();
        Item {
            folder: about.is_dir(),
            size: about.len(),
            path,
        }
    };
    Offer {
        items: names.iter().map(item).collect(),
        clean,
        cleaner: Arc::new(Words),
        tools: Tools::system(),
        temporary: at.join("temporary"),
    }
}

/// The head and the body of the answer to `request`, and what counts as sent.
fn ask(offer: &Offer, request: &str) -> (String, Vec<u8>, Option<usize>) {
    let site = http::Site {
        host: "10.0.0.5:47250".into(),
        secret: "s3cret".into(),
    };
    let answer = http::Answer {
        site: &site,
        offer,
        clean: offer.clean,
        is_over: &|| false,
    };
    let mut out = Vec::new();
    let sent = answer.serve(&mut request.as_bytes(), &mut out);
    let end = out.windows(4).position(|end| end == b"\r\n\r\n");
    let body = end.map_or(vec![], |end| out[end + 4..].to_vec());
    let head = String::from_utf8_lossy(&out[..end.unwrap_or(0)]).into_owned();
    (head, body, sent)
}

fn get(offer: &Offer, path: &str) -> (String, Vec<u8>, Option<usize>) {
    ask(
        offer,
        &format!("GET {path} HTTP/1.1\r\nHost: 10.0.0.5:47250\r\n\r\n"),
    )
}

fn place(name: &str) -> PathBuf {
    let at = folder(name);
    put(&at.join("report final.pdf"), "%PDF-1.4 pdf body");
    put(&at.join("this & that.txt"), "both");
    put(&at.join("box/inner.txt"), "inside");
    at
}

#[test]
fn one_file_is_sent_to_who_knows_the_address() {
    let at = place("phone-one");
    let one = offer(&at, &["report final.pdf"], false);
    let (head, body, sent) = get(&one, "/s3cret/");
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{head}");
    assert!(head.contains("Content-Length: 17\r\n"));
    assert!(head.contains("filename=\"report final.pdf\"") && head.contains("no-referrer"));
    assert_eq!(
        (body.as_slice(), sent),
        (b"%PDF-1.4 pdf body".as_slice(), Some(0))
    );
    assert_eq!(get(&one, "/s3cret").2, Some(0));
    assert_eq!(get(&one, "/s3cret/0/?x=1").2, Some(0));
    for path in [
        "/",
        "/s3cre",
        "/s3cret0",
        "/S3CRET/",
        "/wrong/0",
        "/s3cret/7/",
        "/x/s3cret/",
        "s3cret",
        "/s3cret/../0",
        "/s3cret/-1",
    ] {
        let (head, body, sent) = get(&one, path);
        assert!(head.starts_with("HTTP/1.1 404"), "{path}: {head}");
        assert!(body.is_empty() && sent.is_none(), "{path}");
    }
    let elsewhere = "GET /s3cret/ HTTP/1.1\r\nHost: evil.example\r\n\r\n";
    assert!(ask(&one, elsewhere).0.starts_with("HTTP/1.1 404"));
    let (head, body, sent) = ask(&one, "HEAD /s3cret/ HTTP/1.1\r\n\r\n");
    assert!(head.contains("200 OK") && body.is_empty() && sent.is_none());
    assert!(
        ask(&one, "POST /s3cret/ HTTP/1.1\r\n\r\n")
            .0
            .starts_with("HTTP/1.1 405")
    );
}

#[test]
fn bad_requests_get_nothing() {
    let at = place("phone-bad");
    let one = offer(&at, &["report final.pdf"], false);
    let long = format!(
        "GET /s3cret/ HTTP/1.1\r\nX: {}\r\n\r\n",
        "9".repeat(100_000)
    );
    for request in [
        long.as_str(),
        "",
        "GET",
        "GET /s3cret/\r\n\r\n",
        "GET /s3cret/ HTTP/1.1\r\nno end",
        "\r\n\r\n",
        "\u{fffd}\0 x\r\n\r\n",
    ] {
        let (head, _, sent) = ask(&one, request);
        assert!(head.is_empty() && sent.is_none(), "{head}");
    }
}

#[test]
fn several_get_a_page() {
    let at = place("phone-page");
    let many = offer(&at, &["report final.pdf", "this & that.txt", "box"], false);
    let (head, body, sent) = get(&many, "/s3cret/");
    let page = String::from_utf8(body).unwrap();
    assert!(head.contains("text/html") && head.contains("default-src 'none'"));
    assert!(
        sent.is_none() && page.contains("href=\"/s3cret/1/\""),
        "{page}"
    );
    assert!(page.contains("this &amp; that.txt"), "{page}");
    assert!(page.contains("box.zip") && page.contains("folder, as a zip"));
    let (_, body, sent) = get(&many, "/s3cret/1/");
    assert_eq!((body.as_slice(), sent), (b"both".as_slice(), Some(1)));
}

/// Windows has no files that are called this.
#[cfg(unix)]
#[test]
fn a_name_is_never_part_of_the_page_or_the_head() {
    const ODD: &str = "<b>&\"odd\".txt";
    let at = place("phone-odd");
    put(&at.join(ODD), "odd");
    let two = offer(&at, &["report final.pdf", ODD], false);
    let page = String::from_utf8(get(&two, "/s3cret/").1).unwrap();
    assert!(page.contains("&lt;b&gt;&amp;&quot;odd&quot;.txt") && !page.contains("&\"odd"));
    let (head, body, _) = get(&two, "/s3cret/1/");
    assert_eq!(body, b"odd");
    assert!(head.contains("filename=\"<b>&_odd_.txt\""), "{head}");
    assert!(
        head.contains("filename*=UTF-8''%3Cb%3E%26%22odd%22.txt"),
        "{head}"
    );
}

/// A program that waits behind a name is a thing of unix.
#[cfg(unix)]
#[test]
fn only_plain_files_are_opened() {
    let at = place("phone-pipe");
    let mut one = offer(&at, &["report final.pdf"], false);
    let pipe = at.join("pipe");
    let mkfifo = Tools::system().tool("mkfifo").unwrap();
    assert!(mkfifo.arg(&pipe).run().unwrap().ok());
    one.items[0].path = pipe;
    assert!(
        get(&one, "/s3cret/").0.starts_with("HTTP/1.1 404"),
        "it would wait for good"
    );
    one.items[0].path = at.join("gone");
    assert!(get(&one, "/s3cret/").0.starts_with("HTTP/1.1 404"));
}

/// The bsdtar of this system. Windows has it under the name of another program.
fn bsdtar() -> Option<Tool> {
    let tools = Tools::system();
    let found = tools.find("bsdtar").or_else(|| tools.find_trusted("tar"))?;
    let version = Tool::program(&found).unwrap().arg("--version").run();
    let is_it = version.unwrap().text().contains("bsdtar");
    is_it.then(|| Tool::program(&found).unwrap().env("LC_ALL", "C.UTF-8"))
}

/// What unpacks `zip` into the folder `to`.
#[cfg(not(windows))]
fn unpacker(zip: &Path, to: &Path) -> Option<Tool> {
    Some(bsdtar()?.arg("-xf").arg(zip).arg("-C").arg(to))
}

/// bsdtar gives up there on letters that the language of the system has not. This reads names
/// as people's own programs do.
#[cfg(windows)]
fn unpacker(zip: &Path, to: &Path) -> Option<Tool> {
    const UNPACK: &str = "$ErrorActionPreference = 'Stop'; \
        Add-Type -AssemblyName System.IO.Compression.FileSystem; \
        [IO.Compression.ZipFile]::ExtractToDirectory($env:ZIP, $env:TO)";
    let tool = Tools::system().tool("powershell").ok()?;
    let tool = tool.env("ZIP", zip).env("TO", to);
    Some(tool.args(["-NoProfile", "-NonInteractive", "-Command", UNPACK]))
}

/// Unpacks what was sent.
fn unpacked(at: &Path, body: &[u8], name: &str) -> Option<PathBuf> {
    let (zip, to) = (at.join(format!("{name}.zip")), at.join(name));
    fs::write(&zip, body).unwrap();
    fs::create_dir_all(&to).unwrap();
    let answer = unpacker(&zip, &to)?.run().unwrap();
    assert!(answer.ok(), "{}", answer.complaint);
    Some(to)
}

#[test]
fn a_folder_goes_as_a_zip() {
    let at = place("phone-zip");
    fs::rename(at.join("box"), at.join("@bøx")).unwrap();
    let one = offer(&at, &["@bøx"], false);
    let (head, body, sent) = get(&one, "/s3cret/");
    assert!(
        head.contains("application/zip") && head.contains("%40b%C3%B8x.zip"),
        "{head}"
    );
    assert_eq!(sent, Some(0));
    if let Some(out) = unpacked(&at, &body, "out") {
        let inner = out.join("@bøx/inner.txt");
        assert_eq!(fs::read_to_string(&inner).unwrap(), "inside");
        let changed = |path: &Path| time::seconds(path.metadata().unwrap().modified().unwrap());
        let apart = changed(&inner) - changed(&at.join("@bøx/inner.txt"));
        assert!(
            apart.abs() <= 2,
            "a zip of old counts in two seconds: {apart}"
        );
    }
    let (_, body, sent) = ask(&one, "HEAD /s3cret/ HTTP/1.1\r\n\r\n");
    assert!(body.is_empty() && sent.is_none());
}

/// What bsdtar reads of a zip that `write` made.
fn listed(name: &str, write: impl FnOnce(&mut Zip<fs::File>)) -> Option<String> {
    let at = folder(name).join("a.zip");
    let mut zip = Zip::new(fs::File::create(&at).unwrap());
    write(&mut zip);
    zip.finish().unwrap();
    let answer = bsdtar()?.arg("-tvf").arg(at).run().unwrap();
    assert!(answer.ok(), "{}", answer.complaint);
    Some(answer.text())
}

fn entry(name: &str, size: u64) -> Entry<'_> {
    Entry {
        name: name.as_bytes(),
        kind: Kind::File,
        mode: 0o640,
        changed: time::from_seconds(1_700_000_000),
        size,
    }
}

#[test]
fn a_zip_holds_large_files_and_many() {
    // As it is written for one of 5 GB, which then turned out to be short.
    let large = listed("zip-large", |zip| {
        for name in ["first", "second"] {
            let entry = entry(name, 5 << 30);
            zip.add(&entry, &mut &b"four"[..]).unwrap();
        }
    });
    if let Some(large) = large {
        assert!(large.contains("-rw-r-----"), "{large}");
        assert!(large.lines().all(|line| line.contains(" 4 ")), "{large}");
        assert_eq!(large.lines().count(), 2);
    }
    let many = listed("zip-many", |zip| {
        for at in 0..70_000 {
            let name = at.to_string();
            zip.add(&entry(&name, 0), &mut std::io::empty()).unwrap();
        }
    });
    if let Some(many) = many {
        assert_eq!(many.lines().count(), 70_000);
    }
}

#[test]
fn pictures_go_without_their_place() {
    let at = folder("phone-clean");
    put(&at.join("a.jpg"), "picture SECRET");
    let mut one = offer(&at, &["a.jpg"], true);
    let (head, body, _) = get(&one, "/s3cret/");
    assert!(head.contains("Content-Length: 8"), "{head}");
    assert_eq!(body, b"picture ");
    one.clean = false;
    assert_eq!(get(&one, "/s3cret/").1, b"picture SECRET");
    put(&at.join("b.heic"), "x");
    let (head, body, sent) = get(&offer(&at, &["b.heic"], true), "/s3cret/");
    assert!(head.starts_with("HTTP/1.1 404") && body.is_empty() && sent.is_none());
    put(&at.join("سفر trip/day 2/#1=.jpg"), "x SECRET");
    put(&at.join("سفر trip/notes.txt"), "a SECRET that stays");
    #[cfg(unix)]
    std::os::unix::fs::symlink("notes.txt", at.join("سفر trip/latest")).unwrap();
    let trip = offer(&at, &["سفر trip"], true);
    let (_, body, sent) = get(&trip, "/s3cret/");
    assert_eq!(sent, Some(0));
    if let Some(out) = unpacked(&at, &body, "out") {
        let read = |name| fs::read_to_string(out.join("سفر trip").join(name)).unwrap();
        assert_eq!(read("day 2/#1=.jpg"), "x ");
        assert_eq!(read("notes.txt"), "a SECRET that stays");
        #[cfg(unix)]
        assert_eq!(
            fs::read_link(out.join("سفر trip/latest")).unwrap(),
            Path::new("notes.txt")
        );
    }
    assert_eq!(
        fs::read_dir(&trip.temporary).unwrap().count(),
        0,
        "copies are deleted"
    );
    put(&at.join("سفر trip/c.heic"), "x");
    let (head, _, sent) = get(&trip, "/s3cret/");
    assert!(
        head.starts_with("HTTP/1.1 404") && sent.is_none(),
        "one cannot be cleaned"
    );
    assert_eq!(fs::read_dir(&trip.temporary).unwrap().count(), 0);
}

fn address(sharing: &Sharing) -> String {
    until("it listens", || sharing.status().address.is_some());
    sharing.status().address.unwrap().unwrap()
}

fn local(offer: Offer) -> Sharing {
    Sharing::on(offer, Wake::none(), |_| Some(Ipv4Addr::LOCALHOST), 0)
}

#[test]
fn it_is_there_until_the_window_closes() {
    let at = place("phone-server");
    let sharing = local(offer(&at, &["report final.pdf"], false));
    let address = address(&sharing);
    let host = address.split('/').nth(2).unwrap().to_owned();
    let path = address.split_once(&host).unwrap().1;
    let mut stream = TcpStream::connect(&host).unwrap();
    // In pieces, as a slow network brings it.
    write!(stream, "GET {path} HTTP/1.1\r\nHo").unwrap();
    std::thread::sleep(Duration::from_millis(20));
    write!(stream, "st: {host}\r\n\r\n").unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    drop(stream);
    assert!(answer.ends_with("pdf body"), "{answer}");
    let taken = vec![(IpAddr::V4(Ipv4Addr::LOCALHOST), 1)];
    until("it is counted", || sharing.status().taken == taken);
    assert!(sharing.left() + Duration::from_secs(60) > SPAN && !sharing.status().over);
    let state = Arc::clone(&sharing.0);
    until("the count goes back", || {
        state.connections.load(Ordering::Relaxed) == 0
    });
    drop(sharing);
    until("it ends", || lock(&state.status).over);
    until("nobody listens", || TcpStream::connect(&host).is_err());
}

#[test]
fn many_connections_do_not_pile_up() {
    let at = place("phone-many");
    let sharing = local(offer(&at, &["report final.pdf"], false));
    let address = address(&sharing);
    let host = address.split('/').nth(2).unwrap();
    let mut streams: Vec<TcpStream> = (0..AT_ONCE + 3)
        .map(|_| TcpStream::connect(host).unwrap())
        .collect();
    let state = &sharing.0;
    until("the last is turned away", || {
        let last = streams.last_mut().unwrap();
        last.set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        !matches!(last.read(&mut [0]), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
    });
    assert!(state.connections.load(Ordering::Relaxed) <= AT_ONCE);
}

#[test]
fn without_a_network_it_says_so() {
    let at = place("phone-none");
    let offer = offer(&at, &["report final.pdf"], false);
    let sharing = Sharing::on(offer, Wake::none(), |_| None, 0);
    until("it is over", || sharing.status().over);
    let said = sharing.status().address.unwrap().unwrap_err();
    assert!(said.contains("on no local network"), "{said}");
}
