//! Every part of `maia-ui` on one page, in each style, for pictures:
//!
//! `cargo run -p maia-ui --example parts --features tooling -- --scene mac-light --snap parts.png
//! --size 1180x860 --scale 2`
//!
//! `PARTS_LOOK` is the look of a scene that has none of its own, such as `mac dark`, and
//! `PARTS_ACCENT` an accent such as `ffb900`. `PARTS_FONT` names a font to look for before
//! Maia's. With `PARTS_FLAT` nothing is seen through glass. The scenes `match`, `menus`, `two` and
//! `three` have what pages that were made for it on macOS have, at the same places.

use maia_theme::{OF_MAC, OF_WINDOWS};
use maia_ui::{
    Button, Dialog, Entry, IconButton, Item, Kind, LISTS, Look, Menu, Segments, Select, Slider,
    Style, TextField, badge, check, empty, hairline, icons, key_caps, line, meter, notice,
    progress, style, switch, text_area,
};
use rune::{AppSpec, Cx, El, TextEdit, Tx};

/// What the page shows and in which look.
struct Page {
    look: Look,
    text: TextEdit,
    none: TextEdit,
    items: Vec<Item>,
    over: Over,
}

/// What is open over the page.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Over {
    Nothing,
    Alert,
    Sheet,
    List,
    /// Nothing but the parts of [`compared`].
    Match,
    /// Nothing but [`menus`].
    Menus,
    /// The alerts of a page of macOS.
    Two,
    Three,
}

fn main() {
    let family = std::env::var("PARTS_FONT").map_or_else(
        |_| "Google Sans Flex".to_owned(),
        |own| format!("{own}, Google Sans Flex"),
    );
    let spec = AppSpec::<Page> {
        fonts: &[
            include_bytes!("../../../assets/fonts/GoogleSansFlex.ttf"),
            include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf"),
        ],
        families: (family.leak(), "JetBrains Mono"),
        scenes: &[
            ("own-light", |page| page.wear(Style::Own, "Day")),
            ("own-dark", |page| page.wear(Style::Own, "Night")),
            ("own-strong", |page| {
                page.wear(Style::Own, "HighContrastLight");
            }),
            ("windows-light", |page| {
                page.wear(Style::Windows, OF_WINDOWS.0);
            }),
            ("windows-dark", |page| {
                page.wear(Style::Windows, OF_WINDOWS.1);
            }),
            ("mac-light", |page| page.wear(Style::Mac, OF_MAC.0)),
            ("mac-dark", |page| page.wear(Style::Mac, OF_MAC.1)),
            ("alert", |page| page.over = Over::Alert),
            ("sheet", |page| page.over = Over::Sheet),
            ("list", |page| page.over = Over::List),
            ("match", |page| page.over = Over::Match),
            ("menus", |page| page.over = Over::Menus),
            ("two", |page| page.over = Over::Two),
            ("three", |page| page.over = Over::Three),
        ],
        ..AppSpec::new("Parts", (1180.0, 860.0), Page::new, view)
    };
    rune::App::new(spec)
        .effect_compositor(maia_ui::glass::Painting::default())
        .run();
}

impl Page {
    fn new() -> Self {
        let act = |label: &str, key: &str| Item::act(label).keyed(vec!["Ctrl".into(), key.into()]);
        let mut page = Self {
            look: Look::new(maia_theme::by_id("Day").colors()),
            text: TextEdit::new("Text"),
            none: TextEdit::default(),
            items: vec![
                Item::Head("Section".into()),
                act("Open", "O").signed(&icons::FOLDER_OPEN),
                act("Rename", "R").signed(&icons::PENCIL),
                Item::act("Paste")
                    .signed(&icons::CLIPBOARD_PASTE)
                    .off_when(true),
                Item::Rule,
                Item::act("Show Hidden Files").turned(true),
                Item::act("Open With")
                    .signed(&icons::APP_WINDOW)
                    .with(|entry: &mut Entry| entry.more = true),
                Item::Rule,
                Item::act("Delete").signed(&icons::TRASH_2).dangerous(),
            ],
            over: Over::Nothing,
        };
        match std::env::var("PARTS_LOOK").as_deref() {
            Ok("own dark") => page.wear(Style::Own, "Night"),
            Ok("windows light") => page.wear(Style::Windows, OF_WINDOWS.0),
            Ok("windows dark") => page.wear(Style::Windows, OF_WINDOWS.1),
            Ok("mac light") => page.wear(Style::Mac, OF_MAC.0),
            Ok("mac dark") => page.wear(Style::Mac, OF_MAC.1),
            Ok("mac strong light") => page.look = more(OF_MAC.0),
            Ok("mac strong dark") => page.look = more(OF_MAC.1),
            _ => {}
        }
        page
    }

    fn wear(&mut self, style: Style, theme: &str) {
        let accent = std::env::var("PARTS_ACCENT").ok();
        let accent = accent.and_then(|six| u32::from_str_radix(&six, 16).ok());
        let accent = accent.map(|color| {
            let [_, parts @ ..] = color.to_be_bytes();
            parts.map(|part| f32::from(part) / 255.0)
        });
        let theme = maia_theme::by_id(theme).with_accent(accent);
        self.look = Look {
            style,
            glass: glass(style),
            ..Look::new(theme.colors())
        };
    }
}

/// Glass where there is any, unless `PARTS_FLAT` is set.
fn glass(style: Style) -> f32 {
    let is_flat = std::env::var_os("PARTS_FLAT").is_some();
    f32::from(u8::from(style == Style::Mac && !is_flat))
}

/// The look of macOS where more contrast is wanted.
fn more(theme: &str) -> Look {
    Look {
        style: Style::Mac,
        ..Look::new(maia_theme::by_id(theme).stronger().colors())
    }
}

fn view(page: &Page, cx: &mut Cx<Page>) -> El {
    let look = &page.look;
    cx.zoom(look.style.scale());
    if let Some(help) = look.help_look() {
        cx.help_look(help);
    }
    let size = cx.window_size();
    let column = |parts: Vec<El>| rune::col().gap(12.0).items_start().children(parts);
    if page.over == Over::Match {
        return rune::el()
            .key("window")
            .size(size.0, size.1)
            .fill(look.colors.sheet)
            .children(compared(page));
    }
    if page.over == Over::Menus {
        return menus(page);
    }
    let page_of = rune::row()
        .padding(20.0)
        .gap(32.0)
        .items_start()
        .child(column(pressed(look)))
        .child(column(chosen(page)))
        .child(column(shown(page)))
        .child(menu(page));
    look.window(rune::el())
        .key("window")
        .size(size.0, size.1)
        .fill(look.colors.sheet)
        .overlay_target(LISTS)
        .child(page_of)
        .children(over(page))
}

/// What is pressed: every kind of button, at rest, off and busy.
fn pressed(look: &Look) -> Vec<El> {
    let none = |_: &mut Page| {};
    let mut parts = Vec::new();
    for (key, kind) in [
        ("quiet", Kind::Quiet),
        ("main", Kind::Main),
        ("danger", Kind::Danger),
        ("plain", Kind::Plain),
    ] {
        let button = |name: &str| Button::new(look, format!("{key}/{name}"), "Cancel").kind(kind);
        let row = rune::row().gap(8.0).children([
            button("rest").on_press(none).el(),
            button("sign").icon(&icons::FOLDER).on_press(none).el(),
            button("off").off(true).on_press(none).el(),
        ]);
        parts.push(row);
    }
    let icon = |name: &str| {
        IconButton::new(look, format!("icon/{name}"), &icons::LIST, "List").on_press(none)
    };
    parts.push(rune::row().gap(8.0).children([
        icon("rest").el(),
        icon("on").on(true).el(),
        icon("open").open(Some(true)).el(),
        icon("off").off(true).el(),
        icon("dot").dotted(true).el(),
    ]));
    let caps = ["Ctrl", "Shift", "N"].map(str::to_owned);
    parts.push(
        Button::new(look, "keys", "New Folder")
            .caps(caps.to_vec())
            .on_press(none)
            .el(),
    );
    parts.push(key_caps(look, &caps));
    let c = &look.colors;
    parts.push(rune::row().gap(8.0).children([
        badge(look, "12", c.quiet),
        badge(look, "New", c.accent_text),
        badge(look, "Wrong", c.danger),
    ]));
    for (words, font) in [
        ("Title", look.title()),
        ("Page title", look.page_title()),
        ("Section", style::SECTION),
        ("Label", look.label()),
        ("Text that is read", style::TEXT),
        ("Caption 12:30", look.caption()),
        ("Small", style::SMALL),
    ] {
        parts.push(line(words, font, c.ink));
    }
    parts
}

/// What is chosen and typed.
fn chosen(page: &Page) -> Vec<El> {
    let look = &page.look;
    let turn = |_: &mut Page, _: bool, _: &mut Tx| {};
    let at = |_: &mut Page, _: usize, _: &mut Tx| {};
    let boxes = [(true, false), (false, true), (false, false)];
    let field = |key: &'static str, edit: &'static str| {
        let edit = if edit.is_empty() {
            &page.none
        } else {
            &page.text
        };
        TextField::new(look, key, edit, "Search")
    };
    let typed = |field: TextField<'_>| {
        let el = field.el(|page: &mut Page| &mut page.text, |_, _| {}, |_, _| {});
        rune::row().w(200.0).child(el.grow(1.0))
    };
    let set = |_: &mut Page, _: f32, _: bool, _: &mut Tx| {};
    vec![
        rune::row()
            .gap(12.0)
            .children(boxes.map(|(on, some)| check(look, on, some))),
        rune::row().gap(12.0).children([
            switch(look, "on", "On", true, turn),
            switch(look, "off", "Off", false, turn),
        ]),
        Segments::new(look, "segments", "View", ["One", "Two", "Three"], 1).el(at),
        Select::new(look, "select", "Sort", ["Name", "Date", "Size"], Some(0))
            .open(page.over == Over::List)
            .el(|_: &mut Page, _| {}, at),
        typed(field("field", "Text")),
        typed(field("empty", "").icon(&icons::SEARCH)),
        typed(field("wrong", "Text").wrong(true)),
        typed(field("mono", "Text").mono()),
        rune::row().w(200.0).child(
            text_area(
                look,
                "area",
                &page.text,
                "Words",
                [60.0, 120.0],
                |page: &mut Page| &mut page.text,
                |_, _| {},
            )
            .grow(1.0),
        ),
        Slider::new(look, "slider", "Size", 50.0, [0.0, 100.0])
            .width(150.0)
            .el(set),
        rune::row()
            .w(150.0)
            .child(progress(look, 0.4, look.colors.accent)),
        rune::row()
            .w(150.0)
            .child(meter(look, 0.4, look.colors.accent)),
    ]
}

/// The parts at the places they have on the page of macOS, at rest and off.
fn compared(page: &Page) -> Vec<El> {
    const LEFT: f32 = 306.0;
    const TOP: f32 = 32.0;
    let look = &page.look;
    let none = |_: &mut Page| {};
    let at = |_: &mut Page, _: usize, _: &mut Tx| {};
    let turn = |_: &mut Page, _: bool, _: &mut Tx| {};
    let mut parts = Vec::new();
    let mut put = |x: f32, y: f32, el: El| {
        let place = rune::el().pin(Some(LEFT + x), Some(TOP + y), None, None);
        parts.push(place.child(el));
    };
    for (off, name) in [(false, "rest"), (true, "off")] {
        let button = |key: &str| {
            Button::new(look, format!("{key}/{name}"), "Save")
                .off(off)
                .on_press(none)
        };
        let x = if off { 132.0 } else { 0.0 };
        let told = button("quiet").help("Copy the path of this item", Vec::new());
        put(x, 16.0, told.el());
        put(x, 48.0, button("main").kind(Kind::Main).el());
        put(x, 80.0, button("danger").kind(Kind::Danger).el());
        let x = if off { 174.0 } else { 0.0 };
        put(x, 112.0, button("sign").icon(&icons::FOLDER).el());
    }
    put(0.0, 193.0, check(look, true, false));
    put(0.0, 217.0, check(look, false, true));
    put(0.0, 241.0, check(look, false, false));
    let select = Select::new(look, "select", "Sort", ["Name"], Some(0)).width(74.0);
    put(0.0, 313.0, select.el(|_: &mut Page, _| {}, at));
    let segments = Segments::new(look, "segments", "View", ["A", "B"], 1);
    put(0.0, 345.0, segments.el(at));
    let field = TextField::new(look, "field", &page.text, "Text");
    let field = field.el(|page: &mut Page| &mut page.text, |_, _| {}, |_, _| {});
    put(0.0, 377.0, rune::row().w(74.0).child(field.grow(1.0)));
    put(0.0, 409.0, switch(look, "on", "On", true, turn));
    put(0.0, 441.0, switch(look, "off", "Off", false, turn));
    let slider = Slider::new(look, "slider", "Size", 50.0, [0.0, 100.0]).width(74.0);
    put(
        0.0,
        473.0,
        slider.el(|_: &mut Page, _: f32, _: bool, _: &mut Tx| {}),
    );
    for (row, share) in [0.4, 0.0, 1.0, 0.03].into_iter().enumerate() {
        let bar = progress(look, share, look.colors.tint);
        put(
            0.0,
            510.0 + 20.0 * row as f32,
            rune::col().w(160.0).child(bar),
        );
    }
    parts
}

/// What is only looked at.
fn shown(page: &Page) -> Vec<El> {
    let look = &page.look;
    let c = &look.colors;
    let wide = |el: El| rune::col().w(260.0).child(el);
    let row = |name: &str, is_on: bool| {
        let own = look.in_row(is_on);
        let inks = c.inks(is_on);
        let row = rune::row()
            .w_full()
            .h(look.row())
            .px(8.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .child(line(name.to_owned(), style::TEXT, inks.name).grow(1.0))
            .child(line("Today at 10:09", look.caption(), inks.more))
            .child(badge(&own, "3", own.colors.quiet));
        if is_on { row.fill(c.selected) } else { row }
    };
    let words = "One with the same name is there.";
    vec![
        wide(notice(look, &icons::INFO, c.warn, words)),
        wide(hairline(look)),
        wide(row("Letter.txt", false)),
        wide(row("Chosen.txt", true)),
        wide(empty(look, &icons::FOLDER, "Nothing here", words, None).h(160.0)),
        wide(look.float(rune::col().h(60.0).w_full(), style::MENU)),
    ]
}

fn menu(page: &Page) -> El {
    let look = &page.look;
    let none = |_: &mut Page, _: usize, _: &mut Tx| {};
    Menu::new(look, "menu", &page.items)
        .marked(Some(1))
        .width(230.0)
        .el(none, none, none)
}

/// The two menus of a page of macOS.
fn menus(page: &Page) -> El {
    let act = |label: &str, keys: &[&str]| {
        Item::act(label).keyed(keys.iter().map(|key| (*key).to_owned()).collect())
    };
    let first = [
        Item::Head("Section".into()),
        act("Open", &["Ctrl", "O"]).signed(&icons::SQUARE_ARROW_OUT_UP_RIGHT),
        act("Off", &["Ctrl", "X"])
            .signed(&icons::SCISSORS)
            .off_when(true),
        Item::Rule,
        act("Plain", &["Ctrl", "P"]),
        Item::act("Checked").turned(true),
        Item::act("More").with(|entry: &mut Entry| entry.more = true),
    ];
    let second = [
        act("Open", &["Ctrl", "O"]),
        act("New Folder", &["Ctrl", "Shift", "N"]),
        act("Paste Here", &["Ctrl", "Alt", "V"]),
        act("Trash", &["Ctrl", "Backspace"]),
        act("All", &["Ctrl", "Alt", "Shift", "Control", "C"]),
        act("Down", &["Ctrl", "Down"]),
        act("Return", &["Ctrl", "Enter"]),
        act("F2", &["F2"]),
        act("Space", &["Space"]),
        act("Plus", &["Ctrl", "+"]),
        act("Esc", &["Esc"]),
        act("Comma", &["Ctrl", ","]),
        act("Delete", &["Delete"]),
    ];
    let menu = |key: &str, items: &[Item], width: f32, left: f32| {
        let none = |_: &mut Page, _: usize, _: &mut Tx| {};
        let menu = Menu::new(&page.look, key, items).width(width);
        let menu = menu.el(none, none, none);
        menu.pin(Some(left), Some(35.0), None, None)
    };
    rune::el()
        .key("window")
        .w_full()
        .h_full()
        .fill(page.look.colors.sheet)
        .child(menu("first", &first, 164.0, 40.0))
        .child(menu("second", &second, 188.0, 460.0))
}

/// The dialog that is open.
fn over(page: &Page) -> Option<El> {
    let look = &page.look;
    let button =
        |label: &str| Button::new(look, label.to_owned(), label).on_press(|_: &mut Page| {});
    let words = "This item will be deleted immediately. You can\u{2019}t undo this action.";
    let dialog = match page.over {
        Over::Alert => Dialog::new(look, "alert", "Delete \u{201c}Letter.txt\u{201d}?")
            .about(words)
            .alert()
            .foot([
                button("Cancel").el(),
                button("Delete").kind(Kind::Danger).el(),
            ]),
        Over::Sheet => Dialog::new(look, "sheet", "Keep the changes to \u{201c}Letter\u{201d}?")
            .about("They are lost if you don\u{2019}t save them.")
            .body([line("What is in it", style::TEXT, look.colors.ink)])
            .foot([
                button("Cancel").el(),
                button("Don\u{2019}t Save").el(),
                button("Save").kind(Kind::Main).el(),
            ]),
        Over::Two => Dialog::new(look, "two", "Replace the item?")
            .about("One with the same name is there.")
            .alert()
            .foot([
                button("Cancel").el(),
                button("Replace").kind(Kind::Main).el(),
            ]),
        Over::Three => {
            let asked = "Do you want to keep the changes you made to \u{201c}Letter\u{201d}?";
            Dialog::new(look, "three", asked)
                .about("Your changes will be lost if you don\u{2019}t save them.")
                .alert()
                .foot([
                    button("Cancel").el(),
                    button("Delete").kind(Kind::Danger).el(),
                    button("Save").kind(Kind::Main).el(),
                ])
        }
        Over::Nothing | Over::List | Over::Match | Over::Menus => return None,
    };
    Some(dialog.el(|_: &mut Page, _: &mut Tx| {}))
}
