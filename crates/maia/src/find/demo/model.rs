//! A stand-in for the model that search by meaning asks: words of one topic mean the same to it.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};

use maia_find::meaning::{Local, MODEL};

/// Numbers in a print of the real one.
const LONG: usize = 768;
const TOPICS: &[&[&str]] = &[
    &[
        "lamp",
        "lighthouse",
        "keeper",
        "wick",
        "light",
        "dark",
        "beacon",
    ],
    &[
        "cost", "costs", "budget", "price", "money", "expenses", "oil",
    ],
    &["book", "books", "reading", "novel", "library"],
];

/// Starts one that answers until the program ends, and says where.
pub fn start() -> Option<Local> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).ok()?;
    let port = listener.local_addr().ok()?.port();
    maia_base::work::start("a made-up model", move || {
        for stream in listener.incoming().flatten() {
            // One that hangs up in the middle asks again.
            let _ = answer(stream);
        }
    });
    Some(Local::at(port))
}

fn answer(stream: TcpStream) -> io::Result<()> {
    let mut from = BufReader::new(stream);
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        if from.read_line(&mut head)? == 0 {
            return Ok(());
        }
    }
    let length = head.lines().find_map(|line| {
        let (name, value) = line.split_once(": ")?;
        name.eq_ignore_ascii_case("content-length")
            .then(|| value.parse().ok())?
    });
    let mut body = vec![0; length.unwrap_or(0)];
    from.read_exact(&mut body)?;
    let answer = if head.contains(" /api/tags ") {
        format!("{{\"models\":[{{\"name\":\"{MODEL}\"}}]}}")
    } else {
        let prints: Vec<String> = inputs(&String::from_utf8_lossy(&body))
            .iter()
            .map(|text| print(text))
            .collect();
        format!("{{\"embeddings\":[{}]}}", prints.join(","))
    };
    write!(
        from.into_inner(),
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{answer}",
        answer.len()
    )
}

/// The texts in `"input":["…","…"]`. Which signs are escaped does not matter to the topics.
fn inputs(body: &str) -> Vec<String> {
    let Some((_, list)) = body.split_once("\"input\":[") else {
        return Vec::new();
    };
    let (mut texts, mut text, mut escaped) = (Vec::new(), None::<String>, false);
    for letter in list.chars() {
        match (&mut text, letter) {
            (None, ']') => break,
            (None, '"') => text = Some(String::new()),
            (None, _) => {}
            (Some(_), '"') if !escaped => texts.extend(text.take()),
            (Some(text), letter) => {
                text.push(if escaped { ' ' } else { letter });
                escaped = letter == '\\' && !escaped;
            }
        }
    }
    texts
}

fn print(text: &str) -> String {
    let mut print = vec![0.01_f32; LONG];
    let words = text.split(|letter: char| !letter.is_alphanumeric());
    for word in words.filter(|word| !word.is_empty()) {
        let word = word.to_lowercase();
        let topic = TOPICS.iter().position(|topic| topic.contains(&&*word));
        let place = topic.unwrap_or_else(|| {
            let hash = word.bytes().fold(5381_usize, |hash, byte| {
                hash.wrapping_mul(33) ^ usize::from(byte)
            });
            TOPICS.len() + hash % (LONG - TOPICS.len())
        });
        if let Some(number) = print.get_mut(place) {
            *number += if topic.is_some() { 3.0 } else { 0.4 };
        }
    }
    let numbers: Vec<String> = print.iter().map(|number| format!("{number:.3}")).collect();
    format!("[{}]", numbers.join(","))
}
