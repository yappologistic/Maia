//! The preview of a book: its cover, and its chapters as one text.

use std::path::{Path, PathBuf};

use maia_media::books::Book as Read;
use maia_media::preview::{Answer, Later};
use maia_text::markdown;
use rune::{El, KeyEvent, Tx};

use super::page::{Front, Page};
use super::show::{Place, Show};
use super::wait::{Wait, said};
use crate::app::App;
use crate::panels::Id;
use crate::popup::Lines;

/// A book.
pub struct Book {
    path: PathBuf,
    coming: Option<Later<Result<Read, String>>>,
    wait: Wait,
    page: Option<Page>,
    wrong: String,
}

impl Book {
    /// Of the file at `path`, which is being read.
    pub fn new(coming: Later<Result<Read, String>>, path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            coming: Some(coming),
            wait: Wait::new(),
            page: None,
            wrong: String::new(),
        }
    }

    fn take(&mut self) -> bool {
        let Some(coming) = &mut self.coming else {
            return false;
        };
        match coming.get() {
            Answer::Waiting => return false,
            Answer::Lost => "This book cannot be read".clone_into(&mut self.wrong),
            Answer::Ready(Err(why)) => self.wrong.clone_from(why),
            Answer::Ready(Ok(book)) => {
                let cover = book.cover.as_ref();
                let front = Front {
                    title: book.title.clone(),
                    author: book.author.clone(),
                    cover: cover.map(|cover| (maia_media::number(), cover.pixels.clone())),
                };
                let text = markdown::Page::read(&book.text, None);
                self.page = Some(Page::of_book(front, text, &self.path));
            }
        }
        self.coming = None;
        true
    }
}

impl Show for Book {
    fn view(&self, app: &App, at: Place) -> El {
        match &self.page {
            Some(page) => page.view(app, at),
            None if self.coming.is_some() => self.wait.el(app, at.size, ""),
            None => said(app, at.size, &self.wrong),
        }
    }

    fn bar(&self, app: &App, at: Place) -> Vec<El> {
        let page = self.page.as_ref();
        page.map(|page| page.bar(app, at)).unwrap_or_default()
    }

    fn has_letters(&self) -> bool {
        true
    }

    fn menu(&self, app: &App, _: Id, lines: &mut Lines) {
        super::text::text_sizes(app, lines);
    }

    fn key(&mut self, app: &mut App, at: Id, event: &KeyEvent, tx: &mut Tx) -> bool {
        let page = self.page.as_mut();
        page.is_some_and(|page| page.key(app, at, event, tx))
    }

    fn poll(&mut self, app: &mut App, at: Id) -> bool {
        if self.coming.is_some() {
            return self.take() || self.wait.poll(app, at);
        }
        self.page.as_mut().is_some_and(|page| page.poll(app, at))
    }

    fn parts(&self) -> Vec<&dyn Show> {
        self.page.iter().map(|page| page as &dyn Show).collect()
    }

    fn parts_mut(&mut self) -> Vec<&mut dyn Show> {
        let page = self.page.as_mut();
        page.map(|page| page as &mut dyn Show).into_iter().collect()
    }

    #[cfg(any(test, feature = "pictures"))]
    fn is_busy(&mut self) -> bool {
        self.coming.is_some()
    }
}
