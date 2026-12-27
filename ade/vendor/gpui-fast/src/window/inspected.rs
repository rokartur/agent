//! Agent's change: what a frame drew, for the end to end tests. Every element with an id or a role and every text, in
//! the order they stand in the tree, with its accessibility node. The accessibility tree itself has neither the texts
//! nor the elements without a role, and it is built only while assistive technology listens.

use crate::{Bounds, FocusHandle, Pixels, Point, WeakFocusHandle, Window};

/// One element or text of the frame.
pub struct InspectedNode {
    /// Its place among `Window::inspected` of the element it stands in.
    pub parent: Option<usize>,
    /// The last part of its element id.
    pub id: Option<String>,
    /// Its role, name and states, when it has a role.
    pub node: Option<accesskit::Node>,
    /// What it was given with `InteractiveElement::data`.
    pub data: Vec<(&'static str, String)>,
    /// The words it draws, when it is a text.
    pub text: Option<String>,
    /// Where it stands in the window.
    pub bounds: Bounds<Pixels>,
    /// The part of the window it can draw in.
    pub clip: Bounds<Pixels>,
    /// What to focus for it, when it takes the focus.
    pub focus: Option<WeakFocusHandle>,
    /// Where it is scrolled to and how far it can be, when it scrolls.
    pub scroll: Option<(Point<Pixels>, Point<Pixels>)>,
    /// Whether it has the focus.
    pub focused: bool,
}

#[derive(Default)]
pub(crate) struct Inspection {
    pub(crate) on: bool,
    nodes: Vec<InspectedNode>,
    covered: Vec<String>,
    open: Vec<usize>,
}

impl Window {
    /// Records what each following frame draws. A view drawn again from the last frame records nothing, so call
    /// `refresh` before the frame to read.
    pub fn inspect(&mut self, on: bool) {
        self.inspection.on = on;
    }

    /// What the last frame drew, outer elements before what stands in them.
    pub fn inspected(&self) -> &[InspectedNode] {
        &self.inspection.nodes
    }

    /// The words the last frame painted over, see `App::cover_text`.
    pub fn inspected_covers(&self) -> &[String] {
        &self.inspection.covered
    }

    #[cfg(any(test, all(debug_assertions, feature = "test-support")))]
    pub(crate) fn inspects_covers(&mut self, text: &str, runs: &[crate::DecorationRun]) {
        if !self.inspection.on {
            return;
        }
        let mut start = 0;
        for run in runs {
            let end = start + run.len as usize;
            if run.background_color.is_some() {
                self.inspection.covered.push(text[start..end].into());
            }
            start = end;
        }
    }

    pub(crate) fn inspection_begins(&mut self) {
        self.inspection.nodes.clear();
        self.inspection.covered.clear();
        self.inspection.open.clear();
    }

    pub(crate) fn inspection_opens(&mut self, id: Option<String>, node: Option<accesskit::Node>, data: Vec<(&'static str, String)>, bounds: Bounds<Pixels>) {
        let index = self.inspected_node(id, node, None, bounds);
        self.inspection.nodes[index].data = data;
        self.inspection.open.push(index);
    }

    pub(crate) fn inspection_closes(&mut self) {
        self.inspection.open.pop();
    }

    pub(crate) fn inspects_text(&mut self, text: &str, bounds: Bounds<Pixels>) {
        if self.inspection.on {
            self.inspected_node(None, None, Some(text.into()), bounds);
        }
    }

    pub(crate) fn inspects_focus(&mut self, focus: &FocusHandle, focused: bool) {
        if let Some(node) = self.inspection.open.last().and_then(|index| self.inspection.nodes.get_mut(*index)) {
            node.focus = Some(focus.downgrade());
            node.focused = focused;
        }
    }

    pub(crate) fn inspects_scroll(&mut self, offset: Point<Pixels>, most: Point<Pixels>) {
        if let Some(node) = self.inspection.open.last().and_then(|index| self.inspection.nodes.get_mut(*index)) {
            node.scroll = Some((offset, most));
        }
    }

    /// Where to come back to when what follows is laid out again: see `transact`.
    pub(crate) fn inspection_index(&self) -> (usize, usize) {
        (self.inspection.nodes.len(), self.inspection.open.len())
    }

    pub(crate) fn inspection_returns(&mut self, (nodes, open): (usize, usize)) {
        self.inspection.nodes.truncate(nodes);
        self.inspection.open.truncate(open);
    }

    fn inspected_node(&mut self, id: Option<String>, node: Option<accesskit::Node>, text: Option<String>, bounds: Bounds<Pixels>) -> usize {
        let clip = self.content_mask().bounds;
        let parent = self.inspection.open.last().copied();
        self.inspection.nodes.push(InspectedNode { parent, id, node, data: Vec::new(), text, bounds, clip, focus: None, scroll: None, focused: false });
        self.inspection.nodes.len() - 1
    }
}
