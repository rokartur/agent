use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::kit::tree_view::{Node, TreeView};

const PATHS: &[&str] = &[
    "src/ui/kit/tree_view.rs",
    "src/ui/icons.rs",
    "src/main.rs",
    "web/index.html",
    "web/app.tsx",
    "web/data.json",
    "web/tool.js",
    "web/logo.svg",
    "web/film.mp4",
    "web/sheet.csv",
    "README.md",
    "Cargo.toml",
    "a file with a name too long for the width that the pane has.pdf",
    "fix.patch",
];

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let tree = window.use_keyed_state("tree", cx, |_, cx| {
        let mut tree = TreeView::new("Tree", |row, _, _, _| row, cx);
        tree.set_nodes(Node::of_paths(PATHS.iter().copied()), cx);
        tree.set_open(["src/".into(), "web/".into()].into(), cx);
        tree
    });
    div().p(px(24.)).child(div().w(px(260.)).h(px(408.)).child(tree)).into_any_element()
}
