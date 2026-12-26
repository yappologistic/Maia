//! Files turned into other formats. The originals stay as they are.

#[cfg(test)]
mod tests;

use std::path::PathBuf;

use maia_ops::Task;
use maia_ops::convert::{Conversion, Kind, Target, offered};
use rune::Tx;

use crate::app::App;
use crate::ask::Name;

impl App {
    /// Makes files of the kind `to` from the files that are chosen.
    pub(super) fn convert(&mut self, to: Target, tx: &mut Tx) {
        let Some(sources) = self.files_on_disk("Choose the files to convert first") else {
            return;
        };
        let can = offered(&sources, &self.engines.around.tools);
        if !can.contains(&to) {
            return self.notices.say(why_not(&sources, to, &can));
        }
        if !to.is_one_of_all() {
            return self.start_conversion(sources, to, None);
        }
        let first = to.name_for(&sources).to_string_lossy().into_owned();
        let about = match to {
            Target::MergedPdf => "The pages come in the order of the list. The PDFs stay.",
            _ => "Each picture gets a page. The pictures stay.",
        };
        let ask = Name::new(to.question(), &first, "Make PDF", move |app, typed, _| {
            let name = Target::named(typed)?;
            app.start_conversion(sources.clone(), to, Some(name));
            Ok(())
        });
        ask.about(about).of_file().open(self, tx);
    }

    fn start_conversion(
        &mut self,
        sources: Vec<PathBuf>,
        to: Target,
        name: Option<std::ffi::OsString>,
    ) {
        let conversion = Conversion { sources, to, name };
        self.start(Task::Convert(conversion), None);
    }
}

/// Why the files cannot become `to`, when they can become `can`.
fn why_not(sources: &[PathBuf], to: Target, can: &[Target]) -> String {
    let kind = Kind::of_all(sources.iter().map(PathBuf::as_path));
    match (to, kind) {
        (_, None) => "Choose files of one kind".into(),
        (Target::MergedPdf, Some(Kind::Pdf)) if sources.len() < 2 => {
            "Choose two PDFs or more to merge them".into()
        }
        (Target::Pages, Some(Kind::Pdf)) if sources.len() > 1 => {
            "Choose one PDF to split it".into()
        }
        (_, Some(kind)) if kind != to.from() => "These files cannot become that".into(),
        // The program is there, as it can do others.
        (_, Some(_)) if !can.is_empty() => "They are that already".into(),
        (_, Some(kind)) => kind.needs().into(),
    }
}
