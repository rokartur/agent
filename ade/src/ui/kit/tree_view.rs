//! `@rokartur/ui/tree-view` as the Files pane dresses it: folders and files in rows of 24 px, of which only those in view
//! are drawn. Rows are chosen one at a time, or many with Shift and ⌘.
//!
//! ```ignore
//! let tree = cx.new(|cx| TreeView::new("agent files", |row, node, window, cx| row, cx));
//! tree.update(cx, |tree, cx| tree.set_nodes(Node::of_paths(&paths), cx));
//! cx.subscribe(&tree, |this, _, event: &Event, cx| …);
//! ```

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, Div, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Role, ScrollStrategy, SharedString, Stateful, UniformListScrollHandle, Window, div, uniform_list};

use super::file_glyph::file_glyph;
use super::scroll_area::{Kind, Scrollbars};
use super::{focus_ring, focus_visible};
use crate::look::page::{px, text};
use crate::look::{duration, fade, look, radius};
use crate::ui::icons::icon;

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// Its path; a folder's ends in `/`.
    pub id: SharedString,
    pub label: SharedString,
    /// None for a file.
    pub children: Option<Rc<[Node]>>,
}

#[derive(Default)]
struct Folder<'a> {
    folders: BTreeMap<Name<'a>, Folder<'a>>,
    files: Vec<Name<'a>>,
}

/// Names in the order a person counts in: "file2" before "file10", whatever the case.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Name<'a>(&'a str);

impl Ord for Name<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        let (mut a, mut b) = (self.0, other.0);
        loop {
            let digits = |text: &str| text.len() - text.trim_start_matches(|char: char| char.is_ascii_digit()).len();
            let (left, right) = (digits(a), digits(b));
            if left > 0 && right > 0 {
                let (one, two) = (a[..left].trim_start_matches('0'), b[..right].trim_start_matches('0'));
                match one.len().cmp(&two.len()).then_with(|| one.cmp(two)) {
                    Ordering::Equal => (a, b) = (&a[left..], &b[right..]),
                    order => return order,
                }
                continue;
            }
            let (Some(one), Some(two)) = (a.chars().next(), b.chars().next()) else {
                return a.len().cmp(&b.len()).then_with(|| self.0.cmp(other.0));
            };
            // As in a dictionary: signs, then digits, then letters.
            let place = |char: char| (char.is_alphanumeric(), char.is_alphabetic(), char.to_lowercase().next());
            match place(one).cmp(&place(two)) {
                Ordering::Equal => (a, b) = (&a[one.len_utf8()..], &b[two.len_utf8()..]),
                order => return order,
            }
        }
    }
}

impl PartialOrd for Name<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Node {
    /// The files at `paths` as a tree, folders first, each level by name.
    pub fn of_paths<'a>(paths: impl IntoIterator<Item = &'a str>) -> Rc<[Node]> {
        let mut root = Folder::default();
        for path in paths {
            let (folders, file) = path.rsplit_once('/').map_or(("", path), |(folders, file)| (folders, file));
            let mut folder = &mut root;
            for part in folders.split('/').filter(|_| !folders.is_empty()) {
                folder = folder.folders.entry(Name(part)).or_default();
            }
            if !file.is_empty() {
                folder.files.push(Name(file));
            }
        }
        nodes(root, "")
    }
}

fn nodes(mut folder: Folder, prefix: &str) -> Rc<[Node]> {
    folder.files.sort_unstable();
    let folders = folder.folders.into_iter().map(|(Name(name), inner)| {
        let id = format!("{prefix}{name}/");
        Node { children: Some(nodes(inner, &id)), id: id.into(), label: name.to_owned().into() }
    });
    let files = folder.files.into_iter().map(|Name(name)| Node { id: format!("{prefix}{name}").into(), label: name.to_owned().into(), children: None });
    folders.chain(files).collect()
}

/// A row that shows: the node, how deep it is, the row it is in and its place there.
#[derive(Clone)]
struct Shown {
    node: Node,
    depth: usize,
    parent: Option<usize>,
    place: (usize, usize),
}

fn flatten(nodes: &[Node], open: &HashSet<SharedString>, depth: usize, parent: Option<usize>, rows: &mut Vec<Shown>) {
    for (index, node) in nodes.iter().enumerate() {
        let at = rows.len();
        rows.push(Shown { node: node.clone(), depth, parent, place: (index + 1, nodes.len()) });
        if let Some(children) = node.children.as_ref().filter(|_| open.contains(&node.id)) {
            flatten(children, open, depth + 1, Some(at), rows);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A file was chosen, by a click or by Enter.
    Open(SharedString),
    /// These folders are open now.
    Expanded(HashSet<SharedString>),
}

/// Adds to a row what is the caller's: a letter at its end, a menu, what it carries when it is dragged.
type Dress = Rc<dyn Fn(Stateful<Div>, &Node, &mut Window, &mut App) -> Stateful<Div>>;

pub struct TreeView {
    name: SharedString,
    dress: Dress,
    nodes: Rc<[Node]>,
    open: HashSet<SharedString>,
    rows: Rc<Vec<Shown>>,
    picked: HashSet<SharedString>,
    /// Where a range chosen with Shift begins.
    anchor: Option<SharedString>,
    at: Option<SharedString>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
}

impl EventEmitter<Event> for TreeView {}

impl Focusable for TreeView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TreeView {
    pub fn new(name: impl Into<SharedString>, dress: impl Fn(Stateful<Div>, &Node, &mut Window, &mut App) -> Stateful<Div> + 'static, cx: &mut Context<TreeView>) -> TreeView {
        TreeView {
            name: name.into(),
            dress: Rc::new(dress),
            nodes: Rc::new([]),
            open: HashSet::new(),
            rows: Rc::default(),
            picked: HashSet::new(),
            anchor: None,
            at: None,
            focus: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
        }
    }

    pub fn set_nodes(&mut self, nodes: Rc<[Node]>, cx: &mut Context<TreeView>) {
        self.nodes = nodes;
        self.lay(cx);
    }

    pub fn set_open(&mut self, open: HashSet<SharedString>, cx: &mut Context<TreeView>) {
        if self.open != open {
            self.open = open;
            self.lay(cx);
        }
    }

    pub fn pick(&mut self, ids: impl IntoIterator<Item = SharedString>, cx: &mut Context<TreeView>) {
        self.picked = ids.into_iter().collect();
        cx.notify();
    }

    /// The chosen rows that show, from the top: a drag from one of them carries them all.
    pub fn picked(&self) -> Vec<SharedString> {
        self.rows.iter().map(|row| row.node.id.clone()).filter(|id| self.picked.contains(id)).collect()
    }

    /// The node the keyboard is at: whose menu a key opens.
    pub fn current(&self) -> Option<Node> {
        self.rows.get(self.row()).map(|row| row.node.clone())
    }

    fn lay(&mut self, cx: &mut Context<TreeView>) {
        let mut rows = Vec::new();
        flatten(&self.nodes, &self.open, 1, None, &mut rows);
        self.rows = Rc::new(rows);
        cx.notify();
    }

    /// The row the keyboard is at.
    fn row(&self) -> usize {
        self.at.as_ref().and_then(|at| self.rows.iter().position(|row| row.node.id == *at)).unwrap_or(0)
    }

    fn go(&mut self, row: usize, cx: &mut Context<TreeView>) {
        self.at = Some(self.rows[row].node.id.clone());
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn toggle(&mut self, node: &Node, cx: &mut Context<TreeView>) {
        if node.children.as_ref().is_none_or(|children| children.is_empty()) {
            return;
        }
        if !self.open.remove(&node.id) {
            self.open.insert(node.id.clone());
        }
        cx.emit(Event::Expanded(self.open.clone()));
        self.lay(cx);
    }

    fn select(&mut self, node: &Node, cx: &mut Context<TreeView>) {
        self.anchor = Some(node.id.clone());
        self.picked = node.children.is_none().then(|| node.id.clone()).into_iter().collect();
        if node.children.is_none() {
            cx.emit(Event::Open(node.id.clone()));
        }
        self.toggle(node, cx);
        cx.notify();
    }

    /// Chooses the rows from where the choice began to `row`, beside those chosen before when `add`.
    fn reach(&mut self, row: usize, add: bool) {
        let id = |row: &Shown| row.node.id.clone();
        let anchor = self.anchor.get_or_insert_with(|| self.rows[row].node.id.clone());
        let from = self.rows.iter().position(|row| row.node.id == *anchor).unwrap_or(row);
        if !add {
            self.picked.clear();
        }
        self.picked.extend(self.rows[from.min(row)..=from.max(row)].iter().map(id));
    }

    fn turn(&mut self, row: usize) {
        let id = self.rows[row].node.id.clone();
        self.anchor = Some(id.clone());
        if !self.picked.remove(&id) {
            self.picked.insert(id);
        }
    }

    fn click(&mut self, row: usize, event: &ClickEvent, window: &mut Window, cx: &mut Context<TreeView>) {
        let Some(node) = self.rows.get(row).map(|row| row.node.clone()) else { return };
        self.focus.focus(window, cx);
        self.at = Some(node.id.clone());
        let modifiers = event.modifiers();
        let many = modifiers.platform || modifiers.control;
        match () {
            () if modifiers.shift => self.reach(row, many),
            () if many => self.turn(row),
            () => self.select(&node, cx),
        }
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<TreeView>) {
        if self.rows.is_empty() || !self.focus.is_focused(window) {
            return;
        }
        let (row, last) = (self.row(), self.rows.len() - 1);
        let Shown { node, parent, .. } = self.rows[row].clone();
        let modifiers = event.keystroke.modifiers;
        let (many, shift) = (modifiers.platform || modifiers.control, modifiers.shift);
        let folder = node.children.as_ref().is_some_and(|children| !children.is_empty());
        let open = folder && self.open.contains(&node.id);
        match event.keystroke.key.as_str() {
            "escape" if !self.picked().is_empty() => {
                self.anchor = None;
                self.picked.clear();
            }
            "a" if many => {
                self.anchor = Some(node.id);
                self.picked = self.rows.iter().map(|row| row.node.id.clone()).collect();
            }
            key @ ("down" | "up") if shift => {
                let next = if key == "down" { (row + 1).min(last) } else { row.saturating_sub(1) };
                self.anchor.get_or_insert(node.id);
                self.reach(next, many);
                self.go(next, cx);
            }
            "space" if shift => self.reach(row, many),
            "space" if many => self.turn(row),
            "down" => self.go((row + 1).min(last), cx),
            "up" => self.go(row.saturating_sub(1), cx),
            "home" => self.go(0, cx),
            "end" => self.go(last, cx),
            "right" if folder && !open => self.toggle(&node, cx),
            "right" if folder => self.go(row + 1, cx),
            "left" if open => self.toggle(&node, cx),
            "left" => {
                if let Some(parent) = parent {
                    self.go(parent, cx);
                }
            }
            "enter" | "space" => self.select(&node, cx),
            _ => return,
        }
        cx.stop_propagation();
        window.prevent_default();
        cx.notify();
    }

    fn draw(&self, index: usize, window: &mut Window, cx: &mut Context<TreeView>) -> Stateful<Div> {
        let Shown { node, depth, place, .. } = self.rows[index].clone();
        let folder = node.children.is_some();
        let open = folder && self.open.contains(&node.id);
        let picked = self.picked.contains(&node.id);
        let ring = (focus_visible(&self.focus, window) && self.row() == index).then(|| focus_ring(radius::MD, 0., -2., cx));
        let look = look(cx);
        let glyph = if folder { icon(if open { "chevron-down" } else { "chevron-right" }, 14.).flex_none().text_color(look.text_secondary).into_any_element() } else { file_glyph(&node.label, cx) };
        let (over, chosen) = (look.surface_muted, fade(look.foreground, 0.08));
        let row = text(div(), 400, 12., 12.)
            .id(node.id.clone())
            .role(Role::TreeItem)
            .aria_label(node.label.clone())
            .aria_level(depth)
            .aria_position_in_set(place.0)
            .aria_size_of_set(place.1)
            .aria_selected(picked)
            // The tree has the keyboard for its rows: this is the one the keys are at.
            .when(self.focus.is_focused(window) && self.row() == index, |row| row.data("current", ""))
            .when(folder, |row| row.aria_expanded(open))
            .relative()
            .flex()
            .h(px(24.))
            .w_full()
            .min_w_0()
            .items_center()
            .rounded(radius::MD)
            .pl(px(15. + (depth - 1) as f32 * 14.))
            .pr(px(6.))
            .cursor_pointer()
            .transition_colors(duration::FAST)
            .map(|row| if picked { row.bg(chosen) } else { row.hover(move |row| row.bg(over)) })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| this.click(index, event, window, cx)))
            .child(div().flex().min_w_0().items_center().gap(px(6.)).child(glyph).child(div().min_w_0().truncate().child(node.label.clone())));
        // After the caller's own, or it would be under them.
        (self.dress.clone())(row, &node, window, cx).children(ring)
    }
}

impl Render for TreeView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<TreeView>) -> impl IntoElement {
        let rows = uniform_list("rows", self.rows.len(), cx.processor(|this, range: std::ops::Range<usize>, window, cx| range.map(|index| this.draw(index, window, cx)).collect::<Vec<_>>()));
        div()
            .id("tree")
            .role(Role::Tree)
            .aria_label(self.name.clone())
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .text_color(look(cx).foreground)
            .on_key_down(cx.listener(TreeView::key))
            .child(rows.track_scroll(&self.scroll).size_full())
            .child(Scrollbars::new("bars", &self.scroll, gpui_kit::base::ScrollbarAxis::Vertical, Kind::System))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::base::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AnyWindowHandle, Entity, Modifiers, TestAppContext, VisualTestContext, point, size};

    use super::*;
    use crate::look::{self, Choice};

    fn labels(nodes: &[Node]) -> Vec<String> {
        nodes.iter().flat_map(|node| std::iter::once(node.id.to_string()).chain(node.children.iter().flat_map(|children| labels(children)))).collect()
    }

    #[test]
    fn folders_come_first_and_names_count_as_people_do() {
        let nodes = Node::of_paths(["b.ts", "src/file10.ts", "src/file2.ts", "a.ts", "src/lib/x.ts", "README.md", "assets/"]);
        assert_eq!(labels(&nodes), ["assets/", "src/", "src/lib/", "src/lib/x.ts", "src/file2.ts", "src/file10.ts", "a.ts", "b.ts", "README.md"]);
    }

    fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<TreeView>) {
        cx.update(gpui_kit::init);
        let mut made = None;
        let window = cx.open_window(size(px(300.), px(200.)), |window, cx| {
            look::install(Choice { reduced_motion: true, ..Choice::default() }, window, cx);
            let tree = cx.new(|cx| {
                let mut tree = TreeView::new("files", |row, _, _, _| row, cx);
                tree.set_nodes(Node::of_paths(["src/a.ts", "src/b.ts", "c.ts", "d.ts"]), cx);
                tree
            });
            tree.focus_handle(cx).focus(window, cx);
            made = Some(tree.clone());
            Root::new(tree, window, cx)
        });
        (window.into(), made.expect("the window made it"))
    }

    fn press(window: AnyWindowHandle, tree: &Entity<TreeView>, key: &str, cx: &mut TestAppContext) -> (String, Vec<SharedString>) {
        cx.update_window(window, |_, window, cx| {
            window.press(key, cx);
            let tree = tree.read(cx);
            (tree.rows[tree.row()].node.id.to_string(), tree.picked())
        })
        .unwrap()
    }

    #[gpui_kit::test]
    fn arrows_open_folders_and_walk_the_rows(cx: &mut TestAppContext) {
        let (window, tree) = open(cx);
        let went: Vec<_> = ["right", "right", "down", "left", "left", "end", "home", "up"].iter().map(|key| press(window, &tree, key, cx).0).collect();
        assert_eq!(went, ["src/", "src/a.ts", "src/b.ts", "src/", "src/", "d.ts", "src/", "src/"]);
        assert_eq!(tree.read_with(cx, |tree, _| tree.rows.len()), 3);
    }

    #[gpui_kit::test]
    fn shift_chooses_a_range_and_escape_lets_it_go(cx: &mut TestAppContext) {
        let (window, tree) = open(cx);
        press(window, &tree, "down", cx);
        assert_eq!(press(window, &tree, "shift-down", cx).1, ["c.ts", "d.ts"]);
        assert_eq!(press(window, &tree, "shift-up", cx).1, ["c.ts"]);
        assert_eq!(press(window, &tree, "cmd-a", cx).1.len(), 3);
        assert!(press(window, &tree, "escape", cx).1.is_empty());
    }

    #[gpui_kit::test]
    fn a_file_opens_and_a_folder_unfolds(cx: &mut TestAppContext) {
        let (window, tree) = open(cx);
        let told: Rc<std::cell::RefCell<Vec<Event>>> = Rc::default();
        let own = told.clone();
        cx.update(|cx| cx.subscribe(&tree, move |_, event: &Event, _| own.borrow_mut().push(event.clone())).detach());
        let mut drawn = VisualTestContext::from_window(window, cx);
        // The first row, and once it is open the third.
        for y in [12., 60.] {
            drawn.run_until_parked();
            drawn.simulate_click(point(px(40.), px(y)), Modifiers::default());
        }
        assert_eq!(*told.borrow(), [Event::Expanded(HashSet::from(["src/".into()])), Event::Open("src/b.ts".into())]);
        assert_eq!(tree.read_with(cx, |tree, _| tree.picked()), ["src/b.ts"]);
    }
}
