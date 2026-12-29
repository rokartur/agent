//! Pull requests and issues (`forge-*.ts*`, `conversation-panel.tsx`, `thread-links.tsx`).

mod artifacts;
mod code;
mod composer;
mod data;
mod detail;
mod drafts;
mod git_actions;
mod head;
mod links;
mod links_model;
mod model;
mod new_issue;
mod page;
mod panel_model;
pub(super) mod parts;
mod settings;
mod summary;
mod talk;
mod thread_links;
mod tracker;
mod tracker_model;

use std::collections::HashMap;
use std::rc::Rc;

use ade_core::layout::Tab;
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, FocusHandle, Focusable, Global, Subscription, Window, div, px};

pub use self::git_actions::GitActions;
use self::links::LinkedList;
pub use self::links::Open;
use self::page::{Close, Items};
pub use self::settings::{Extras, SourceControl};
pub use self::thread_links::{HandOff, ThreadLinks};
use super::data as shared;
use super::kit::scroll_area::ScrollArea;
use super::nav::{self, Forge, Go, PullRequest};
use super::tabs::{Ask, Status, TabContent};
use crate::i18n::tr;

/// Page::Forge.
pub struct ForgePage(Entity<Items>);

impl ForgePage {
    pub fn new(kind: Forge, session: String, project: String, at: Option<PullRequest>, window: &mut Window, cx: &mut Context<ForgePage>) -> ForgePage {
        let close: Close = Rc::new(|window, cx| nav::go(Go::Panes, window, cx));
        ForgePage(cx.new(|cx| Items::new(session, project, kind, at.map(|at| at.number), close, window, cx)))
    }
}

/// The pull requests of a session's repository, in the right panel.
pub struct PullRequestPanel {
    items: Entity<Items>,
    status: Entity<Status>,
    _named: Subscription,
}

impl PullRequestPanel {
    pub fn new(session: String, window: &mut Window, cx: &mut Context<PullRequestPanel>) -> PullRequestPanel {
        let tab = Tab::PullRequest { session: session.clone() };
        let close: Close = Rc::new(move |window, cx| nav::go(Go::CloseTab(tab.clone()), window, cx));
        let project = project_of(&session, cx);
        let kept = cx.default_global::<Kept>().0.get(&session).copied();
        let (kind, number) = kept.map_or((Forge::PullRequests, None), |(kind, number)| (kind, Some(number)));
        cx.on_release({
            let session = session.clone();
            move |panel: &mut PullRequestPanel, cx| {
                let shown = panel.items.read(cx).kept();
                let kept = &mut cx.default_global::<Kept>().0;
                match shown {
                    Some(shown) => kept.insert(session, shown),
                    None => kept.remove(&session),
                };
            }
        })
        .detach();
        let items = cx.new(|cx| Items::new(session, project, kind, number, close, window, cx));
        let named = cx.observe(&items, |panel, items, cx| {
            let status = items.read(cx).alone_with().map_or_else(Status::default, |(kind, number)| named(kind, number));
            panel.status.update(cx, |now, cx| {
                if now.title != status.title {
                    *now = status;
                    cx.notify();
                }
            });
        });
        PullRequestPanel { items, status: cx.new(|_| Status::default()), _named: named }
    }
}

/// What the pull requests panel of a session showed when it went away, for the tab brought back.
#[derive(Default)]
struct Kept(HashMap<String, (Forge, u64)>);

impl Global for Kept {}

/// A new tab for the session starts at the list.
pub fn starts_anew(session: &str, cx: &mut App) {
    cx.default_global::<Kept>().0.remove(session);
}

impl TabContent for PullRequestPanel {
    fn status(&self) -> Option<Entity<Status>> {
        Some(self.status.clone())
    }
}

/// The title and icon of the tab of one item.
fn named(kind: Forge, number: u64) -> Status {
    let icon = if kind == Forge::PullRequests { "git-pull-request" } else { "circle-dot" };
    Status { title: Some(format!("#{number}").into()), icon: Some(icon), ..Status::default() }
}

fn project_of(session: &str, cx: &mut App) -> String {
    shared::session(session, cx).map(|session| session.project).unwrap_or_default()
}

/// The pull requests and issues linked to a session, and the one that was opened from them.
pub struct LinkedItems {
    session: String,
    list: Entity<LinkedList>,
    detail: Option<Entity<Items>>,
    status: Entity<Status>,
    focus: FocusHandle,
}

impl LinkedItems {
    pub fn new(session: String, _: &mut Window, cx: &mut Context<LinkedItems>) -> LinkedItems {
        let panel = cx.weak_entity();
        let open: Open = Rc::new(move |kind, number, window, cx| {
            let _ = panel.update(cx, |panel, cx| panel.show(kind, number, window, cx));
        });
        let list = cx.new(|cx| LinkedList::new(session.clone(), true, open, cx));
        LinkedItems { session, list, detail: None, status: cx.new(|_| Status::default()), focus: cx.focus_handle() }
    }

    fn show(&mut self, kind: Forge, number: u64, window: &mut Window, cx: &mut Context<LinkedItems>) {
        let panel = cx.weak_entity();
        let close: Close = Rc::new(move |_, cx| {
            let _ = panel.update(cx, |panel, cx| {
                panel.detail = None;
                panel.status.update(cx, |status, cx| {
                    *status = Status::default();
                    cx.notify();
                });
                cx.notify();
            });
        });
        let (session, project) = (self.session.clone(), project_of(&self.session, cx));
        self.detail = Some(cx.new(|cx| Items::single(session, project, kind, number, close, window, cx)));
        self.status.update(cx, |status, cx| {
            *status = named(kind, number);
            cx.notify();
        });
        cx.notify();
    }
}

impl TabContent for LinkedItems {
    fn status(&self) -> Option<Entity<Status>> {
        Some(self.status.clone())
    }

    fn ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Ask::Linked(kind, number) = ask else { return false };
        self.show(kind, number, window, cx);
        true
    }
}

impl Focusable for LinkedItems {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.detail.as_ref().map_or_else(|| self.focus.clone(), |detail| detail.focus_handle(cx))
    }
}

impl Render for LinkedItems {
    fn render(&mut self, _: &mut Window, cx: &mut Context<LinkedItems>) -> impl IntoElement {
        let shown = match &self.detail {
            Some(detail) => detail.clone().into_any_element(),
            None => ScrollArea::plain("linked-items", ScrollbarAxis::Vertical).name(tr("Linked items", cx)).size_full().child(div().p(px(16.)).child(self.list.clone())).into_any_element(),
        };
        div().size_full().flex().flex_col().track_focus(&self.focus).child(shown)
    }
}

macro_rules! holds_items {
    ($view:ident, $items:tt) => {
        impl Focusable for $view {
            fn focus_handle(&self, cx: &App) -> FocusHandle {
                self.$items.focus_handle(cx)
            }
        }

        impl Render for $view {
            fn render(&mut self, _: &mut Window, _: &mut Context<$view>) -> impl IntoElement {
                div().size_full().flex().flex_col().child(self.$items.clone())
            }
        }
    };
}

holds_items!(ForgePage, 0);
holds_items!(PullRequestPanel, items);
