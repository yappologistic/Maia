//! How a program that Maia uses, and that is not there, is installed on this computer.

use maia_desktop::needs::Family;
use maia_ui::{Button, Dialog as Sheet, Kind, icons, style, words};
use rune::{Cx, El, Tx};

use crate::app::App;
use crate::dialog::Dialog;

/// Says how `program` comes to be here.
struct Missing {
    program: &'static str,
    /// The command for this system, when its packages are known.
    command: Option<String>,
}

impl App {
    /// Shows how `program` is installed.
    pub fn show_missing(&mut self, program: &'static str) {
        let system = self.engines.around.system.clone();
        self.later(
            move || Family::of_system(&system).command(program),
            move |app, command, _| app.show_next(Missing { program, command }),
        );
    }
}

fn copy(app: &mut App, tx: &mut Tx) {
    let known = app.dialog_as::<Missing>().map(|it| it.command.take());
    if let Some(command) = known.flatten() {
        app.close_dialog();
        app.copy_words(command, "the command", tx);
    }
}

impl Dialog for Missing {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let c = &look.colors;
        let about = if self.command.is_some() {
            "Run this in a terminal, then try again.".to_owned()
        } else {
            let program = self.program;
            format!("Install {program} the way your system installs programs, then try again.")
        };
        let command = self.command.clone().map(|command| {
            rune::row()
                .w_full()
                .px(12.0)
                .py(10.0)
                .radius(look.corner(style::CONTROL))
                .fill(c.field)
                .child(words(command, style::CODE, c.ink).selectable(true))
        });
        let close = Button::new(look, "missing/close", "Close")
            .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
            .el();
        let copy = self.command.is_some().then(|| {
            Button::new(look, "missing/copy", "Copy")
                .kind(Kind::Main)
                .icon(&icons::COPY)
                .on_press(copy)
                .el()
        });
        Sheet::new(look, "missing", format!("Install {}", self.program))
            .icon(&icons::DOWNLOAD)
            .about(about)
            .width(440.0)
            .body(command)
            .foot(std::iter::once(close).chain(copy))
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }
}

#[cfg(test)]
mod tests {
    use maia_config::Command;

    use crate::tests::Stage;

    #[test]
    fn a_missing_program_comes_with_the_command_that_installs_it() {
        let mut stage = Stage::new(&["a.txt"]);
        let system = stage.folder.path().join("system/etc");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::write(system.join("os-release"), "ID=fedora\n").unwrap();
        stage.app().notices.complain("Sending folders needs bsdtar");
        stage.rest();
        stage.press_words("How to Install");
        stage.sees("sudo dnf install bsdtar");
        stage.press_words("Copy");
        assert_eq!(stage.copied(), "sudo dnf install bsdtar");
        assert!(stage.app().dialog.is_none());

        // A system Maia does not know gets no command that may be wrong.
        std::fs::write(system.join("os-release"), "ID=new\n").unwrap();
        stage.app().notices.complain("ffmpeg is not installed");
        stage.rest();
        stage.press_words("How to Install");
        stage.sees("Install ffmpeg");
        assert!(!stage.shows("Copy"));

        stage.run(Command::Home);
        stage.app().notices.complain("Compare needs two panels");
        stage.rest();
        assert!(!stage.shows("How to Install"));
    }
}
