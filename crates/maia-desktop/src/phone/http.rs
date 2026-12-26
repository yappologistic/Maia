//! One request and its answer, over any reader and writer.

use std::fmt::Write as _;
use std::io::{ErrorKind, Read, Write};
use std::time::{Duration, Instant};

use maia_base::files::open_plain;
use maia_base::{say, uri};

use super::address::is_same;
use super::bundle::Bundle;
use super::{Item, Offer};

/// The longest request read. Browsers of phones send about 1 KB.
const LONGEST_REQUEST: usize = 32 << 10;
/// The longest a request may take to arrive.
const PATIENCE: Duration = Duration::from_secs(10);

/// Where the files are.
#[derive(Debug)]
pub(super) struct Site {
    /// The address and the port, as a browser names them.
    pub(super) host: String,
    /// The part of the path without which there is nothing.
    pub(super) secret: String,
}

impl Site {
    pub(super) fn address(&self) -> String {
        format!("http://{}/{}/", self.host, self.secret)
    }
}

/// What is needed to answer.
pub(super) struct Answer<'a> {
    pub(super) site: &'a Site,
    pub(super) offer: &'a Offer,
    pub(super) clean: bool,
    pub(super) is_over: &'a dyn Fn() -> bool,
}

/// What a request asks for.
enum Asked {
    Page,
    Item(usize),
}

/// The first line of a request and the one header that matters.
struct Request {
    method: String,
    path: String,
    host: Option<String>,
}

impl Request {
    /// Reads one, up to the empty line. `None` for one that is too long, too slow or none.
    fn read(from: &mut impl Read) -> Option<Self> {
        let until = Instant::now() + PATIENCE;
        let mut bytes = Vec::new();
        let mut chunk = [0; 2048];
        // What came last may hold the end of the empty line's beginning.
        while !bytes.windows(4).any(|end| end == b"\r\n\r\n") {
            if bytes.len() > LONGEST_REQUEST || Instant::now() > until {
                return None;
            }
            match from.read(&mut chunk) {
                Ok(0) => return None,
                Ok(count) => bytes.extend_from_slice(chunk.get(..count)?),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        let text = String::from_utf8_lossy(&bytes);
        let mut lines = text.split("\r\n");
        let mut words = lines.next()?.split(' ');
        let (method, target) = (words.next()?.to_owned(), words.next()?);
        words
            .next()
            .filter(|version| version.starts_with("HTTP/1."))?;
        let path = target.split('?').next()?.to_owned();
        let headers = lines.filter_map(|line| line.split_once(':'));
        let mut hosts = headers.filter(|(name, _)| name.eq_ignore_ascii_case("host"));
        let host = hosts.next().map(|(_, host)| host.trim().to_owned());
        Some(Self { method, path, host })
    }
}

/// Reads for a moment what is still coming.
pub(super) fn drain(from: &mut impl Read) {
    let mut chunk = [0; 2048];
    let until = Instant::now() + Duration::from_secs(2);
    for _ in 0..64 {
        if Instant::now() > until || !matches!(from.read(&mut chunk), Ok(count) if count > 0) {
            return;
        }
    }
}

impl Answer<'_> {
    /// Answers one request. Gives back the place of the item that was sent whole.
    pub(super) fn serve(&self, from: &mut impl Read, to: &mut impl Write) -> Option<usize> {
        let request = Request::read(from)?;
        let only_head = request.method == "HEAD";
        if request.method != "GET" && !only_head {
            refuse(to, "405 Method Not Allowed");
            return None;
        }
        // A page elsewhere that had its name lead here would send that name.
        let ours = request.host.is_none_or(|host| host == self.site.host);
        match self.asked(&request.path).filter(|_| ours) {
            Some(Asked::Page) => {
                let page = self.page();
                let about = "Content-Type: text/html; charset=utf-8\r\n\
                             Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\n";
                begin(to, about, Some(page.len() as u64)).ok()?;
                if !only_head {
                    let _ = to.write_all(page.as_bytes());
                }
                None
            }
            Some(Asked::Item(at)) => {
                let item = self.offer.items.get(at)?;
                self.send(to, item, only_head).then_some(at)
            }
            None => {
                refuse(to, "404 Not Found");
                None
            }
        }
    }

    /// The path is the secret, then nothing or the place of an item.
    fn asked(&self, path: &str) -> Option<Asked> {
        let path = path.strip_prefix('/')?;
        let (secret, rest) = path.split_once('/').unwrap_or((path, ""));
        if !is_same(secret, &self.site.secret) {
            return None;
        }
        match rest.trim_end_matches('/') {
            "" if self.offer.items.len() == 1 => Some(Asked::Item(0)),
            "" => Some(Asked::Page),
            at => {
                let at = at.parse().ok()?;
                (at < self.offer.items.len()).then_some(Asked::Item(at))
            }
        }
    }

    /// Sends an item; true when all of it went.
    fn send(&self, to: &mut impl Write, item: &Item, only_head: bool) -> bool {
        let name = format!(
            "Content-Disposition: {}\r\n",
            disposition(&item.saved_name())
        );
        let binary = format!("Content-Type: application/octet-stream\r\n{name}");
        if item.folder {
            let zip = format!("Content-Type: application/zip\r\n{name}");
            // It is written as it is read, so nobody knows how long it gets.
            if only_head {
                let _ = begin(to, &zip, None);
                return false;
            }
            let Ok(folder) = Bundle::gather(self.offer, item, self.clean, self.is_over) else {
                refuse(to, "404 Not Found");
                return false;
            };
            return begin(to, &zip, None).is_ok()
                && folder
                    .write(to, self.is_over)
                    .is_ok_and(|is_whole| is_whole);
        }
        if self.clean && self.offer.cleaner.applies(&item.path) {
            // One that cannot be cleaned is not sent, rather than sent with everything.
            let Ok(bytes) = self.offer.cleaner.clean(&item.path) else {
                refuse(to, "404 Not Found");
                return false;
            };
            let began = begin(to, &binary, Some(bytes.len() as u64));
            return began.is_ok() && !only_head && self.pass(&mut &*bytes, to).is_some();
        }
        let Some((mut file, size)) = open_plain(&item.path)
            .and_then(|file| Some((file.metadata().ok()?.len(), file)))
            .map(|(size, file)| (file, size))
        else {
            refuse(to, "404 Not Found");
            return false;
        };
        // One that grows meanwhile is sent as long as was said; one that shrank is not whole.
        begin(to, &binary, Some(size)).is_ok()
            && !only_head
            && self.pass(&mut (&mut file).take(size), to) == Some(size)
    }

    /// Copies all there is and says how much that was; `None` when the phone went away or the
    /// sharing ended.
    fn pass(&self, from: &mut impl Read, to: &mut impl Write) -> Option<u64> {
        let mut chunk = vec![0; 128 << 10];
        let mut sent = 0;
        while !(self.is_over)() {
            match from.read(&mut chunk) {
                Ok(0) => return to.flush().ok().map(|()| sent),
                Ok(count) => {
                    to.write_all(chunk.get(..count)?).ok()?;
                    sent += count as u64;
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        None
    }

    /// The page for several items: a link for each.
    fn page(&self) -> String {
        const STYLE: &str = "body{font:16px system-ui,sans-serif;margin:0;padding:16px;\
            background:#f4f4f6;color:#222}a{display:flex;justify-content:space-between;gap:12px;\
            padding:14px 16px;margin:0 0 8px;background:#fff;border-radius:12px;color:inherit;\
            text-decoration:none}b{font-weight:500;overflow-wrap:anywhere}small{color:#777;\
            white-space:nowrap}@media(prefers-color-scheme:dark){body{background:#17171b;\
            color:#eee}a{background:#26262c}small{color:#999}}";
        let mut page = format!(
            "<!doctype html><html><head><meta charset=utf-8><meta name=viewport \
             content=\"width=device-width,initial-scale=1\"><title>From Maia</title>\
             <style>{STYLE}</style></head><body>\n"
        );
        for (at, item) in self.offer.items.iter().enumerate() {
            let name = escaped(&item.saved_name());
            let size = if item.folder {
                "folder, as a zip".into()
            } else {
                say::size(item.size)
            };
            let secret = &self.site.secret;
            // Writing to a string does not fail.
            let _ = writeln!(
                page,
                "<a href=\"/{secret}/{at}/\" download=\"{name}\"><b>{name}</b><small>{size}</small></a>"
            );
        }
        page + "</body></html>\n"
    }
}

/// Writes the head of a good answer; `about` are its own headers.
fn begin(to: &mut impl Write, about: &str, length: Option<u64>) -> std::io::Result<()> {
    let length = length.map_or_else(String::new, |length| {
        format!("Content-Length: {length}\r\n")
    });
    let head = format!(
        "HTTP/1.1 200 OK\r\n{about}{length}Cache-Control: no-store\r\n\
         Referrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\n\
         Connection: close\r\n\r\n"
    );
    to.write_all(head.as_bytes())
}

fn refuse(to: &mut impl Write, status: &str) {
    let head = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    // Whoever asked is gone if this fails.
    let _ = to.write_all(head.as_bytes());
}

/// The header that has a browser save the answer under `name`, with a form for old ones.
fn disposition(name: &str) -> String {
    let plain = |c: char| (c.is_ascii_graphic() && !matches!(c, '"' | '\\')) || c == ' ';
    let old: String = name
        .chars()
        .map(|c| if plain(c) { c } else { '_' })
        .collect();
    let new = uri::escape(name.as_bytes());
    format!("attachment; filename=\"{old}\"; filename*=UTF-8''{new}")
}

fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}
