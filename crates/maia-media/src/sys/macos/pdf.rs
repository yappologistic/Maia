//! The pages of a PDF, by the kit that the system has for them. Its program for scripts reaches
//! that kit, and is shut in while it reads the file.

use std::path::{Path, PathBuf};
use std::time::Duration;

use maia_base::Sockets;
use maia_base::tool::{Answer, NOWHERE, Tools};
use maia_base::work::Cancel;

use crate::picture::{self, Picture};

pub(crate) const CAN: bool = true;

const SCRIPT: &str = include_str!("pdf.js");
/// How long a page may take, or finding out how many there are.
const PATIENCE: Duration = Duration::from_secs(20);
/// What a page may come to.
const MOST: usize = 64 << 20;

/// A PDF that can be opened.
#[derive(Debug)]
pub(crate) struct Pdf {
    path: PathBuf,
    pages: u32,
}

impl Pdf {
    pub(crate) fn open(path: &Path, tools: &Tools, cancel: &Cancel) -> Option<Self> {
        let said = run(path, &[], tools, cancel)?.text();
        Some(Self {
            path: path.to_owned(),
            pages: said.trim().strip_prefix("Pages: ")?.parse().ok()?,
        })
    }

    pub(crate) fn pages(&self) -> u32 {
        self.pages
    }

    pub(crate) fn draw(
        &self,
        page: u32,
        side: u32,
        tools: &Tools,
        cancel: &Cancel,
    ) -> Option<Picture> {
        let answer = run(&self.path, &[page, side], tools, cancel)?;
        picture::decode(&answer.out, side)
    }
}

fn run(path: &Path, numbers: &[u32], tools: &Tools, cancel: &Cancel) -> Option<Answer> {
    let tool = tools.tool("osascript").ok()?;
    let answer = tool
        .args(["-l", "JavaScript", "-e", SCRIPT])
        .arg(path)
        .args(numbers.iter().map(u32::to_string))
        .confined(NOWHERE, Sockets::None)
        .timeout(PATIENCE)
        .most_output(MOST)
        .cancel(cancel)
        .run();
    answer.ok().filter(Answer::ok)
}
