//! What is asked of Ollama: whether it runs and has the model, to fetch the model, and the
//! fingerprints of texts and pictures.

use std::time::Duration;

use maia_base::work::Cancel;
use serde::{Deserialize, Serialize};

use super::http::{Local, Trouble};

/// Google's `EmbeddingGemma` 2, in Google's own build. Texts and pictures have one space of
/// meaning in it, it knows many languages, and it is made for searching one's own files.
pub const MODEL: &str = "hf.co/ggml-org/embeddinggemma-2-GGUF:Q8_0";
/// The numbers of a fingerprint: all that the model gives. Fewer would tell things apart worse.
pub(super) const DIMS: usize = 768;

/// Threads Ollama may use for this. It takes every core otherwise, and this is work for the
/// background.
const THREADS: u32 = 4;
/// It goes from memory this long after the last request.
const KEEP: &str = "2m";

/// How long it may take to say what it has, to say a word of a download, and to load the model
/// and work on a batch.
const STATUS: Duration = Duration::from_secs(5);
const DOWNLOAD: Duration = Duration::from_secs(120);
const WORK: Duration = Duration::from_secs(180);

/// What Ollama says of itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Status {
    Absent,
    NoModel,
    Ready,
}

pub(super) fn status(local: Local, cancel: &Cancel) -> Status {
    #[derive(Deserialize)]
    struct Tags {
        #[serde(default)]
        models: Vec<Model>,
    }
    #[derive(Deserialize)]
    struct Model {
        name: String,
    }
    let answer = local.ask("GET", "/api/tags", b"", STATUS, cancel);
    match answer.and_then(|answer| answer.json(cancel)) {
        Ok(Tags { models }) => {
            let has = |model: &Model| model.name.eq_ignore_ascii_case(MODEL);
            if models.iter().any(has) {
                Status::Ready
            } else {
                Status::NoModel
            }
        }
        Err(_) => Status::Absent,
    }
}

/// Fetches the model and tells how many of how many bytes there are.
pub(super) fn fetch(
    local: Local,
    cancel: &Cancel,
    mut tell: impl FnMut(u64, u64),
) -> Result<(), Trouble> {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct News {
        error: Option<String>,
        status: Option<String>,
        completed: Option<u64>,
        total: Option<u64>,
    }
    let body = to_json(&serde_json::json!({ "model": MODEL }))?;
    let answer = local.ask("POST", "/api/pull", &body, DOWNLOAD, cancel)?;
    let mut end = Err(Trouble::Broken("The download stopped".into()));
    answer.lines(cancel, |line| {
        let news: News = serde_json::from_str(line).unwrap_or_default();
        if let Some(error) = news.error {
            end = Err(Trouble::Refused(error));
            return false;
        }
        if let (Some(done), Some(all)) = (news.completed, news.total) {
            tell(done, all);
        }
        if news.status.as_deref() == Some("success") {
            end = Ok(());
        }
        end.is_err()
    })?;
    end
}

/// Something to be given a fingerprint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub(super) enum Input {
    Text(String),
    Picture { image: String },
}

impl Input {
    /// A picture, from the bytes of a PNG or JPEG file.
    pub(super) fn picture(bytes: &[u8]) -> Self {
        Self::Picture {
            image: base64(bytes),
        }
    }
}

/// The fingerprints of `inputs`, in order. Their lengths mean nothing.
pub(super) fn fingerprints(
    local: Local,
    inputs: &[Input],
    cancel: &Cancel,
) -> Result<Vec<Vec<f32>>, Trouble> {
    #[derive(Deserialize)]
    struct Answer {
        embeddings: Vec<Vec<f32>>,
    }
    let body = to_json(&serde_json::json!({
        "model": MODEL,
        "input": inputs,
        "truncate": true,
        "keep_alive": KEEP,
        "options": { "num_thread": THREADS },
    }))?;
    let answer = local.ask("POST", "/api/embed", &body, WORK, cancel)?;
    let Answer { mut embeddings } = answer.json(cancel)?;
    let right = |one: &Vec<f32>| one.len() >= DIMS && one.iter().all(|x| x.is_finite());
    if embeddings.len() != inputs.len() || !embeddings.iter().all(right) {
        let why = "Ollama gave fingerprints of the wrong shape";
        return Err(Trouble::Broken(why.into()));
    }
    for one in &mut embeddings {
        one.truncate(DIMS);
    }
    Ok(embeddings)
}

fn to_json(value: &impl Serialize) -> Result<Vec<u8>, Trouble> {
    serde_json::to_vec(value).map_err(|error| Trouble::Broken(error.to_string()))
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let byte = |at: usize| u32::from(three.get(at).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for place in 0..4 {
            let letter = LETTERS.get((bits >> (18 - 6 * place) & 63) as usize);
            let is_there = place <= three.len();
            out.push(
                letter
                    .filter(|_| is_there)
                    .map_or('=', |&letter| letter.into()),
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_sent_as_base64() {
        let of = |text: &str| base64(text.as_bytes());
        assert_eq!(
            ["", "f", "fo", "foo", "foob"].map(of),
            ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg=="]
        );
        assert_eq!(base64(&[0xfb, 0xff, 0xfe]), "+//+");
        let inputs = [Input::Text("a".into()), Input::picture(b"f")];
        let sent = serde_json::to_string(&inputs).unwrap();
        assert_eq!(sent, r#"["a",{"image":"Zg=="}]"#);
    }
}
