//! Windows as they were left: the panels, the tabs in them, and what each showed.

use std::io;
use std::path::{Path, PathBuf};

use maia_base::{files, paths};
use maia_fs::look::ViewSettings;
use serde::{Deserialize, Serialize};

use crate::read;

/// How panels share the window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Node {
    /// One panel, by its place in [`Layout::panels`].
    Leaf(usize),
    /// Two parts.
    Split {
        /// One above the other instead of side by side.
        vertical: bool,
        /// The share of the first.
        ratio: f32,
        /// The left or upper one.
        a: Box<Node>,
        /// The other.
        b: Box<Node>,
    },
}

/// A tab.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tab {
    /// The folder it showed.
    pub path: PathBuf,
    /// How.
    pub view: ViewSettings,
    /// Whether it showed everything below it.
    pub flatten: bool,
    /// The smart folder it showed, by its number.
    pub smart: Option<u64>,
    /// Whether it was pinned.
    pub pinned: bool,
}

/// A panel.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Panel {
    /// Its tabs.
    #[serde(deserialize_with = "read::each")]
    pub tabs: Vec<Tab>,
    /// The one in front.
    pub active: usize,
    /// Whether the inspector was open.
    pub inspector: bool,
}

/// A window's contents.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    /// How the panels lie.
    pub tree: Node,
    /// The panels.
    pub panels: Vec<Panel>,
    /// The one with the keyboard.
    pub active: usize,
    /// The window's size in points.
    #[serde(default)]
    pub window_size: Option<[f32; 2]>,
    /// Where it was, on a desktop that says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_position: Option<[f32; 2]>,
    /// Pixels to a point on the screen it was on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_scale: Option<f32>,
    /// Whether it was maximised.
    #[serde(default)]
    pub maximized: bool,
}

/// Panels split more often than this are nobody's doing.
const DEEPEST: usize = 16;

impl Layout {
    /// Whether every panel is shown once and nothing else is, so that it can be put back.
    pub fn is_whole(&self) -> bool {
        fn leaves(node: &Node, depth: usize, found: &mut Vec<usize>) -> bool {
            match node {
                Node::Leaf(at) => {
                    found.push(*at);
                    true
                }
                Node::Split { ratio, a, b, .. } => {
                    ratio.is_finite()
                        && depth < DEEPEST
                        && leaves(a, depth + 1, found)
                        && leaves(b, depth + 1, found)
                }
            }
        }
        let mut found = Vec::new();
        let sound = leaves(&self.tree, 0, &mut found);
        found.sort_unstable();
        sound
            && found.iter().copied().eq(0..self.panels.len())
            && self.active < self.panels.len()
            && self
                .panels
                .iter()
                .all(|panel| panel.active < panel.tabs.len())
    }

    /// Without what JSON cannot hold: a path that is no text. Such a tab opens the home folder.
    #[must_use]
    pub fn writable(mut self) -> Self {
        for tab in self.panels.iter_mut().flat_map(|panel| &mut panel.tabs) {
            if tab.path.to_str().is_none() {
                tab.path = paths::home();
            }
        }
        self
    }
}

/// The last window that was closed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    /// What it showed.
    pub layout: Option<Layout>,
    /// Whether the sidebar was open.
    pub sidebar: bool,
    /// Its width; 0 for the usual one.
    pub sidebar_width: f32,
    /// The height of the terminal; 0 for the usual one.
    pub terminal_height: f32,
    /// The share of a panel that a page beside its list takes; 0 for the usual one.
    pub page_share: f32,
    /// Whether a page has the whole panel.
    pub page_fills: bool,
    /// Whether the desktop was dark. It says so only a moment after the window is there, and a
    /// window that begins as the last one ended does not flash.
    pub dark: bool,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            layout: None,
            sidebar: true,
            sidebar_width: 0.0,
            terminal_height: 0.0,
            page_share: 0.0,
            page_fills: false,
            dark: false,
        }
    }
}

impl Session {
    /// The file it is written to, below the folder Maia has for such things.
    pub const FILE: &str = "session.json";

    /// Reads it. A layout that does not add up is left out.
    pub fn load(folder: &Path) -> Self {
        let mut session: Self = read::load(&folder.join(Self::FILE), Self::default);
        session.layout = session.layout.filter(Layout::is_whole);
        session
    }

    /// Writes it.
    pub fn save(self, folder: &Path) -> io::Result<()> {
        let layout = self.layout.map(Layout::writable);
        files::save_json(&folder.join(Self::FILE), &Self { layout, ..self })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(tree: Node, tabs: &[usize]) -> Layout {
        let panel = |&count: &usize| Panel {
            tabs: vec![Tab::default(); count],
            ..Panel::default()
        };
        let panels = tabs.iter().map(panel).collect();
        Layout {
            tree,
            panels,
            active: 0,
            window_size: None,
            window_position: None,
            window_scale: None,
            maximized: false,
        }
    }

    fn split(a: Node, b: Node) -> Node {
        Node::Split {
            vertical: false,
            ratio: 0.5,
            a: Box::new(a),
            b: Box::new(b),
        }
    }

    #[test]
    fn only_a_layout_that_adds_up_is_put_back() {
        assert!(layout(split(Node::Leaf(1), Node::Leaf(0)), &[1, 2]).is_whole());
        assert!(!layout(split(Node::Leaf(0), Node::Leaf(0)), &[1, 1]).is_whole());
        assert!(!layout(Node::Leaf(0), &[1, 1]).is_whole());
        assert!(!layout(Node::Leaf(0), &[0]).is_whole());
        let deep = (1..40).fold(Node::Leaf(0), |node, at| split(node, Node::Leaf(at)));
        assert!(!layout(deep, &[1; 40]).is_whole());
    }

    #[test]
    fn what_was_written_before_is_read() {
        let old = r#"{"layout":{"tree":{"Split":{"vertical":true,"ratio":0.4,"a":{"Leaf":0},"b":{"Leaf":1}}},
            "panels":[{"tabs":[{"path":"/a","view":{"sort":"Size","desc":true,"group":"Date"},"smart":3}],"active":0,"inspector":true},
            {"tabs":[{"path":"/b"}],"active":0}],"active":1,"window_size":[900.0,600.0]},"sidebar":false,"sidebar_width":210.0}"#;
        let session: Session = serde_json::from_str(old).unwrap();
        let layout = session.layout.unwrap();
        assert!(layout.is_whole() && !session.sidebar);
        assert_eq!(
            layout.panels[0].tabs[0].view.group,
            maia_fs::look::GroupBy::Modified
        );
        assert_eq!(layout.panels[0].tabs[0].smart, Some(3));
    }

    #[test]
    fn a_name_that_is_no_text_does_not_stop_the_rest_from_being_saved() {
        use std::os::unix::ffi::OsStringExt;
        let mut layout = layout(Node::Leaf(0), &[2]);
        layout.panels[0].tabs[0].path = std::ffi::OsString::from_vec(b"/\xff".to_vec()).into();
        layout.panels[0].tabs[1].path = "/fine".into();
        assert!(serde_json::to_string(&layout).is_err());
        let written = serde_json::to_string(&layout.writable()).unwrap();
        assert!(written.contains("/fine"));
    }
}
