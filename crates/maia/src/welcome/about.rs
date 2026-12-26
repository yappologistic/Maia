//! What Maia is: its name, its version and where it comes from.

use maia_config::Command;
use maia_ui::{Button, Dialog as Sheet, line, style, words};
use rune::{Align, Cx, El, Tx};

use super::drawn::mark;
use crate::app::App;
use crate::dialog::Dialog;
use crate::start::VERSION;

/// Where Maia is made.
const PLACE: &str = "https://github.com/yappologistic/Maia";

/// The dialog.
pub struct About;

impl Dialog for About {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let c = &look.colors;
        let press = |command: Command| {
            move |app: &mut App, tx: &mut Tx| {
                app.close_dialog();
                app.run(command, tx);
            }
        };
        let body = rune::col()
            .w_full()
            .py(8.0)
            .gap(12.0)
            .items_center()
            .child(mark(app, 88.0))
            .child(line(format!("Version {VERSION}"), style::LABEL, c.ink))
            .child(
                words(
                    "A fast file manager for Linux that is driven by the keyboard, and by the mouse where that is quicker.",
                    style::TEXT,
                    c.quiet,
                )
                .align(Align::Center)
                .max_w(320.0),
            )
            .child(
                Button::new(look, "about/place", "github.com/yappologistic/Maia")
                    .help("Opens in the browser", Vec::new())
                    .on_press(|app: &mut App, _: &mut Tx| app.open_page_of(PLACE))
                    .el(),
            );
        Sheet::new(look, "about", "About Maia")
            .width(400.0)
            .body([body])
            .foot([
                Button::new(look, "about/news", "What’s New")
                    .on_press(press(Command::WhatsNew))
                    .el(),
                rune::spacer(),
                Button::new(look, "about/update", "Check for Updates")
                    .on_press(press(Command::CheckUpdates))
                    .el(),
            ])
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }
}

impl App {
    /// Opens an address of Maia's own in the browser.
    fn open_page_of(&mut self, address: &'static str) {
        let launcher = std::sync::Arc::clone(&self.engines.launcher);
        self.later(
            move || launcher.open_address(address, None),
            |app, went, _| {
                if let Err(words) = went {
                    app.notices.complain(words);
                }
            },
        );
    }
}
