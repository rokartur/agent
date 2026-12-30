//! The window's panes as a plain tree: groups of tabs in splits, in the center and three docks. The index keeps it as
//! its layout record; a record Agent 0.1.138 and older wrote (version 1) reads into the same tree.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Native tree version; Agent 0.1.138 and older wrote 1.
const VERSION: u64 = 2;
/// Only new layouts use the panel defaults. Saved sizes survive migration.
const RIGHT_WIDTH: u32 = 540;
const BOTTOM_HEIGHT: u32 = 280;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Layout {
    pub center: Node,
    pub left: Option<Dock>,
    /// The panel of the thread in front, which `panels` holds too. A layout without `panels` had this one for every thread.
    pub right: Option<Dock>,
    pub bottom: Option<Dock>,
    /// The right panel of each thread, by its session.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub panels: BTreeMap<String, Dock>,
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
    /// reaches the phone page typed as nullable, for NaN.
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
    // These views follow their original conversation. A thread's own diff is `Diff`.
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
        /// Open the local HTML viewer, which has no way to call the app.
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
            right: Some(Dock { node: tabs(Vec::new()), size: RIGHT_WIDTH, open: false }),
            bottom: Some(Dock { node: tabs(Vec::new()), size: BOTTOM_HEIGHT, open: false }),
            panels: BTreeMap::new(),
        }
    }
}

impl Layout {
    /// The layout a record holds: this app's own, or one 0.1.138 and older wrote. None for one neither reads.
    pub fn read(record: &Value) -> Option<Layout> {
        match record["version"].as_u64() {
            Some(VERSION) => serde_json::from_value(record["layout"].clone()).ok(),
            Some(1) => from_v1(record),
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
    pub fn for_storage(mut self, durable: impl Fn(&str) -> bool) -> Self {
        self.panels.retain(|session, _| durable(session));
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
            *dock = dock.take().map(|dock| dock.retaining(keep));
        }
        self.panels = self.panels.into_iter().map(|(session, dock)| (session, dock.retaining(keep))).collect();
        self
    }

    /// The layout made fit to show: panels and tabs whose session or terminal is gone dropped, groups left empty removed,
    /// and the chat put back where a layout saved while it was popped out has no place for it.
    pub fn restored(mut self, session_exists: impl Fn(&str) -> bool, terminal_exists: impl Fn(&str) -> bool) -> Layout {
        let keep = |tab: &Tab| match tab {
            Tab::Lane { session } | Tab::File { session, .. } | Tab::ReviewDiff { session } | Tab::PullRequest { session } | Tab::LinkedItems { session } | Tab::Subagents { session } => {
                session_exists(session)
            }
            Tab::Terminal { terminal } => terminal_exists(terminal),
            Tab::Browser { .. } | Tab::Device { .. } => false,
            _ => true,
        };
        self.panels.retain(|session, _| session_exists(session));
        self = self.retaining(&keep);
        if !self.contains(&Tab::Chat) {
            first_group(&mut self.center).insert(0, Tab::Chat);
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

impl Dock {
    /// Without the tabs `keep` refuses; one they leave empty is closed.
    fn retaining(self, keep: &dyn Fn(&Tab) -> bool) -> Dock {
        let was_empty = matches!(&self.node, Node::Tabs { tabs, .. } if tabs.is_empty());
        match prune(self.node, keep) {
            Some(node) => Dock { node, ..self },
            None => Dock { node: Node::Tabs { tabs: Vec::new(), active: 0 }, open: self.open && was_empty, ..self },
        }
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

/// The record of 0.1.138 and older: `center` and `left_dock`, `right_dock`, `bottom_dock` of `{panel, size, open}`,
/// each panel `{panel_name, info, children}` where `info` is `{"tabs": {"active_index"}}`, `{"stack": {"sizes",
/// "axis"}}` (axis 0 is a row) or `{"panel": <the tab's own state>}`.
fn from_v1(record: &Value) -> Option<Layout> {
    let dock = |key: &str| {
        let dock = record.get(key).filter(|dock| !dock.is_null())?;
        Some(Dock { node: v1_node(&dock["panel"]).unwrap_or(Node::Tabs { tabs: Vec::new(), active: 0 }), size: dock["size"].as_f64()?.round() as u32, open: dock["open"].as_bool()? })
    };
    Some(Layout { center: v1_node(&record["center"])?, left: dock("left_dock"), right: dock("right_dock"), bottom: dock("bottom_dock"), panels: BTreeMap::new() })
}

fn v1_node(panel: &Value) -> Option<Node> {
    let children = || panel["children"].as_array().into_iter().flatten();
    let info = &panel["info"];
    if let Some(tabs) = info.get("tabs") {
        let active = tabs["active_index"].as_u64().unwrap_or(0) as usize;
        let read: Vec<Option<Tab>> = children().map(v1_tab).collect();
        let dropped_before = read.iter().take(active).filter(|tab| tab.is_none()).count();
        let tabs: Vec<Tab> = read.into_iter().flatten().collect();
        let active = (active - dropped_before).min(tabs.len().saturating_sub(1));
        return Some(Node::Tabs { tabs, active });
    }
    if let Some(stack) = info.get("stack") {
        let axis = if stack["axis"].as_u64() == Some(1) { Axis::Column } else { Axis::Row };
        let sizes = stack["sizes"].as_array().into_iter().flatten().map(|size| size.as_f64().unwrap_or(1.).round() as u32).collect();
        return Some(Node::Split { axis, sizes, children: children().filter_map(v1_node).collect() });
    }
    // A lone panel where a group was expected.
    v1_tab(panel).map(|tab| Node::Tabs { tabs: vec![tab], active: 0 })
}

/// A browser tab is not restored: it would start a web view before anything asked for one.
fn v1_tab(panel: &Value) -> Option<Tab> {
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

    #[test]
    fn each_thread_has_a_panel_until_its_session_is_gone_and_one_left_empty_is_closed() {
        let panel = |tabs: Vec<Tab>| Dock { node: Node::Tabs { tabs, active: 0 }, size: 540, open: true };
        let panels = [("owner", vec![Tab::Files]), ("private", vec![Tab::Files]), ("gone", vec![Tab::Diff]), ("page", vec![Tab::Browser { instance: None, profile: None }]), ("chooser", Vec::new())];
        let layout = Layout { panels: panels.map(|(id, tabs)| (id.to_string(), panel(tabs))).into(), ..Layout::default() };
        let record = layout.for_storage(|id| id != "private").record();
        assert!(!record.to_string().contains("private"));
        let restored = Layout::read(&record).unwrap().restored(|id| id != "gone", |_| false).panels;
        assert_eq!(restored.keys().collect::<Vec<_>>(), ["chooser", "owner", "page"]);
        assert_eq!(restored["owner"], panel(vec![Tab::Files]));
        assert_eq!((restored["page"].open, restored["chooser"].open), (false, true));
        assert!(!Layout::default().record().to_string().contains("panels"), "an older Agent sees the layout it knows");
    }
}
