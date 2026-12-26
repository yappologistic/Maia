//! The tags of music files: what they are called, whose they are, and their cover.

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use maia_base::say;
use maia_base::the_bin;
use maia_base::work::Cancel;
use maia_ops::Task;
use maia_ops::music::{self, Changes, Cover, Tag, Tags};
use maia_ui::{
    Button, Dialog as Sheet, Kind, Segments, TextField, icons, line, spinner, style, words,
};
use rune::{Cx, El, TextEdit, Tx};

use super::common::{labelled, name, what};
use crate::app::App;
use crate::dialog::{Dialog, News, edit_in};

/// The width of what the fields are called.
const SIDE: f32 = 84.0;

/// The dialog.
struct Music {
    files: Vec<PathBuf>,
    /// A picture that was chosen with them.
    picture: Option<PathBuf>,
    /// What the files have, or why that cannot be read.
    have: Option<Result<Vec<Tags>, String>>,
    reading: Receiver<Result<Vec<Tags>, String>>,
    cancel: Cancel,
    fields: Vec<Field>,
    cover: Cover,
    /// Takes what is typed into a field that is gone.
    spare: TextEdit,
}

/// One tag. Untouched, it leaves every file its own.
struct Field {
    tag: Tag,
    edit: TextEdit,
    touched: bool,
}

impl Drop for Music {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Music {
    fn known(&self) -> &[Tags] {
        match &self.have {
            Some(Ok(tags)) => tags,
            _ => &[],
        }
    }

    fn changes(&self) -> Changes {
        let typed: Vec<(Tag, Option<String>)> = self
            .fields
            .iter()
            .map(|it| (it.tag, it.touched.then(|| it.edit.text.clone())))
            .collect();
        Changes {
            tags: music::changes(self.known(), &typed),
            cover: self.cover.clone(),
        }
    }

    fn field(&self, app: &App, at: usize) -> Option<El> {
        let look = &app.look;
        let field = self.fields.get(at)?;
        let differ = !field.touched && music::shared(self.known(), field.tag).is_none();
        let shown = TextField::new(look, format!("music/{at}"), &field.edit, field.tag.label())
            .hint(if differ { "Several" } else { "" })
            .el(
                move |app: &mut App| {
                    edit_in(app, |it: &mut Self| match it.fields.get_mut(at) {
                        Some(field) => &mut field.edit,
                        None => &mut it.spare,
                    })
                },
                move |app: &mut App, _: &mut Tx| {
                    app.in_dialog(|it: &mut Self, _| {
                        if let Some(field) = it.fields.get_mut(at) {
                            field.touched = true;
                        }
                        News::Some
                    });
                },
                |app: &mut App, _: &mut Tx| save(app),
            );
        Some(labelled(look, field.tag.label(), SIDE, shown))
    }

    /// What becomes of the cover, where the files can hold one.
    fn cover_row(&self, app: &App) -> Option<El> {
        if !self.files.iter().any(|file| music::holds_cover(file)) {
            return None;
        }
        let mut choices = vec![(Cover::Keep, "Keep".to_owned())];
        if let Some(picture) = &self.picture {
            choices.push((
                Cover::Set(picture.clone()),
                format!("Use {}", name(picture)),
            ));
        }
        choices.push((Cover::Remove, "Remove".to_owned()));
        let at = choices.iter().position(|(cover, _)| *cover == self.cover);
        let (covers, names): (Vec<Cover>, Vec<String>) = choices.into_iter().unzip();
        let choice = Segments::new(&app.look, "music/cover", "Cover", names, at.unwrap_or(0)).el(
            move |app: &mut App, at, _: &mut Tx| {
                if let (Some(it), Some(cover)) = (app.dialog_as::<Self>(), covers.get(at)) {
                    it.cover = cover.clone();
                }
            },
        );
        let row = rune::row().child(choice);
        Some(labelled(&app.look, "Cover", SIDE, row))
    }
}

fn save(app: &mut App) {
    app.in_dialog(|it: &mut Music, app| {
        let changes = it.changes();
        if changes.is_empty() {
            return News::Some;
        }
        let files = it.files.clone();
        let done = format!("Saved the tags of {}", what(&files));
        app.start(Task::MusicTags { files, changes }, Some(done));
        News::Close
    });
}

impl Dialog for Music {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let c = &look.colors;
        let about = match self.files.as_slice() {
            [one] => name(one),
            many => {
                let files = say::count(many.len(), "file", "files");
                format!("{files}. What you leave alone stays as it is in each.")
            }
        };
        let body = match &self.have {
            None => vec![
                rune::row()
                    .w_full()
                    .h(120.0)
                    .center()
                    .child(spinner(look, 20.0, c.faint)),
            ],
            Some(Err(why)) => vec![words(why.clone(), style::TEXT, c.danger)],
            Some(Ok(_)) => {
                let fields = (0..self.fields.len()).filter_map(|at| self.field(app, at));
                fields.chain(self.cover_row(app)).collect()
            }
        };
        let note = (!self.changes().is_empty()).then(|| {
            line(
                concat!("The files as they were go to ", the_bin!()),
                style::META,
                c.quiet,
            )
        });
        let note = note.unwrap_or_else(rune::el).grow(1.0).shrink().min_w(0.0);
        Sheet::new(look, "music", "Music Tags")
            .icon(&icons::MUSIC)
            .about(about)
            .width(520.0)
            .body(body)
            .foot([
                note,
                Button::new(look, "music/no", "Cancel")
                    .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                    .el(),
                Button::new(look, "music/yes", "Save")
                    .kind(Kind::Main)
                    .off(self.changes().is_empty())
                    .on_press(|app: &mut App, _: &mut Tx| save(app))
                    .el(),
            ])
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn poll(&mut self, _: &mut App, tx: &mut Tx) -> News {
        if self.have.is_some() {
            return News::None;
        }
        let Ok(have) = self.reading.try_recv() else {
            return News::None;
        };
        self.have = Some(have);
        let known = self.known().to_vec();
        for field in &mut self.fields {
            let now = music::shared(&known, field.tag).unwrap_or_default();
            field.edit = TextEdit::new(now);
        }
        tx.instant();
        tx.focus_when_shown("music/0", false);
        News::Some
    }

    #[cfg(test)]
    fn is_busy(&self) -> bool {
        self.have.is_none()
    }
}

impl App {
    /// Shows the tags of the music that is chosen.
    pub(super) fn edit_music(&mut self) {
        let Some(paths) = self.files_on_disk("Choose music files first") else {
            return;
        };
        let tools = self.engines.around.tools.clone();
        let chosen = music::editable(paths.iter().map(PathBuf::as_path), &tools);
        let (files, picture) = match chosen {
            Ok(chosen) => chosen,
            Err(why) => return self.notices.say(why),
        };
        let (read, cancel) = (files.clone(), Cancel::new());
        let stop = cancel.clone();
        let reading = self.engines.long_errand(move || {
            let all = music::read_all(&read, &tools, &stop);
            let each = all.into_iter().zip(&read).map(|(tags, path)| {
                tags.map_err(|why| format!("Cannot read the tags of {}: {why}", name(path)))
            });
            each.collect()
        });
        let fields = Tag::ALL.map(|tag| Field {
            tag,
            edit: TextEdit::default(),
            touched: false,
        });
        self.show(Music {
            cover: picture.clone().map_or(Cover::Keep, Cover::Set),
            files,
            picture,
            have: None,
            reading,
            cancel,
            fields: fields.into(),
            spare: TextEdit::default(),
        });
    }
}
