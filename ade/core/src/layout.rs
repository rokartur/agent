//! The window's panes as a plain tree: groups of tabs in splits, in the center and three docks. The index keeps it as
//! its layout record; a record the gpui ADE wrote (its kit's `DockAreaState`, version 1) reads into the same tree.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Native tree version. The legacy window projects this into its v1 reader without replacing the saved tree.
const VERSION: u64 = 2;
/// Only new layouts use the panel defaults. Saved sizes survive migration.
const RIGHT_WIDTH: u32 = 540;
const BOTTOM_HEIGHT: u32 = 280;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Layout {
    pub center: Node,
    pub left: Option<Dock>,
    pub right: Option<Dock>,
    pub bottom: Option<Dock>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Dock {
    pub node: Node,
    /// Pixels: the width of a side dock, the height of the bottom one.
    pub size: u32,
    pub open: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Node {
    /// Children side by side (`row`) or stacked (`column`); `sizes` are their shares, in any unit. Integers: a float
    /// reaches the page typed as nullable, for NaN.
    Split {
        axis: Axis,
        sizes: Vec<u32>,
        children: Vec<Node>,
    },
    Tabs {
        tabs: Vec<Tab>,
        active: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    Row,
    Column,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Tab {
    Chat,
    Diff,
    Files,
    Overview,
    // These optional views follow their original conversation, unlike the permanent workspace diff.
    ReviewDiff {
        session: String,
    },
    PullRequest {
        session: String,
    },
    LinkedItems {
        session: String,
    },
    Subagents {
        session: String,
    },
    /// The active browser belongs to this window only. Its URL is never part of a layout.
    Browser {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instance: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
    },
    /// Device streams are opt-in and window-local. Never restart one from a saved tab.
    Device {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// A pinned workspace document. Store a path relative to the owning session, never its contents.
    File {
        id: String,
        session: String,
        path: String,
        line: Option<u32>,
        column: Option<u32>,
        preview: Option<bool>,
        /// Open the local HTML viewer, which has no access to the page's IPC.
        document: bool,
    },
    Terminal {
        terminal: String,
    },
    /// Another session beside the chat, with its own transcript and composer.
    Lane {
        session: String,
    },
}

impl Default for Layout {
    fn default() -> Layout {
        let tabs = |tabs: Vec<Tab>| Node::Tabs { tabs, active: 0 };
        Layout {
            center: tabs(vec![Tab::Chat]),
            left: None,
            right: Some(Dock { node: tabs(vec![Tab::Diff, Tab::Files, Tab::Overview]), size: RIGHT_WIDTH, open: true }),
            bottom: Some(Dock { node: tabs(Vec::new()), size: BOTTOM_HEIGHT, open: false }),
        }
    }
}

impl Layout {
    /// The layout a record holds: this app's own, or one the gpui ADE wrote. None for one neither reads.
    pub fn read(record: &Value) -> Option<Layout> {
        match record["version"].as_u64() {
            Some(VERSION) => serde_json::from_value(record["layout"].clone()).ok(),
            Some(1) => from_gpui(record),
            _ => None,
        }
    }

    /// Adapt the saved tree to the legacy window in memory. Keep v1 records intact, including kit-specific fields.
    /// The store refuses a v1 write over a v2 record, which keeps views only the newer window can display.
    pub fn for_gpui(record: Value) -> Option<Value> {
        use serde_json::json;
        if record["version"].as_u64() == Some(1) {
            return Some(record);
        }
        let layout = Self::read(&record)?.retaining(&|tab| matches!(tab, Tab::Chat | Tab::Diff | Tab::Files | Tab::Overview | Tab::Lane { .. } | Tab::Terminal { .. }));
        fn panel(node: Node) -> Value {
            match node {
                Node::Tabs { tabs, active } => {
                    let children: Vec<_> = tabs
                        .into_iter()
                        .map(|tab| {
                            let (name, data) = match tab {
                                Tab::Chat => ("Chat", Value::Null),
                                Tab::Diff => ("Diff", Value::Null),
                                Tab::Files => ("Files", Value::Null),
                                Tab::Overview => ("Overview", Value::Null),
                                Tab::Terminal { terminal } => ("Terminal", json!({ "terminal": terminal })),
                                Tab::Lane { session } => ("Lane", json!({ "session": session })),
                                _ => unreachable!("only legacy views retained"),
                            };
                            json!({"panel_name":name, "info":{"panel":data}, "children":[]})
                        })
                        .collect();
                    json!({"panel_name":"TabPanel","info":{"tabs":{"active_index":active}},"children":children})
                }
                Node::Split { axis, sizes, children } => {
                    let children: Vec<_> = children.into_iter().map(panel).collect();
                    json!({"panel_name":"StackPanel","info":{"stack":{"axis":usize::from(axis == Axis::Column),"sizes":sizes}},"children":children})
                }
            }
        }
        let dock = |dock: Dock, placement: &str| json!({"panel":panel(dock.node),"size":dock.size,"open":dock.open,"placement":placement});
        Some(json!({
            "version":1, "center":panel(layout.center),
            "left_dock":layout.left.map(|d|dock(d,"left")),
            "right_dock":layout.right.map(|d|dock(d,"right")),
            "bottom_dock":layout.bottom.map(|d|dock(d,"bottom")),
        }))
    }

    pub fn record(&self) -> Value {
        serde_json::json!({ "version": VERSION, "layout": self })
    }

    /// A private session can own a lane, file and shell without having an index entry. Do not
    /// turn the layout into an indirect history of its local identifiers and paths.
    pub fn for_storage(self, durable: impl Fn(&str) -> bool) -> Self {
        self.retaining(&|tab| match tab {
            Tab::File { session, .. } | Tab::Lane { session } | Tab::ReviewDiff { session } | Tab::PullRequest { session } | Tab::LinkedItems { session } | Tab::Subagents { session } => {
                durable(session)
            }
            Tab::Terminal { terminal } => terminal.rsplit_once('-').is_none_or(|(id, _)| id == "shell" || durable(id)),
            _ => true,
        })
    }

    fn retaining(mut self, keep: &dyn Fn(&Tab) -> bool) -> Self {
        self.center = prune(self.center, keep).unwrap_or(Node::Tabs { tabs: Vec::new(), active: 0 });
        for dock in [&mut self.left, &mut self.right, &mut self.bottom] {
            *dock = dock.take().map(|dock| Dock { node: prune(dock.node, keep).unwrap_or(Node::Tabs { tabs: Vec::new(), active: 0 }), ..dock });
        }
        self
    }

    /// The layout made fit to show: tabs whose session or terminal is gone dropped, groups left empty removed, and
    /// the chat, diff, files and overview put back where a layout saved while one was popped out has no place for it.
    pub fn restored(mut self, session_exists: impl Fn(&str) -> bool, terminal_exists: impl Fn(&str) -> bool) -> Layout {
        let keep = |tab: &Tab| match tab {
            Tab::Lane { session } | Tab::File { session, .. } | Tab::ReviewDiff { session } | Tab::PullRequest { session } | Tab::LinkedItems { session } | Tab::Subagents { session } => {
                session_exists(session)
            }
            Tab::Terminal { terminal } => terminal_exists(terminal),
            Tab::Browser { .. } | Tab::Device { .. } => false,
            _ => true,
        };
        self = self.retaining(&keep);
        if !self.contains(&Tab::Chat) {
            first_group(&mut self.center).insert(0, Tab::Chat);
        }
        for tab in [Tab::Diff, Tab::Files, Tab::Overview] {
            if !self.contains(&tab) {
                let right = self.right.get_or_insert_with(|| Dock { node: Node::Tabs { tabs: Vec::new(), active: 0 }, size: RIGHT_WIDTH, open: true });
                first_group(&mut right.node).push(tab);
            }
        }
        self
    }

    pub fn contains(&self, tab: &Tab) -> bool {
        self.nodes().any(|node| matches!(node, Node::Tabs { tabs, .. } if tabs.contains(tab)))
    }

    /// The sessions of the lanes, in layout order.
    pub fn lanes(&self) -> Vec<String> {
        let mut lanes = Vec::new();
        for node in self.nodes() {
            if let Node::Tabs { tabs, .. } = node {
                lanes.extend(tabs.iter().filter_map(|tab| match tab {
                    Tab::Lane { session } => Some(session.clone()),
                    _ => None,
                }));
            }
        }
        lanes
    }

    fn nodes(&self) -> impl Iterator<Item = &Node> {
        let mut stack: Vec<&Node> =
            [Some(&self.center), self.left.as_ref().map(|dock| &dock.node), self.right.as_ref().map(|dock| &dock.node), self.bottom.as_ref().map(|dock| &dock.node)].into_iter().flatten().collect();
        std::iter::from_fn(move || {
            let node = stack.pop()?;
            if let Node::Split { children, .. } = node {
                stack.extend(children);
            }
            Some(node)
        })
    }
}

/// `node` without the tabs `keep` refuses; None when nothing is left. A split left with one child becomes that child.
fn prune(node: Node, keep: &dyn Fn(&Tab) -> bool) -> Option<Node> {
    match node {
        Node::Tabs { tabs, active } => {
            let removed_before = tabs.iter().take(active).filter(|tab| !keep(tab)).count();
            let tabs: Vec<Tab> = tabs.into_iter().filter(|tab| keep(tab)).collect();
            let active = active.saturating_sub(removed_before).min(tabs.len().saturating_sub(1));
            (!tabs.is_empty()).then_some(Node::Tabs { tabs, active })
        }
        Node::Split { axis, sizes, children } => {
            let (sizes, mut children): (Vec<u32>, Vec<Node>) = sizes.into_iter().zip(children).filter_map(|(size, child)| Some((size, prune(child, keep)?))).unzip();
            match children.len() {
                0 => None,
                1 => children.pop(),
                _ => Some(Node::Split { axis, sizes, children }),
            }
        }
    }
}

/// The tabs of the first group in `node`, top left first.
fn first_group(node: &mut Node) -> &mut Vec<Tab> {
    match node {
        Node::Tabs { tabs, .. } => tabs,
        Node::Split { children, .. } => first_group(&mut children[0]),
    }
}

/// The gpui kit's `DockAreaState`: `center` and `left_dock`, `right_dock`, `bottom_dock` of `{panel, size, open}`,
/// each panel `{panel_name, info, children}` where `info` is `{"tabs": {"active_index"}}`, `{"stack": {"sizes",
/// "axis"}}` (axis 0 is a row) or `{"panel": <the tab's own state>}`.
fn from_gpui(record: &Value) -> Option<Layout> {
    let dock = |key: &str| {
        let dock = record.get(key).filter(|dock| !dock.is_null())?;
        Some(Dock { node: gpui_node(&dock["panel"]).unwrap_or(Node::Tabs { tabs: Vec::new(), active: 0 }), size: dock["size"].as_f64()?.round() as u32, open: dock["open"].as_bool()? })
    };
    Some(Layout { center: gpui_node(&record["center"])?, left: dock("left_dock"), right: dock("right_dock"), bottom: dock("bottom_dock") })
}

fn gpui_node(panel: &Value) -> Option<Node> {
    let children = || panel["children"].as_array().into_iter().flatten();
    let info = &panel["info"];
    if let Some(tabs) = info.get("tabs") {
        let active = tabs["active_index"].as_u64().unwrap_or(0) as usize;
        let read: Vec<Option<Tab>> = children().map(gpui_tab).collect();
        let dropped_before = read.iter().take(active).filter(|tab| tab.is_none()).count();
        let tabs: Vec<Tab> = read.into_iter().flatten().collect();
        let active = (active - dropped_before).min(tabs.len().saturating_sub(1));
        return Some(Node::Tabs { tabs, active });
    }
    if let Some(stack) = info.get("stack") {
        let axis = if stack["axis"].as_u64() == Some(1) { Axis::Column } else { Axis::Row };
        let sizes = stack["sizes"].as_array().into_iter().flatten().map(|size| size.as_f64().unwrap_or(1.).round() as u32).collect();
        return Some(Node::Split { axis, sizes, children: children().filter_map(gpui_node).collect() });
    }
    // A lone panel where a group was expected.
    gpui_tab(panel).map(|tab| Node::Tabs { tabs: vec![tab], active: 0 })
}

/// A browser tab is not restored, as in the gpui ADE: it would start a web view before anything asked for one.
fn gpui_tab(panel: &Value) -> Option<Tab> {
    let state = &panel["info"]["panel"];
    let text = |key: &str| state[key].as_str().map(String::from);
    match panel["panel_name"].as_str()? {
        "Chat" => Some(Tab::Chat),
        "Diff" => Some(Tab::Diff),
        "Files" => Some(Tab::Files),
        "Overview" => Some(Tab::Overview),
        "Terminal" => Some(Tab::Terminal { terminal: text("terminal")? }),
        "Lane" => Some(Tab::Lane { session: text("session")? }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tabs(active: usize, panels: Vec<Value>) -> Value {
        json!({"panel_name": "TabPanel", "info": {"tabs": {"active_index": active}}, "children": panels})
    }

    fn tab(name: &str) -> Value {
        json!({"panel_name": name, "info": {"panel": null}, "children": []})
    }

    /// The record of `a_layout_with_two_splits_and_a_focused_tab_comes_back_after_a_reopen` in `store.rs`, as the gpui
    /// ADE writes it, with a lane and a browser tab beside the chat.
    fn gpui_record() -> Value {
        let terminal = json!({"panel_name": "Terminal", "info": {"panel": {"terminal": "0123-shell-1"}}, "children": []});
        let lane = json!({"panel_name": "Lane", "info": {"panel": {"session": "second"}}, "children": []});
        let right = json!({"panel_name": "StackPanel", "info": {"stack": {"sizes": [300.0, 200.0], "axis": 1}}, "children": [tabs(1, vec![tab("Diff"), tab("Files")]), tabs(0, vec![terminal])]});
        let center = json!({"panel_name": "StackPanel", "info": {"stack": {"sizes": [700.0, 500.0], "axis": 0}}, "children": [tabs(1, vec![tab("Browser"), tab("Chat"), lane]), right]});
        json!({"version": 1, "center": center, "bottom_dock": {"panel": tabs(0, Vec::new()), "placement": "Bottom", "size": 240.0, "open": false}})
    }

    #[test]
    fn legacy_reader_maps_nested_splits_and_keeps_the_source_version() {
        let v1 = gpui_record();
        assert_eq!(Layout::for_gpui(v1.clone()), Some(v1.clone()));
        let mut layout = Layout::read(&v1).unwrap();
        layout.left = Some(Dock { node: Node::Tabs { tabs: vec![Tab::Overview], active: 0 }, size: 252, open: true });
        let saved = layout.record();
        let projected = Layout::for_gpui(saved.clone()).unwrap();
        assert_eq!(Layout::read(&projected), Some(layout));
        assert_eq!(projected["bottom_dock"]["placement"], "bottom");
        assert_eq!(saved["version"], VERSION);
        assert!(Layout::for_gpui(json!({"version":3})).is_none());
    }

    #[test]
    fn only_durable_documents_and_chat_lanes_reach_the_index() {
        let saved = json!({"version": VERSION, "layout":{
            "center":{"kind":"tabs","tabs":[{"kind":"chat"}],"active":0},
            "right":{"node":{"kind":"tabs","tabs":[
                {"kind":"file","id":"a","session":"temporary","path":"sensitive.pdf","document":false},
                {"kind":"file","id":"b","session":"kept","path":"source.txt","document":false,"line":34},
                {"kind":"lane","session":"temporary"},
                {"kind":"terminal","terminal":"temporary-1234"}
            ],"active":1},"open":true,"size":540},"left":null,"bottom": null
        }});
        let read = Layout::read(&saved).unwrap();
        let record = read.for_storage(|session| session == "kept").record();
        assert!(!record.to_string().contains("temporary"));
        assert!(!record.to_string().contains("sensitive.pdf"));
        let tabs = &record["layout"]["right"]["node"];
        assert_eq!(tabs["active"], 0);
        assert_eq!(tabs["tabs"][0]["path"], "source.txt");
        assert_eq!(tabs["tabs"][0]["line"], 34);
        let reopened = Layout::read(&record).unwrap().restored(|_| false, |_| false);
        assert!(!reopened.record().to_string().contains("source.txt"));
    }

    #[test]
    fn a_device_is_not_reconnected_by_opening_a_saved_window() {
        let saved = serde_json::json!({"version": VERSION, "layout":{
            "center":{"kind":"tabs","tabs":[{"kind":"chat"}],"active":0},
            "right":{"node":{"kind":"tabs","tabs":[{"kind":"device"},{"kind":"diff"}],"active":0},"open":true,"size":540},
            "left": null,"bottom": null
        }});
        let read = Layout::read(&saved).expect("a device tab can be saved alongside a diff");
        let restored = read.restored(|_| true, |_| true);
        assert!(restored.contains(&Tab::Diff));
        assert!(!restored.record().to_string().contains("device"));
    }

    #[test]
    fn optional_views_keep_only_a_durable_existing_owner() {
        let views = |id: &str| [Tab::ReviewDiff { session: id.into() }, Tab::PullRequest { session: id.into() }, Tab::LinkedItems { session: id.into() }, Tab::Subagents { session: id.into() }];
        let mut tabs = vec![Tab::Chat];
        for id in ["private", "gone", "owner"] {
            tabs.extend(views(id));
        }
        let layout = Layout { center: Node::Tabs { tabs, active: 12 }, ..Layout::default() };
        let saved = layout.for_storage(|id| id != "private").record();
        assert!(!saved.to_string().contains("private"));
        let restored = Layout::read(&saved).unwrap().restored(|id| id == "owner", |_| false);
        assert!(views("owner").iter().all(|tab| restored.contains(tab)));
        assert!(views("gone").iter().all(|tab| !restored.contains(tab)));
        assert!(restored.contains(&Tab::Diff));
    }

    #[test]
    fn a_private_browser_is_a_live_tab_and_does_not_restore_on_reopen() {
        let layout = Layout { center: Node::Tabs { tabs: vec![Tab::Chat, Tab::Browser { instance: None, profile: Some("incognito".into()) }], active: 1 }, ..Layout::default() };
        let saved = layout.record();
        let layout = Layout::read(&saved).unwrap();
        assert!(layout.contains(&Tab::Browser { instance: None, profile: Some("incognito".into()) }));
        let restored = layout.restored(|_| true, |_| true);
        assert_eq!(restored.center, Node::Tabs { tabs: vec![Tab::Chat], active: 0 });
    }

    #[test]
    fn a_layout_the_gpui_ade_wrote_reads_with_its_splits_tabs_and_docks() {
        let layout = Layout::read(&gpui_record()).expect("the gpui record did not read");
        let group = |tabs: Vec<Tab>, active| Node::Tabs { tabs, active };
        let expected = Node::Split {
            axis: Axis::Row,
            sizes: vec![700, 500],
            children: vec![
                group(vec![Tab::Chat, Tab::Lane { session: "second".into() }], 0),
                Node::Split { axis: Axis::Column, sizes: vec![300, 200], children: vec![group(vec![Tab::Diff, Tab::Files], 1), group(vec![Tab::Terminal { terminal: "0123-shell-1".into() }], 0)] },
            ],
        };
        assert_eq!(layout.center, expected);
        assert_eq!(layout.bottom, Some(Dock { node: group(Vec::new(), 0), size: 240, open: false }));
        assert_eq!(layout.right, None);
    }

    #[test]
    fn a_saved_layout_reads_back_and_the_gpui_ade_skips_it() {
        let layout = Layout::read(&gpui_record()).unwrap();
        assert_eq!(Layout::read(&layout.record()), Some(layout.clone()));
        assert_eq!(layout.record()["version"], json!(2), "the gpui ADE reads version 1 only");
        assert_eq!(Layout::read(&json!({"version": 3})), None);
    }

    #[test]
    fn restoring_drops_gone_lanes_and_terminals_and_puts_back_the_popped_out_chat() {
        let layout = Layout::read(&gpui_record()).unwrap();
        let restored = layout.clone().restored(|session| session == "second", |_| false);
        assert_eq!(restored.lanes(), vec!["second".to_string()]);
        assert!(!restored.contains(&Tab::Terminal { terminal: "0123-shell-1".into() }));
        assert!(restored.contains(&Tab::Overview), "the overview the gpui layout lacked is back");
        let Node::Split { children, .. } = &restored.center else { panic!("the center lost its split: {:?}", restored.center) };
        assert_eq!(children[1], Node::Tabs { tabs: vec![Tab::Diff, Tab::Files], active: 1 }, "the emptied terminal group stayed");

        let popped = Layout { center: Node::Tabs { tabs: vec![Tab::Lane { session: "gone".into() }], active: 0 }, ..Layout::default() };
        let restored = popped.restored(|_| false, |_| false);
        assert_eq!(restored.center, Node::Tabs { tabs: vec![Tab::Chat], active: 0 });
    }
}
