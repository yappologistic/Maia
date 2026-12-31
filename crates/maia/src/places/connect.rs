//! Asks for the address of a server and who one is there, and puts what the server asks.

use maia_desktop::network::{Login, Question, is_address, label, typed};
use maia_desktop::secret::Secret;
use maia_ui::{Button, Dialog as Sheet, Kind, TextField, check, icons, line, secret_field, style};
use rune::{Cx, El, SecretInput, TextEdit, Tx};

use super::drives::Way;
use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::files::secret_in;

/// Servers connected to lately that are offered.
const RECENT: usize = 5;

/// The question.
pub(super) struct Connect {
    address: TextEdit,
    user: TextEdit,
    password: SecretInput,
    guest: bool,
    /// The address that is being opened.
    trying: Option<String>,
    wrong: Option<String>,
    /// Why it is open, when nobody asked for it.
    about: &'static str,
    /// Whether a field had the keyboard once.
    begun: bool,
}

impl Connect {
    const ADDRESS: &str = "connect/address";
    pub(super) const USER: &str = "connect/user";

    /// For a server that is not known yet, or the one at `address`.
    pub(super) fn to(address: &str) -> Self {
        Self {
            address: TextEdit::new(address),
            user: TextEdit::new(""),
            password: SecretInput::empty().single_line(),
            guest: false,
            trying: None,
            wrong: None,
            about: "",
            begun: !address.is_empty(),
        }
    }

    /// For the one at `address`, which did not let anyone in.
    pub(super) fn closed_to_us(address: &str) -> Self {
        Self {
            about: "It asks for a user name and a password.",
            ..Self::to(address)
        }
    }

    /// For one that is being opened and asks something.
    pub(super) fn trying(address: &str) -> Self {
        Self {
            trying: Some(address.to_owned()),
            ..Self::to(address)
        }
    }

    /// Whether the dialog that is open waits for the place at `address`.
    pub(super) fn is_for(app: &App, address: &str) -> bool {
        let open = app.dialog_ref::<Self>();
        open.is_some_and(|it| it.trying.as_deref() == Some(address))
    }

    /// It was not opened, and why.
    pub(super) fn refused(&mut self, why: String) -> News {
        self.trying = None;
        self.wrong = Some(why);
        self.password = SecretInput::empty().single_line();
        News::Some
    }

    fn go(app: &mut App) {
        let mut begin = None;
        app.in_dialog::<Self>(|it, _| {
            if it.trying.is_some() || it.address.text.trim().is_empty() {
                return News::None;
            }
            let Some((address, login)) = typed(it.address.text.trim()) else {
                it.wrong = Some("An address looks like smb://server/share".into());
                return News::Some;
            };
            let named = it.user.text.trim();
            let password = it.password.expose_secret(str::to_owned);
            let login = Login {
                user: if named.is_empty() {
                    login.user
                } else {
                    named.to_owned()
                },
                password: if password.is_empty() {
                    login.password
                } else {
                    Secret::new(password)
                },
                is_anonymous: it.guest,
            };
            it.wrong = None;
            it.trying = Some(address.clone());
            begin = Some((address, login));
            News::Some
        });
        if let Some((address, login)) = begin {
            app.connect(address, login, Way::Here);
        }
    }

    fn close(app: &mut App) {
        let trying = app.dialog_as::<Self>().and_then(|it| it.trying.take());
        if let Some(address) = trying {
            app.give_up(&address);
        }
        app.close_dialog();
    }

    /// The answers to what the server asks. The first one is where the hand goes last.
    fn answers(app: &App, address: &str, question: &Question) -> Vec<El> {
        let answers = question.choices.iter().enumerate().rev();
        answers
            .map(|(at, choice)| {
                let address = address.to_owned();
                Button::new(&app.look, format!("connect/answer/{at}"), choice.clone())
                    .on_press(move |app: &mut App, _: &mut Tx| app.answer_server(&address, at))
                    .el()
            })
            .collect()
    }

    fn fields(&self, app: &App) -> Vec<El> {
        let look = &app.look;
        let c = &look.colors;
        let text = |key: &'static str, name, edit, hint, pick: fn(&mut Self) -> &mut TextEdit| {
            let field = TextField::new(look, key, edit, name).hint(hint).el(
                move |app: &mut App| app.field_in(pick),
                |app: &mut App, _: &mut Tx| {
                    if let Some(it) = app.dialog_as::<Self>() {
                        it.wrong = None;
                    }
                },
                |app: &mut App, _: &mut Tx| Self::go(app),
            );
            under(app, name, field)
        };
        let address = text(
            Self::ADDRESS,
            "Address",
            &self.address,
            "smb://server/share, sftp://name@host, ftp://host",
            |it| &mut it.address,
        );
        // Not once the server has asked for them.
        let hint = if self.about.is_empty() {
            "Optional"
        } else {
            ""
        };
        let mut parts = vec![address];
        if !self.guest {
            let user = text(Self::USER, "User name", &self.user, hint, |it| &mut it.user);
            let password = secret_field(
                look,
                "connect/password",
                &self.password,
                ["Password", hint],
                false,
                |app: &mut App| secret_in(app, |it: &mut Self| &mut it.password),
                |app: &mut App, _: &mut Tx| Self::go(app),
            );
            let password = under(app, "Password", password);
            parts.push(
                rune::row()
                    .w_full()
                    .gap(12.0)
                    .child(user.grow(1.0).min_w(0.0))
                    .child(password.grow(1.0).min_w(0.0)),
            );
        }
        let guest = rune::row()
            .key("connect/guest")
            .h(28.0)
            .gap(8.0)
            .items_center()
            .radius(look.corner(style::TINY))
            .role("checkbox")
            .label("Connect as a guest")
            .checked(self.guest)
            .child(check(look, self.guest, false))
            .child(line("Connect as a guest", style::TEXT, c.ink));
        parts.push(
            look.answers(guest, None)
                .on_press(|app: &mut App, _: &mut Tx| {
                    if let Some(it) = app.dialog_as::<Self>() {
                        it.guest = !it.guest;
                    }
                }),
        );
        parts
    }

    /// Servers that were connected to, to press.
    fn recent(app: &App) -> Option<El> {
        let look = &app.look;
        let c = &look.colors;
        if app.saved.servers.is_empty() {
            return None;
        }
        let rows = app.saved.servers.iter().take(RECENT).map(|server| {
            let address = server.clone();
            let row = rune::row()
                .key(format!("connect/recent/{server}"))
                .w_full()
                .h(30.0)
                .px(8.0)
                .gap(10.0)
                .items_center()
                .radius(look.corner(style::CONTROL))
                .role("button")
                .label(label(server))
                .a11y_value(server.clone())
                .child(rune::icon(&icons::GLOBE, 15.0).color(c.quiet))
                .child(line(label(server), style::TEXT, c.ink).truncate().shrink())
                .child(
                    line(server.clone(), style::META, c.quiet)
                        .truncate_middle()
                        .shrink()
                        .min_w(0.0),
                );
            look.answers(row, None)
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    if let Some(it) = app.dialog_as::<Self>() {
                        it.address = TextEdit::new(&address);
                        it.wrong = None;
                    }
                    tx.focus_when_shown(Self::USER, false);
                })
        });
        let head = line("Recent servers", style::HEAD, c.quiet).ml(8.0);
        Some(
            rune::col()
                .w_full()
                .gap(2.0)
                .child(head.mb(2.0))
                .children(rows),
        )
    }
}

/// Asks for a server to connect to.
pub fn ask(app: &mut App) {
    app.show(Connect::to(""));
}

/// `field` with its name above.
fn under(app: &App, name: &str, field: El) -> El {
    rune::col()
        .w_full()
        .gap(6.0)
        .child(line(name, app.look.label(), app.look.colors.ink))
        .child(field)
}

impl Dialog for Connect {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let address = self.trying.as_deref().unwrap_or_default();
        let question = app.question_of(address);
        let body = if let Some(question) = question {
            let words = maia_ui::words(question.text.clone(), style::TEXT, look.colors.ink);
            vec![words.w_full()]
        } else {
            let mut parts = self.fields(app);
            let wrong = self.wrong.as_ref();
            parts.extend(wrong.map(|why| {
                maia_ui::words(why.clone(), style::META, look.colors.danger)
                    .w_full()
                    .role("alert")
            }));
            parts.extend(Self::recent(app));
            parts
        };
        let foot = match question {
            Some(question) => Self::answers(app, address, question),
            None => vec![
                Button::new(look, "connect/no", "Cancel")
                    .on_press(|app: &mut App, _: &mut Tx| Self::close(app))
                    .el(),
                Button::new(look, "connect/yes", "Connect")
                    .kind(Kind::Main)
                    .busy(self.trying.is_some())
                    .off(self.address.text.trim().is_empty())
                    .on_press(|app: &mut App, _: &mut Tx| Self::go(app))
                    .el(),
            ],
        };
        let title = match &self.trying {
            Some(address) if is_address(address) => format!("Connect to {}", label(address)),
            None if !self.about.is_empty() => format!("Connect to {}", label(&self.address.text)),
            _ => "Connect to a server".into(),
        };
        Sheet::new(look, "connect", title)
            .icon(&icons::GLOBE)
            .about(self.about)
            .width(460.0)
            .body(body)
            .foot(foot)
            .el(|app: &mut App, _: &mut Tx| Self::close(app))
    }

    fn poll(&mut self, _: &mut App, tx: &mut Tx) -> News {
        if !std::mem::replace(&mut self.begun, true) {
            tx.focus_when_shown(Self::ADDRESS, false);
        }
        News::None
    }
}
