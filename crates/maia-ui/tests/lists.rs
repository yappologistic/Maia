//! Lists to choose from in the styles of macOS and Windows, in a window that is open.

use maia_ui::{LISTS, Look, Select, Style};
use rune::{Cx, El, Env, Runtime};

const HIGH: f32 = 800.0;

/// What the window shows.
struct Shown {
    look: Look,
    /// Which of the 57 holds.
    at: usize,
}

/// A list of 57 in the middle of the window.
fn view(shown: &Shown, _: &mut Cx<Shown>) -> El {
    let names = (0..57).map(|at| format!("name {at}"));
    let field = Select::new(&shown.look, "owner", "Owner", names, Some(shown.at))
        .open(true)
        .el(|_: &mut Shown, _| {}, |_, _, _| {});
    let middle = rune::el().pt(HIGH / 2.0).pl(100.0).child(field);
    rune::el()
        .size(600.0, HIGH)
        .overlay_target(LISTS)
        .child(middle)
}

/// A long list is cut and scrolls. Where the one that holds is far down in it, the list once opened
/// 93 points and more away from its field.
#[test]
fn a_list_opens_over_its_field_whichever_holds() {
    let styles = [
        (Style::Mac, maia_theme::OF_MAC.0),
        (Style::Windows, maia_theme::OF_WINDOWS.0),
    ];
    for (at, (style, theme)) in (0..57).flat_map(|at| styles.map(|it| (at, it))) {
        let look = Look {
            style,
            ..Look::new(maia_theme::by_id(theme).colors())
        };
        let mut window = Runtime::new(Shown { look, at }, view, (600.0, HIGH), Env::default());
        window.frame(0.1);
        window.frame(0.5);
        let all = window.elements();
        let rect = |key: &str| {
            let is_it = |own: &String| own.ends_with(key);
            let el = all.iter().find(|el| el.key.as_ref().is_some_and(is_it));
            el.unwrap_or_else(|| panic!("no {key}")).rect
        };
        let [_, field, _, high] = rect("owner");
        let [_, top, _, tall] = rect("owner/list");
        assert!(
            top <= field && top + tall >= field + high,
            "{style:?}, {at}: a list from {top} to {} for the field at {field}",
            top + tall
        );
        // The first ones are all in view, and there the name is right over the one in the field.
        if at < 4 {
            let [_, line, _, thick] = rect(&format!("owner/{at}"));
            let off = (line + thick / 2.0) - (field + high / 2.0);
            assert!(off.abs() < 0.6, "{style:?}, {at}: {off} beside");
        }
    }
}
