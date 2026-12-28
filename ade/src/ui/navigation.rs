//! Where the window stands: the conversation in front and the ones visited before and after it, and the sizes of the
//! sidebar, the right panel and the lane of the chat. The sizes keep the keys and forms the web interface stored.

use std::collections::{BTreeMap, HashSet};

use ade_host::window::SessionInfo;
use gpui_kit::{App, Global};

use crate::storage;
use crate::ui::workspace::title::INSET;

/// A window narrower than this shows the sidebar over the panes.
pub const COMPACT: f32 = 768.;
/// A window narrower than this shows the right panel over the panes: `(max-width: 980px)`.
pub const SHEET: f32 = 980.;
pub const SIDEBAR_WIDTH: f32 = 256.;
/// What the panes keep beside the sidebar, as in T3 Code.
const BESIDE_SIDEBAR: f32 = 640.;
/// The buttons in the sidebar's head: they stay whole beside the window's lights.
const HEAD: f32 = INSET + 28. + 28. + 4. + 28. + 4. + 28. + 12.;
const SIDEBAR_SIZE: &str = "agent:sidebar-width";
const SIDEBAR_OPEN: &str = "agent:sidebar-open";
const LAST_SESSION: &str = "agent.workspace.active-session.v1";

pub const PANEL_WIDTH: f32 = 540.;
pub const MIN_PANEL_WIDTH: f32 = 360.;
const MIN_BOTTOM_HEIGHT: f32 = 180.;
/// A chat's composer with its margins.
const ABOVE_BOTTOM: f32 = 160.;

/// The narrowest and the widest the sidebar gets in a window of `viewport`, as in T3 Code: 13 letters' height of the
/// `interface` at least, and the buttons of its head.
pub fn sidebar_limits(viewport: f32, interface: f32) -> (f32, f32) {
    let least = (13. * interface).max(208.).max(HEAD).ceil();
    (least, (viewport.floor() - BESIDE_SIDEBAR).max(least))
}

/// The sidebar closes once it is dragged past three quarters of its least width.
pub fn sidebar_collapses((least, _): (f32, f32)) -> f32 {
    least / 4.
}

/// The sidebar's stored width and whether it is open. Neither a narrow window nor a drawer over the panes changes them.
pub fn sidebar(cx: &App) -> (f32, bool) {
    let width = storage::get(SIDEBAR_SIZE, cx).and_then(|width| width.trim().parse::<f32>().ok()).filter(|width| width.is_finite() && *width > 0.);
    (width.unwrap_or(SIDEBAR_WIDTH), storage::get(SIDEBAR_OPEN, cx).as_deref() != Some("false"))
}

pub fn store_sidebar_width(width: f32, cx: &mut App) {
    storage::set(SIDEBAR_SIZE, width.to_string(), cx);
}

pub fn store_sidebar_open(open: bool, cx: &mut App) {
    storage::set(SIDEBAR_OPEN, open.to_string(), cx);
}

/// The widest the right panel gets in a window of `viewport` whose row of panes is `row` wide.
pub fn panel_limit(viewport: f32, row: f32) -> f32 {
    (viewport * 0.7).floor().min(row.floor() - 360.).max(MIN_PANEL_WIDTH)
}

/// The least and the most height of the bottom dock in a window of `viewport` whose panes are `area` high: T3 Code's limits
/// of its terminal. The composer over it is never pushed out.
pub fn bottom_limits(viewport: f32, area: f32) -> (f32, f32) {
    let most = (viewport * 0.75).floor().max(MIN_BOTTOM_HEIGHT).min((area - ABOVE_BOTTOM).floor()).max(0.);
    (MIN_BOTTOM_HEIGHT.min(most), most)
}

/// Where the width of the panel is stored: per conversation, or one for all. A private one's stays in this window.
pub fn panel_key(session: Option<&SessionInfo>, shared: bool) -> String {
    match session {
        Some(session) if !shared => format!("{}{}", if without_session(session) { "private:" } else { "agent:panel-width:" }, session.id),
        _ => "agent:panel-width".into(),
    }
}

fn without_session(session: &SessionInfo) -> bool {
    session.command.iter().any(|arg| arg == "--no-session")
}

#[derive(Default)]
struct PrivateWidths(BTreeMap<String, f32>);

impl Global for PrivateWidths {}

pub fn panel_width(key: &str, cx: &App) -> Option<f32> {
    if key.starts_with("private:") {
        return cx.try_global::<PrivateWidths>()?.0.get(key).copied();
    }
    storage::get(key, cx)?.parse::<f32>().ok().filter(|width| width.fract() == 0. && *width >= MIN_PANEL_WIDTH)
}

pub fn store_panel_width(key: &str, width: f32, cx: &mut App) {
    let width = width.round().max(MIN_PANEL_WIDTH);
    if key.starts_with("private:") {
        cx.default_global::<PrivateWidths>().0.insert(key.into(), width);
    } else {
        storage::set(key, width.to_string(), cx);
    }
}

/// Threads without a project share a folder as theirs. One of its own folders is a project once it was made one.
pub fn is_scratch(project: &str) -> bool {
    let path = project.replace('\\', "/");
    path.strip_suffix('/').unwrap_or(&path).ends_with("/.agents/app/scratch")
}

/// The conversations visited, and which of them is in front; None is the window without one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Visits {
    path: Vec<Option<String>>,
    at: usize,
    /// The last one the list knew.
    shown: Option<String>,
}

const KEPT: usize = 256;

impl Visits {
    /// Starts at the conversation this device had open, once the list is there.
    pub fn start(&mut self, list: &[SessionInfo], cx: &App) {
        if self.path.is_empty() {
            self.visit(first(list, storage::get(LAST_SESSION, cx).as_deref()));
        }
    }

    pub fn visit(&mut self, next: Option<String>) {
        if self.path.get(self.at) == Some(&next) {
            return;
        }
        self.path.truncate(self.at + 1);
        self.path.push(next);
        self.path.drain(..self.path.len().saturating_sub(KEPT));
        self.at = self.path.len() - 1;
    }

    fn destination(&self, by: isize, list: &[SessionInfo]) -> Option<usize> {
        let known: HashSet<&str> = list.iter().map(|session| session.id.as_str()).collect();
        std::iter::successors(self.at.checked_add_signed(by), |at| at.checked_add_signed(by))
            .take_while(|at| *at < self.path.len())
            .find(|at| self.path[*at].as_deref().is_none_or(|id| known.contains(id)))
    }

    pub fn can_step(&self, by: isize, list: &[SessionInfo]) -> bool {
        self.destination(by, list).is_some()
    }

    pub fn step(&mut self, by: isize, list: &[SessionInfo]) {
        if let Some(at) = self.destination(by, list) {
            self.at = at;
        }
    }

    /// The conversation in front. The list holds one just made only a moment later, and until then the one before it
    /// stays. One that was shown and has left the list gives way to the list's first.
    pub fn front<'a>(&self, list: &'a [SessionInfo]) -> Option<&'a SessionInfo> {
        let current = match self.path.get(self.at) {
            Some(None) => return None,
            Some(Some(id)) => Some(id),
            None => None,
        };
        let find = |id: Option<&String>| id.and_then(|id| list.iter().find(|session| session.id == *id));
        find(current).or_else(|| if self.shown.as_ref() == current { None } else { find(self.shown.as_ref()) }).or_else(|| list.iter().find(|session| restorable(session)))
    }

    /// Notes the one in front, for the window's next start.
    pub fn remember(&mut self, list: &[SessionInfo], cx: &mut App) {
        let Some(Some(id)) = self.path.get(self.at) else { return };
        let Some(session) = list.iter().find(|session| session.id == *id) else { return };
        self.shown = Some(id.clone());
        if restorable(session) {
            storage::set(LAST_SESSION, id.clone(), cx);
        }
    }
}

/// Neither a side conversation nor a private one takes the place of the last that can come back.
fn restorable(session: &SessionInfo) -> bool {
    session.side_parent.is_none() && session.private.is_none() && !without_session(session)
}

fn first(list: &[SessionInfo], last: Option<&str>) -> Option<String> {
    let kept = list.iter().find(|session| last == Some(&session.id) && restorable(session));
    kept.or_else(|| list.iter().find(|session| restorable(session))).map(|session| session.id.clone())
}

/// How the card of thread details and the lane of the conversation share the chat's pane.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Canvas {
    pub open: bool,
    /// Beside the lane, not over it.
    pub inline: bool,
    /// What the lane gives up on its right for the card.
    pub inset: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Details {
    Auto,
    Shown,
    Hidden,
}

/// The card takes the margin first, then moves the lane left, and floats over it on demand when neither has room.
/// `lane` is the widest the conversation gets, in rems; None fills the pane.
pub fn canvas(pane: Option<(f32, f32)>, lane: Option<f32>, rem: f32, details: Details) -> Canvas {
    let Some((width, height)) = pane else { return Canvas::default() };
    let padding = 3. * rem;
    let right = width - 17.5 * rem - 12. - 32.;
    let inline = height >= 184. && right - padding >= 40. * rem && details != Details::Hidden;
    if !inline {
        return Canvas { open: details == Details::Shown, ..Canvas::default() };
    }
    let content = lane.map_or(f32::INFINITY, |lane| lane * rem).min(width - padding * 2.).min(right - padding);
    let x = ((width - content) / 2.).min(right - content);
    Canvas { open: true, inline, inset: (width - 2. * x - content).max(0.) }
}

#[cfg(test)]
pub mod tests {
    use gpui_kit::TestAppContext;

    use super::*;

    pub fn session(id: &str) -> SessionInfo {
        SessionInfo {
            id: id.into(),
            title: id.into(),
            project: "/work/app".into(),
            cwd: "/work/app".into(),
            remote_cwd: None,
            remote_host: None,
            transfer: None,
            side_parent: None,
            private: None,
            folder: "/work/app".into(),
            branch: None,
            pull_requests: None,
            pristine: false,
            command: Vec::new(),
        }
    }

    fn visits(path: &[Option<&str>], at: usize) -> Visits {
        Visits { path: path.iter().map(|id| id.map(Into::into)).collect(), at, shown: None }
    }

    #[test]
    fn back_skips_a_removed_session_and_a_visit_drops_what_was_ahead() {
        let mut trail = visits(&[None, Some("one"), Some("removed"), Some("two"), Some("three")], 3);
        let list = ["one", "two", "three"].map(session);
        assert_eq!((trail.destination(-1, &list), trail.destination(1, &list)), (Some(1), Some(4)));
        assert_eq!(Visits { at: 1, ..trail.clone() }.destination(-1, &list), Some(0));
        assert_eq!(Visits { at: 0, ..trail.clone() }.destination(-1, &list), None);
        let before = trail.clone();
        trail.visit(Some("two".into()));
        assert_eq!(trail, before);
        trail.visit(Some("four".into()));
        assert_eq!(trail, visits(&[None, Some("one"), Some("removed"), Some("two"), Some("four")], 4));
    }

    #[test]
    fn a_session_not_listed_yet_leaves_the_one_before_it_in_front() {
        let [other, before, made] = ["other", "before", "made"].map(|id| move || session(id));
        let front = |list: &[SessionInfo], current: Option<Option<&str>>, shown: Option<&str>| {
            let visits = Visits { path: current.into_iter().map(|id| id.map(Into::into)).collect(), at: 0, shown: shown.map(Into::into) };
            visits.front(list).map(|session| session.id.clone())
        };
        let id = |id: &str| Some(id.to_string());
        assert_eq!(front(&[other(), before()], Some(Some("made")), Some("before")), id("before"));
        assert_eq!(front(&[made(), other(), before()], Some(Some("made")), Some("before")), id("made"));
        assert_eq!(front(&[other(), before()], Some(Some("made")), Some("made")), id("other"));
        assert_eq!(front(&[other()], Some(Some("made")), Some("before")), id("other"));
        assert_eq!(front(&[other(), before()], None, None), id("other"));
        assert_eq!(front(&[other(), before()], Some(None), Some("before")), None);
    }

    #[gpui_kit::test]
    fn the_chosen_session_wins_over_a_newer_one_after_a_restart(cx: &mut TestAppContext) {
        cx.update(|cx| {
            storage::install(None, cx);
            let (main, source) = (session("main"), session("source"));
            let side = SessionInfo { side_parent: Some("source".into()), ..session("side") };
            let private = SessionInfo { private: Some(true), ..session("private") };
            let fresh = SessionInfo { command: vec!["agent".into(), "serve".into(), "--no-session".into()], ..session("fresh") };
            let list = [side, source, main, private, fresh];
            for id in ["main", "side", "private", "fresh"] {
                visits(&[Some(id)], 0).remember(&list, cx);
            }
            let mut visits = Visits::default();
            visits.start(&list, cx);
            assert_eq!(visits.front(&list).unwrap().id, "main");
            assert_eq!(first(&list[..2], Some("main")).as_deref(), Some("source"));
            assert_eq!(first(&list[..1], None), None);
        });
    }

    #[test]
    fn sizes_leave_room_for_the_chat() {
        let least = HEAD.max(208.);
        assert_eq!(
            [(1100., 16.), (1440., 12.), (800., 16.), (1440., 20.)].map(|(viewport, interface)| sidebar_limits(viewport, interface)),
            [(least, 460.), (least, 800.), (least, least), (260., 800.)]
        );
        assert_eq!([(780., 728.), (360., 308.), (1000., 948.), (240., 188.)].map(|(viewport, area)| bottom_limits(viewport, area)), [(180., 568.), (148., 148.), (180., 750.), (28., 28.)]);
        assert_eq!([(1100., 843.), (1440., 1183.), (1600., 1600.), (990., 602.)].map(|(viewport, row)| panel_limit(viewport, row)), [483., 823., 1120., 360.]);
    }

    #[gpui_kit::test]
    fn a_shared_width_leaves_each_threads_own_and_a_private_one_is_not_stored(cx: &mut TestAppContext) {
        cx.update(|cx| {
            storage::install(None, cx);
            let (own, private) = (session("a"), SessionInfo { command: vec!["--no-session".into()], ..session("secret") });
            for (session, shared, width) in [(&own, false, 475.), (&own, true, 555.), (&private, false, 610.)] {
                store_panel_width(&panel_key(Some(session), shared), width, cx);
            }
            assert_eq!([storage::get("agent:panel-width:a", cx), storage::get("agent:panel-width", cx), storage::get("private:secret", cx)], [Some("475".into()), Some("555".into()), None]);
            assert_eq!([panel_width(&panel_key(Some(&own), false), cx), panel_width(&panel_key(Some(&private), false), cx)], [Some(475.), Some(610.)]);
        });
    }

    #[test]
    fn a_folder_made_a_project_is_no_scratch_on_either_path_form() {
        for (root, separator) in [("/home/test/.agents/app/scratch", '/'), (r"C:\Users\test\.agents\app\scratch", '\\')] {
            assert!(is_scratch(root) && is_scratch(&format!("{root}{separator}")) && !is_scratch(&format!("{root}{separator}thread")));
        }
    }

    #[test]
    fn the_card_takes_the_margin_first_then_moves_the_lane_and_then_floats() {
        let comfortable = |width, height| canvas(Some((width, height)), Some(46.), 16., Details::Auto);
        assert_eq!(comfortable(1011., 728.), Canvas::default());
        assert_eq!(comfortable(1012., 728.), Canvas { open: true, inline: true, inset: 276. });
        assert_eq!((comfortable(1183., 728.).inset, comfortable(1384., 728.).inset), (201., 0.));
        assert!(!comfortable(1600., 183.).open && comfortable(1600., 184.).open);
        assert_eq!(canvas(Some((843., 600.)), Some(46.), 16., Details::Shown), Canvas { open: true, inline: false, inset: 0. });
        assert!(!canvas(Some((1600., 600.)), Some(60.), 16., Details::Hidden).open);
        assert!(!canvas(None, Some(46.), 16., Details::Shown).open);
        assert!(!canvas(Some((1253., 500.)), None, 20., Details::Auto).open);
        assert_eq!(canvas(Some((1254., 500.)), None, 20., Details::Auto), Canvas { open: true, inline: true, inset: 334. });
    }
}
