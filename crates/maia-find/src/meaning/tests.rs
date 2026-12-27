use super::*;
use crate::testing::{Tree, top, until};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::AtomicBool;

const TOPICS: [&[&str]; 4] = [
    &["refund", "receipt", "money", "government", "tax"],
    &["beach", "flight", "hotel", "travel", "summer"],
    &["pasta", "sauce", "kitchen", "cooking", "food"],
    &["puppy", "dog", "pet", "vet"],
];

/// Stands in for Ollama: words of one topic mean the same to its model.
struct Fake {
    local: Local,
    has_model: AtomicBool,
    /// Texts and pictures it was given.
    asked: Mutex<Vec<String>>,
    /// Says no to a request with this word in it.
    refuses: &'static str,
}

impl Fake {
    fn start(has_model: bool, refuses: &'static str) -> Arc<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let fake = Arc::new(Self {
            local: Local::at(listener.local_addr().unwrap().port()),
            has_model: has_model.into(),
            asked: Mutex::default(),
            refuses,
        });
        let theirs = Arc::clone(&fake);
        start("ollama", move || {
            for stream in listener.incoming().flatten() {
                // One that hangs up in the middle is no matter.
                let _ = theirs.answer(stream);
            }
        });
        fake
    }

    /// How many texts and pictures it was given since the last call, questions left out.
    fn count(&self) -> usize {
        let asked = std::mem::take(&mut *lock(&self.asked));
        asked
            .iter()
            .filter(|text| !text.contains("| query: "))
            .count()
    }

    fn answer(&self, stream: TcpStream) -> std::io::Result<()> {
        let mut from = BufReader::new(stream);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            if from.read_line(&mut head)? == 0 {
                return Ok(());
            }
        }
        let length = head.split_once("Content-Length: ").unwrap().1;
        let mut body = vec![0; length.lines().next().unwrap().parse().unwrap()];
        from.read_exact(&mut body)?;
        let mut stream = from.into_inner();
        let has_model = self.has_model.load(Relaxed);
        let (status, answer) = match head.split(' ').nth(1).unwrap() {
            "/api/tags" if has_model => (200, serde_json::json!({"models": [{"name": MODEL}]})),
            "/api/tags" => (200, serde_json::json!({"models": []})),
            "/api/pull" => {
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n"
                )?;
                for done in 1..=4 {
                    let line = format!("{{\"total\":300,\"completed\":{}}}\n", done * 75);
                    write!(stream, "{:x}\r\n{line}\r\n", line.len())?;
                }
                self.has_model.store(true, Relaxed);
                let line = "{\"status\":\"success\"}\n";
                return write!(stream, "{:x}\r\n{line}\r\n0\r\n\r\n", line.len());
            }
            _ if !has_model => (404, serde_json::json!({"error": "model not found"})),
            _ => {
                let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
                let input = body["input"].as_array().unwrap().iter();
                let texts: Vec<String> = input.map(text_of).collect();
                if texts
                    .iter()
                    .any(|text| !self.refuses.is_empty() && text.contains(self.refuses))
                {
                    (400, serde_json::json!({"error": "bad input"}))
                } else {
                    let prints: Vec<Vec<f32>> = texts.iter().map(|text| print(text)).collect();
                    lock(&self.asked).extend(texts);
                    (200, serde_json::json!({"embeddings": prints}))
                }
            }
        };
        let answer = answer.to_string();
        write!(
            stream,
            "HTTP/1.1 {status} X\r\nContent-Length: {}\r\n\r\n{answer}",
            answer.len()
        )
    }
}

/// A text as it is, a picture as what its bytes say.
fn text_of(input: &serde_json::Value) -> String {
    let Some(image) = input["image"].as_str() else {
        return input.as_str().unwrap().to_owned();
    };
    let value = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let letters: Vec<u8> = image.bytes().filter(|&c| c != b'=').map(value).collect();
    let bytes = letters.chunks(4).flat_map(|four| {
        let bits = (0..4).fold(0, |bits, at| {
            bits << 6 | u32::from(four.get(at).copied().unwrap_or(0))
        });
        let [_, bytes @ ..] = bits.to_be_bytes();
        bytes.into_iter().take(four.len() - 1).collect::<Vec<_>>()
    });
    String::from_utf8(bytes.collect()).unwrap()
}

fn print(text: &str) -> Vec<f32> {
    let text = text.rsplit(" | ").next().unwrap();
    let text = text
        .trim_start_matches("text: ")
        .trim_start_matches("query: ");
    let mut print = vec![0.01; 768];
    for word in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
    {
        let word = word.to_lowercase();
        if let Some(topic) = TOPICS.iter().position(|topic| topic.contains(&&*word)) {
            print[topic] += 3.0;
        } else {
            let place = word
                .bytes()
                .fold(5381_usize, |hash, c| hash.wrapping_mul(33) ^ usize::from(c));
            print[32 + place % 700] += 0.4;
        }
    }
    print
}

/// A "picture": its size and what is on it.
fn picture(size: u32, shows: &str) -> String {
    format!("{size}|{shows}|{}", " ".repeat(7000))
}

struct Bench {
    tree: Tree,
    fake: Arc<Fake>,
    battery: Arc<AtomicBool>,
}

impl Bench {
    fn new(fake: Arc<Fake>) -> Self {
        let tree = Tree::new();
        for (path, text) in [
            (
                "at/letter from the bank.txt",
                "Dear customer, your tax refund has been paid into your account. Keep this receipt.",
            ),
            (
                "at/summer.md",
                "# Plans\n\nTwo weeks at the beach, flight on Friday, hotel near the sea.",
            ),
            (
                "at/Notes/dinner.txt",
                "Pasta with tomato sauce: boil, stir, eat. A kitchen classic.",
            ),
        ] {
            tree.file(path, text);
        }
        tree.file("at/IMG_1.png", picture(640, "a puppy in the sand"));
        tree.file("at/Backup/IMG_1.png", picture(640, "a puppy in the sand"));
        tree.file("at/small.png", picture(64, "a button"));
        Self {
            tree,
            fake,
            battery: Arc::default(),
        }
    }

    fn start(&self, pictures: bool) -> Meaning {
        let shrink: Shrink = Arc::new(|path, side| {
            assert_eq!(side, 512);
            let text = std::fs::read_to_string(path).unwrap();
            let mut parts = text.split('|');
            let width = parts.next()?.parse().ok()?;
            let bytes = parts.next()?.as_bytes().to_vec();
            Some(Shrunk {
                bytes,
                width,
                height: 1,
            })
        });
        let battery = Arc::clone(&self.battery);
        let settings = Settings {
            folders: vec![self.tree.path("at")],
            pictures: pictures.then_some(shrink),
            on_battery: Arc::new(move || battery.load(Relaxed)),
            ollama: self.fake.local,
            index: self.tree.path("cache/meaning.idx"),
            home: self.tree.root().to_path_buf(),
            tools: Tools::stand_ins(self.tree.root()),
        };
        Meaning::start(settings, Wake::none())
    }

    fn ready(&self, pictures: bool) -> Meaning {
        let meaning = self.start(pictures);
        reach(&meaning, &Phase::Ready);
        meaning
    }
}

fn reach(meaning: &Meaning, phase: &Phase) {
    until(|| (meaning.phase() == *phase).then_some(()));
}

fn answer(meaning: &mut Meaning, question: &str) -> Vec<Hit> {
    meaning.ask(question, 10);
    until(|| meaning.answer()).hits.unwrap()
}

fn best(meaning: &mut Meaning, question: &str) -> String {
    let hits = answer(meaning, question);
    hits[0]
        .path
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned()
}

#[test]
fn files_are_found_by_what_they_are_about() {
    let bench = Bench::new(Fake::start(true, ""));
    let mut meaning = bench.ready(true);
    assert_eq!(meaning.index().files(), 5);
    assert_eq!(bench.fake.count(), 4, "the copy was not read by the model");
    assert!(meaning.can_answer());
    assert_eq!(
        best(&mut meaning, "money from the government"),
        "letter from the bank.txt"
    );
    assert_eq!(best(&mut meaning, "travel"), "summer.md");
    assert_eq!(best(&mut meaning, "photo of my dog"), "IMG_1.png");
    let hits = answer(&mut meaning, "food");
    assert!(hits[0].passage.starts_with("Pasta with tomato sauce"));
    let dogs = answer(&mut meaning, "photo of my dog");
    assert_eq!(dogs.iter().filter(|hit| is_picture(&hit.path)).count(), 1);
    // While one question is thought about only the last of the others waits.
    for question in ["food", "trav", "travel"] {
        meaning.ask(question, 10);
    }
    let two = [(); 2].map(|()| until(|| meaning.answer()).question);
    assert_eq!(two, ["food", "travel"]);
    meaning.ask("  ", 10);
    assert!(meaning.answer().is_none());
}

#[test]
fn only_what_changed_is_read_again() {
    let bench = Bench::new(Fake::start(true, ""));
    drop(bench.ready(true));
    assert_eq!(bench.fake.count(), 4);
    let saved = Index::load(&bench.tree.path("cache/meaning.idx"));
    assert_eq!(saved.files(), 5);
    bench.tree.file(
        "at/summer.md",
        "We changed our mind: a puppy instead. The dog needs a vet.",
    );
    std::fs::remove_file(bench.tree.path("at/Notes/dinner.txt")).unwrap();
    let mut meaning = bench.ready(true);
    assert_eq!(bench.fake.count(), 1);
    assert_eq!(meaning.index().files(), 4);
    assert_eq!(
        best(&mut meaning, "summer plans changed for a pet"),
        "summer.md"
    );
    // What was read is of no use without the model.
    bench.fake.has_model.store(false, Relaxed);
    meaning.look();
    reach(&meaning, &Phase::NoModel);
    assert!(!meaning.can_answer());
    bench.fake.has_model.store(true, Relaxed);
    drop(meaning);
    let meaning = bench.ready(false);
    assert_eq!(
        (meaning.index().files(), bench.fake.count()),
        (2, 0),
        "without pictures"
    );
}

#[test]
fn pictures_wait_for_power() {
    let bench = Bench::new(Fake::start(true, ""));
    bench.battery.store(true, Relaxed);
    let meaning = bench.ready(true);
    assert_eq!((meaning.index().files(), meaning.waiting()), (3, 3));
    bench.battery.store(false, Relaxed);
    meaning.look();
    until(|| (meaning.index().files() == 5 && meaning.waiting() == 0).then_some(()));
}

#[test]
fn the_model_comes_only_when_it_is_wanted() {
    let bench = Bench::new(Fake::start(false, ""));
    let mut meaning = bench.start(true);
    reach(&meaning, &Phase::NoModel);
    assert!(!meaning.can_answer());
    meaning.ask("food", 10);
    assert_eq!(
        until(|| meaning.answer()).hits,
        Err("model not found".into())
    );
    std::thread::sleep(Duration::from_millis(50));
    assert!(!bench.fake.has_model.load(Relaxed));
    meaning.fetch();
    reach(&meaning, &Phase::Ready);
    assert_eq!(meaning.index().files(), 5);
}

#[test]
fn the_download_tells_how_far_it_is() {
    let fake = Fake::start(false, "");
    let mut told = Vec::new();
    ollama::fetch(fake.local, &Cancel::new(), |done, all| {
        told.push((done, all));
    })
    .unwrap();
    assert_eq!(told, [(75, 300), (150, 300), (225, 300), (300, 300)]);
}

#[test]
fn what_the_model_refuses_spoils_nothing_else() {
    let bench = Bench::new(Fake::start(true, "tomato"));
    let meaning = bench.ready(true);
    assert_eq!(meaning.index().files(), 4);
    assert_eq!(bench.fake.count(), 3);
    // Nor is it tried again and again.
    bench.tree.file(
        "at/new.txt",
        "Something else about the beach and a flight to the sun, with friends.",
    );
    meaning.look();
    until(|| (meaning.index().files() == 5).then_some(()));
    assert_eq!(bench.fake.count(), 1);
}

#[test]
fn pictures_of_the_same_name_and_size_may_differ() {
    let bench = Bench::new(Fake::start(true, ""));
    bench
        .tree
        .file("at/Backup/IMG_1.png", picture(640, "a pasta on the sand"));
    let mut meaning = bench.ready(true);
    assert_eq!(bench.fake.count(), 5);
    let hits = answer(&mut meaning, "photo of food");
    assert!(
        hits.iter()
            .any(|hit| hit.path.ends_with("Backup/IMG_1.png"))
    );
}

#[test]
fn without_ollama_it_says_so_and_goes_at_once() {
    let gone = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let fake = Fake {
        local: Local::at(gone),
        has_model: false.into(),
        asked: Mutex::default(),
        refuses: "",
    };
    let bench = Bench::new(Arc::new(fake));
    let mut meaning = bench.start(true);
    reach(&meaning, &Phase::NotRunning);
    meaning.ask("food", 3);
    assert_eq!(
        until(|| meaning.answer()).hits,
        Err("Ollama isn't running".into())
    );
    let shared = Arc::downgrade(&meaning.shared);
    drop(meaning);
    until(|| (shared.strong_count() == 0).then_some(()));
}

#[test]
fn folders_are_read_from_a_list() {
    let top = PathBuf::from(top());
    let (home, notes) = (top.join("home"), top.join("notes"));
    let list = format!(" ~/Documents , {},, here ", notes.display());
    assert_eq!(folders(&list, &home), [home.join("Documents"), notes]);
}

#[test]
fn a_question_that_is_lost_does_not_hold_up_the_next() {
    let bench = Bench::new(Fake::start(true, ""));
    let mut meaning = bench.ready(true);
    // Its thread is gone without a word.
    meaning.asked = Some(Asked {
        question: "lost".into(),
        answer: channel().1,
        _stop: CancelOnDrop::default(),
    });
    meaning.ask("food", 10);
    let lost = until(|| meaning.answer());
    assert!(lost.question == "lost" && lost.hits.is_err());
    assert!(until(|| meaning.answer()).hits.is_ok());
}
