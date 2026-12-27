use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::tool::Tools;
use maia_base::work::Cancel;

use super::probe::parse_probe;
use super::*;
use crate::testing::{Folder, is_running, shell, wait};

#[test]
fn a_probe_reads_what_ffprobe_says() {
    let film = br#"streams.stream.0.codec_name="h264"
streams.stream.0.codec_type="video"
streams.stream.0.width=1920
streams.stream.0.height=1080
streams.stream.0.disposition.attached_pic=0
streams.stream.0.side_data_list.side_data.0.rotation=-90
streams.stream.1.codec_name="aac"
streams.stream.1.codec_type="audio"
format.duration="12.500000"
format.tags.TITLE="A \"b\" = c\\d"
format.tags.creation_time="2024-05-01T10:00:05.000000Z"
"#;
    let film = parse_probe(film).unwrap();
    assert_eq!(film.video, Some([1080, 1920]), "held upright");
    assert_eq!(
        (film.codec.as_str(), film.audio_codec.as_str()),
        ("h264", "aac")
    );
    assert_eq!(film.title.as_deref(), Some("A \"b\" = c\\d"));
    assert_eq!(film.created, Some(1_714_557_605));
    assert!((film.duration - 12.5).abs() < 1e-9 && film.audio);

    // The cover of an album is no film.
    let music = br#"streams.stream.0.codec_name="mjpeg"
streams.stream.0.codec_type="video"
streams.stream.0.width=600
streams.stream.0.height=600
streams.stream.0.disposition.attached_pic=1
streams.stream.1.codec_name="mp3"
streams.stream.1.codec_type="audio"
format.duration="nan"
format.tags.artist=" "
format.tags.creation_time="1904-01-01T00:00:00Z"
"#;
    let music = parse_probe(music).unwrap();
    assert_eq!((music.video, music.codec.as_str()), (None, "mp3"));
    assert_eq!((music.artist, music.created), (None, None));
    assert!(music.duration.abs() < 1e-9);
    assert_eq!(parse_probe(b"format.duration=\"1\"\n"), None);
}

#[test]
fn a_page_of_a_pdf_comes_from_poppler() {
    let folder = Folder::new();
    folder.program(
        "pdfinfo",
        "[ \"$1\" = -- ] && printf 'Title: x\\nPages:          12\\n'",
    );
    let expected = "-f 3 -l 3 -singlefile -scale-to 100 --";
    folder.program(
        "pdftoppm",
        &format!("[ \"$1 $2 $3 $4 $5 $6 $7 $8\" = '{expected}' ] && printf 'P6 2 1 255 abcdef'"),
    );
    let tools = Tools::stand_ins(&folder.join("bin"));
    let path = Path::new("/a.pdf");
    let cancel = Cancel::new();
    let pdf = Pdf::open(path, &tools, &cancel).unwrap();
    assert_eq!(pdf.pages(), 12);
    let page = pdf.draw(3, 100, &tools, &cancel).unwrap();
    assert_eq!(page.size, [2, 1]);
    assert_eq!(page.pixels.at(1, 0), [b'd', b'e', b'f', 255]);
    assert_eq!(pdf.draw(4, 100, &tools, &cancel), None);
}

/// Programs that play: each notes how it was started, that it runs, and what goes wrong in it. The
/// film has pictures of 2 × 2 that count up, one in a hundredth of a second.
fn programs(folder: &Folder, frames: u32) -> Tools {
    let log = shell(&folder.join("log"));
    let notes = format!("exec 2>> {log}.notes; echo \"${{0##*/}} $$ $*\" >&2\n");
    folder.program(
        "ffmpeg",
        &format!(
            "{notes}case \"$*\" in *\" -vn \"*) echo \"samples $*\" >> {log}.read; echo samples; exec sleep 30;; esac
echo \"ffmpeg $*\" >> {log}; echo $$ >> {log}.film
n=0; while [ $n -lt {frames} ]; do printf \"\\\\$(printf %03o $n)bcdefghijklmnop\"
n=$((n+1)); sleep 0.01; done"
        ),
    );
    folder.program(
        "ffplay",
        &format!(
            "{notes}read sent; echo \"ffplay $* < $sent\" >> {log}; echo $$ >> {log}.sound; exec sleep 30"
        ),
    );
    Tools::stand_ins(&folder.join("bin"))
}

fn film(duration: f64) -> Probe {
    Probe {
        duration,
        video: Some([3, 3]),
        audio: true,
        ..Probe::default()
    }
}

fn lines(folder: &Folder, name: &str) -> Vec<String> {
    let text = fs::read_to_string(folder.join(name)).unwrap_or_default();
    text.lines().map(str::to_owned).collect()
}

/// Waits until `found` has something. When that never comes, all that is known is said.
fn until<T>(
    what: &str,
    folder: &Folder,
    player: &mut Player,
    mut found: impl FnMut(&mut Player) -> Option<T>,
) -> T {
    let begun = Instant::now();
    loop {
        if let Some(value) = found(player) {
            return value;
        }
        if begun.elapsed() > Duration::from_secs(20) {
            let noted = lines(folder, "log.notes");
            let [film, sound] = ["log.film", "log.sound"].map(|log| {
                let all = lines(folder, log).into_iter();
                all.map(|it| (is_running(&it), it)).collect::<Vec<_>>()
            });
            panic!("never: {what}\n{noted:#?}\nfilm {film:?}, sound {sound:?}\n{player:#?}");
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Whether the program that wrote its number last is still there.
fn runs(folder: &Folder, name: &str) -> bool {
    let number = lines(folder, name).pop();
    number.is_some_and(|number| is_running(&number))
}

#[test]
fn a_film_plays_and_leaves_nothing_running() {
    let folder = Folder::new();
    let tools = programs(&folder, 250);
    let path = folder.file("a film.mp4", "film");
    let mut player = Player::new(&path, &film(100.0), 1280, &tools, Wake::none());
    assert_eq!(player.size(), Some([2, 2]));
    player.seek(5.0);
    assert!(!player.is_playing() && player.frame().is_none());
    player.play();
    let first = wait(|| player.frame());
    assert_eq!(first.at(1, 0), *b"efgh");
    let later = wait(|| {
        player
            .frame()
            .filter(|later| later.at(0, 0)[0] > first.at(0, 0)[0] + 2)
    });
    assert_eq!(later.size(), [2, 2]);
    // While the interface is busy, the pictures it will never show are not collected.
    std::thread::sleep(Duration::from_millis(200));
    assert!(player.waiting() <= 2, "{}", player.waiting());
    assert!(player.position() > 5.0 && player.position() < 60.0);
    wait(|| runs(&folder, "log.sound").then_some(()));
    let mut log = lines(&folder, "log");
    log.sort();
    let address = format!("file:{}", path.display());
    assert_eq!(
        log[0],
        format!(
            "ffmpeg -nostdin -loglevel error -ss 5.000 -re -i {address} -an -vf scale=2:2 -f rawvideo -pix_fmt rgba -"
        )
    );
    assert_eq!(
        log[1],
        "ffplay -nodisp -autoexit -loglevel error -probesize 32 -analyzeduration 0 \
         -f wav -acodec pcm_s16le -i - < samples",
        "the one that reaches the desktop does not read the file"
    );
    assert_eq!(
        lines(&folder, "log.read"),
        [format!(
            "samples -nostdin -loglevel error -ss 5.000 -i {address} -vn -ac 2 -c:a pcm_s16le -f wav -"
        )]
    );
    // Without sound the pictures go on.
    player.set_muted(true);
    wait(|| (!runs(&folder, "log.sound")).then_some(()));
    assert!(runs(&folder, "log.film") && lines(&folder, "log.film").len() == 1);
    player.pause();
    wait(|| (!runs(&folder, "log.film")).then_some(()));
    let at = player.position();
    std::thread::sleep(Duration::from_millis(30));
    assert!((player.position() - at).abs() < 1e-9 && player.frame().is_none());
}

#[test]
fn a_film_nobody_looks_at_is_not_decoded() {
    let folder = Folder::new();
    let tools = programs(&folder, 100_000);
    let path = folder.file("film.mp4", "film");
    let mut player = Player::new(&path, &film(1000.0), 1280, &tools, Wake::none());
    player.play();
    until("a picture", &folder, &mut player, Player::frame);
    let begun = Instant::now();
    until("the film ends", &folder, &mut player, |_| {
        (!runs(&folder, "log.film")).then_some(())
    });
    assert!(begun.elapsed() >= UNSEEN_FOR);
    // The sound goes on. Its program may take longer to start than the film was looked at.
    until("the sound goes on", &folder, &mut player, |_| {
        runs(&folder, "log.sound").then_some(())
    });
    assert!(player.is_playing());
    // Looked at again, it goes on where it is by now.
    until("a picture again", &folder, &mut player, Player::frame);
    let started = lines(&folder, "log");
    let from = started.last().unwrap().split_whitespace().nth(5).unwrap();
    assert!(from.parse::<f64>().unwrap() >= 1.0, "{from}");
}

const UNSEEN_FOR: Duration = Duration::from_millis(900);

#[test]
fn a_film_stops_at_its_end_and_plays_again_from_the_start() {
    let folder = Folder::new();
    let tools = programs(&folder, 5);
    let path = folder.file("film.mp4", "film");
    for duration in [0.3, 0.0] {
        let mut player = Player::new(&path, &film(duration), 1280, &tools, Wake::none());
        player.play();
        wait(|| {
            player.frame();
            (!player.is_playing()).then_some(())
        });
        wait(|| (!runs(&folder, "log.sound")).then_some(()));
        if duration > 0.0 {
            assert!((player.position() - duration).abs() < 0.2);
            player.play();
            assert!(player.position() < 0.2);
        }
    }
}

/// Two pages of 200 × 100: one whose left half is red, and one that lies on its side.
fn two_pages() -> Vec<u8> {
    let red = "1 0 0 rg 0 0 100 100 re f";
    let parts = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /MediaBox [0 0 200 100] >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /Resources << >> /Contents 5 0 R >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /Resources << >> /Contents 5 0 R /Rotate 90 >>".to_owned(),
        format!("<< /Length {} >>\nstream\n{red}\nendstream", red.len()),
    ];
    let mut file = "%PDF-1.4\n".to_owned();
    let mut places = "0000000000 65535 f \n".to_owned();
    for (number, part) in (1..).zip(&parts) {
        writeln!(places, "{:010} 00000 n ", file.len()).unwrap();
        write!(file, "{number} 0 obj\n{part}\nendobj\n").unwrap();
    }
    let table = file.len();
    write!(
        file,
        "xref\n0 6\n{places}trailer\n<< /Size 6 /Root 1 0 R >>\n"
    )
    .unwrap();
    write!(file, "startxref\n{table}\n%%EOF\n").unwrap();
    file.into_bytes()
}

/// Runs only where something draws pages. Where Windows is only played, nothing does.
#[test]
fn pages_are_drawn_as_they_are() {
    let (tools, cancel) = (Tools::system(), Cancel::new());
    if maia_testkit::is_played() {
        return;
    }
    let folder = Folder::new();
    let path = folder.file("two pages.pdf", two_pages());
    let opened = Pdf::open(&path, &tools, &cancel);
    let Some(pdf) = maia_testkit::found("a program that draws pages", opened) else {
        // Without Poppler, or with one that does not run when it is shut in.
        assert!(!Pdf::can(&Tools::stand_ins(&folder)));
        return;
    };
    assert_eq!(pdf.pages(), 2);
    let is_red = |[red, green, blue, _]: [u8; 4]| red > 200 && green < 70 && blue < 70;
    let first = pdf.draw(1, 400, &tools, &cancel).unwrap().pixels;
    assert_eq!(first.size(), [400, 200]);
    assert!(is_red(first.at(20, 20)) && is_red(first.at(20, 180)));
    assert_eq!(first.at(380, 100), [255; 4], "paper is white");
    let turned = pdf.draw(2, 400, &tools, &cancel).unwrap().pixels;
    assert_eq!(turned.size(), [200, 400]);
    assert!(is_red(turned.at(100, 20)) && !is_red(turned.at(100, 380)));
    assert!(pdf.draw(3, 400, &tools, &cancel).is_none());
    // It is not held open.
    fs::rename(&path, folder.join("moved.pdf")).unwrap();
}
