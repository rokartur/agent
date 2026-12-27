//! The map of linked environments as numbers (`linked-hosts-model.ts`): this computer in the middle, the others on a
//! ring around it, and how the frame moves over them.

use std::f32::consts::{PI, TAU};

use ade_host::linked_hosts::{Access, LinkedHostsView};

use super::model::{inbound_status, link_status};
use crate::ui::kit::badge::Tone;

/// This computer's node.
pub const LOCAL: &str = "local";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Local,
    /// This computer links to it.
    Out,
    /// It is linked to this one.
    In,
    Both,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: String,
    pub label: String,
    pub icon: String,
    pub kind: Kind,
    pub tone: Tone,
    pub detail: String,
    pub x: f32,
    pub y: f32,
}

/// A line from the computer that works to the one it works on, as thick as the access it has there.
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub id: String,
    pub from: String,
    pub to: String,
    pub access: Access,
    pub tone: Tone,
}

impl Edge {
    pub fn width(&self) -> f32 {
        match self.access {
            Access::ReadOnly => 1.,
            Access::Ask => 1.5,
            Access::AcceptEdits => 2.,
            Access::Auto => 2.5,
            Access::Full => 3.5,
        }
    }
}

/// This computer first, then every computer it links to or that links to it, each once.
pub fn map_of(view: &LinkedHostsView) -> (Vec<Node>, Vec<Edge>) {
    let mut others: Vec<(String, Node)> = Vec::new();
    let mut edges = Vec::new();
    let key = |environment: &str, id: &str| if environment.is_empty() { id.to_string() } else { environment.to_string() };
    for link in &view.links {
        let (tone, detail) = link_status(link);
        let node = Node { id: link.id.clone(), label: link.label.clone(), icon: link.icon.clone(), kind: Kind::Out, tone, detail, x: 0., y: 0. };
        let key = key(&link.environment, &link.id);
        match others.iter_mut().find(|(known, _)| *known == key) {
            Some((_, known)) => *known = node,
            None => others.push((key, node)),
        }
        edges.push(Edge { id: format!("out:{}", link.id), from: LOCAL.into(), to: link.id.clone(), access: link.access, tone });
    }
    for inbound in &view.inbound {
        let (key, edge) = (key(&inbound.environment, &inbound.id), format!("in:{}", inbound.id));
        let id = match others.iter_mut().find(|(known, _)| *known == key) {
            Some((_, node)) => {
                node.kind = Kind::Both;
                node.id.clone()
            }
            None => {
                let detail = inbound_status(inbound, view.now);
                others.push((key, Node { id: edge.clone(), label: inbound.label.clone(), icon: String::new(), kind: Kind::In, tone: Tone::Neutral, detail, x: 0., y: 0. }));
                edge.clone()
            }
        };
        edges.push(Edge { id: edge, from: id, to: LOCAL.into(), access: inbound.access, tone: Tone::Neutral });
    }
    let label = if view.name.is_empty() { "This computer".into() } else { view.name.clone() };
    let local = Node { id: LOCAL.into(), label, icon: "desktop".into(), kind: Kind::Local, tone: Tone::Success, detail: "This computer".into(), x: 0., y: 0. };
    let count = others.len() as f32;
    let radius = (count * 34.).max(150.);
    let ring = others.into_iter().enumerate().map(|(at, (_, node))| {
        let angle = -PI / 2. + TAU * at as f32 / count;
        Node { x: (angle.cos() * radius).round(), y: (angle.sin() * radius).round(), ..node }
    });
    (std::iter::once(local).chain(ring).collect(), edges)
}

/// The ids of the nodes whose name holds `query`, any case; None for an empty query, which names none in particular.
pub fn matches(nodes: &[Node], query: &str) -> Option<Vec<String>> {
    let wanted = query.trim().to_lowercase();
    (!wanted.is_empty()).then(|| nodes.iter().filter(|node| node.label.to_lowercase().contains(&wanted)).map(|node| node.id.clone()).collect())
}

/// How the map stands in its frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}

impl Place {
    /// All of `nodes` in a frame of this size, centred, with a margin of 60.
    pub fn fit(nodes: &[Node], width: f32, height: f32) -> Place {
        const MARGIN: f32 = 60.;
        let span = |of: fn(&Node) -> f32| {
            let (low, high) = nodes.iter().map(of).fold((f32::MAX, f32::MIN), |(low, high), value| (low.min(value), high.max(value)));
            if low > high { (-MARGIN, MARGIN) } else { (low - MARGIN, high + MARGIN) }
        };
        let ((left, right), (top, bottom)) = (span(|node| node.x), span(|node| node.y));
        let scale = (width / (right - left)).min(height / (bottom - top)).clamp(0.25, 1.5);
        Place { scale, x: width / 2. - (left + right) / 2. * scale, y: height / 2. - (top + bottom) / 2. * scale }
    }

    /// Zoomed by `factor` around a point of the frame, which stays where it is.
    pub fn zoom(self, factor: f32, at: (f32, f32)) -> Place {
        let scale = (self.scale * factor).clamp(0.25, 4.);
        let applied = scale / self.scale;
        Place { scale, x: at.0 - (at.0 - self.x) * applied, y: at.1 - (at.1 - self.y) * applied }
    }

    /// Where a node stands in the frame.
    pub fn of(self, node: &Node) -> (f32, f32) {
        (node.x * self.scale + self.x, node.y * self.scale + self.y)
    }
}

/// The nodes inside a rectangle drawn on the frame.
pub fn in_rectangle(nodes: &[Node], place: Place, from: (f32, f32), to: (f32, f32)) -> Vec<String> {
    let (left, right, top, bottom) = (from.0.min(to.0), from.0.max(to.0), from.1.min(to.1), from.1.max(to.1));
    let inside = |node: &&Node| {
        let (x, y) = place.of(node);
        x >= left && x <= right && y >= top && y <= bottom
    };
    nodes.iter().filter(inside).map(|node| node.id.clone()).collect()
}

/// The next node from `current` in the direction of an arrow key, by angle and distance; None when none lies that way.
pub fn next(nodes: &[Node], current: Option<&str>, key: &str) -> Option<String> {
    let Some(from) = nodes.iter().find(|node| Some(node.id.as_str()) == current) else { return nodes.first().map(|node| node.id.clone()) };
    let (dx, dy) = match key {
        "up" => (0., -1.),
        "down" => (0., 1.),
        "left" => (-1., 0.),
        _ => (1., 0.),
    };
    let score = |node: &Node| {
        let (vx, vy) = (node.x - from.x, node.y - from.y);
        let along = vx * dx + vy * dy;
        (along > 0.).then(|| along + 2. * (vx * dy - vy * dx).abs())
    };
    nodes.iter().filter(|node| node.id != from.id).filter_map(|node| Some((score(node)?, node))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, node)| node.id.clone())
}

#[cfg(test)]
mod tests {
    use ade_host::linked_hosts::{InboundView, LinkView};

    use super::super::model::tests::{inbound, link, linked};
    use super::*;

    fn node(id: &str, x: f32, y: f32) -> Node {
        Node { id: id.into(), label: id.into(), icon: String::new(), kind: Kind::Out, tone: Tone::Success, detail: String::new(), x, y }
    }

    #[test]
    fn this_computer_is_in_the_middle_and_each_other_one_once_on_a_ring() {
        let both = LinkView { id: "l2".into(), environment: "env-laptop".into(), label: "Laptop here".into(), access: Access::Full, ..link() };
        let tablet = InboundView { id: "i2".into(), environment: "env-tablet".into(), label: "Tablet".into(), access: Access::ReadOnly, ..inbound() };
        let (nodes, edges) = map_of(&LinkedHostsView { links: vec![link(), both], inbound: vec![inbound(), tablet], ..linked() });
        let shown: Vec<_> = nodes.iter().map(|node| (node.id.as_str(), node.kind)).collect();
        assert_eq!(shown, [(LOCAL, Kind::Local), ("l1", Kind::Out), ("l2", Kind::Both), ("in:i2", Kind::In)]);
        let lines: Vec<_> = edges.iter().map(|edge| (edge.from.as_str(), edge.to.as_str())).collect();
        assert_eq!(lines, [(LOCAL, "l1"), (LOCAL, "l2"), ("l2", LOCAL), ("in:i2", LOCAL)]);
        assert!(edges[1].width() > edges[0].width() && edges[3].width() < edges[2].width());
        assert!(nodes[1..].iter().all(|node| node.x.hypot(node.y).round() == 150.), "the others on one ring");
    }

    #[test]
    fn search_fit_and_zoom() {
        let (nodes, _) = map_of(&linked());
        assert_eq!(matches(&nodes, "stu"), Some(vec!["l1".to_string()]));
        assert_eq!(matches(&nodes, " "), None);
        let place = Place::fit(&nodes, 640., 360.);
        assert!(nodes.iter().map(|node| place.of(node)).all(|(x, y)| (0. ..=640.).contains(&x) && (0. ..=360.).contains(&y)));
        let zoomed = place.zoom(2., (100., 50.));
        assert_eq!(zoomed.scale, place.scale * 2.);
        // The point under the pointer stays under it.
        let (x, y) = ((100. - place.x) / place.scale, (50. - place.y) / place.scale);
        assert!((x * zoomed.scale + zoomed.x - 100.).abs() < 0.01 && (y * zoomed.scale + zoomed.y - 50.).abs() < 0.01);
        assert_eq!((place.zoom(1000., (0., 0.)).scale, place.zoom(0.0001, (0., 0.)).scale), (4., 0.25));
    }

    #[test]
    fn a_rectangle_selects_what_it_covers_and_the_arrows_move_to_the_nearest_that_way() {
        let nodes = [node(LOCAL, 0., 0.), node("up", 0., -100.), node("right", 100., 10.)];
        let place = Place { x: 200., y: 200., scale: 1. };
        assert_eq!(in_rectangle(&nodes, place, (250., 150.), (350., 250.)), ["right"]);
        assert_eq!(in_rectangle(&nodes, place, (350., 250.), (150., 50.)).len(), 3);
        assert_eq!(next(&nodes, Some(LOCAL), "up").as_deref(), Some("up"));
        assert_eq!(next(&nodes, Some(LOCAL), "right").as_deref(), Some("right"));
        assert_eq!(next(&nodes, Some(LOCAL), "left"), None);
        assert_eq!(next(&nodes, None, "down").as_deref(), Some(LOCAL), "the first key lands on this computer");
    }
}
