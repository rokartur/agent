//! Pull requests and issues (`forge-*.ts*`, `conversation-panel.tsx`, `thread-links.tsx`).

mod artifacts;
mod code;
mod composer;
pub mod data;
mod detail;
mod drafts;
mod git_actions;
mod head;
mod linked_items;
mod links;
pub mod links_model;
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
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, FocusHandle, Focusable, Global, KeyDownEvent, Subscription, Window, div};

pub use self::git_actions::GitActions;
use self::linked_items::LinkedSurface;
pub use self::links::Open;
use self::page::{Close, Items};
pub use self::settings::{Extras, SourceControl};
pub use self::thread_links::{HandOff, ThreadLinks};
use super::data as shared;
use super::kit::overlay;
use super::nav::{self, Forge, Go, PullRequest};
use super::tabs::{Ask, Status, TabContent};

/// Page::Forge.
pub struct ForgePage(Entity<Items>);

impl ForgePage {
    pub fn new(kind: Forge, session: String, project: String, at: Option<PullRequest>, window: &mut Window, cx: &mut Context<ForgePage>) -> ForgePage {
        let close: Close = Rc::new(|window, cx| nav::go(Go::Panes, window, cx));
        ForgePage(cx.new(|cx| Items::new(session, project, kind, at.map(|at| at.number), close, window, cx)))
    }

    pub fn is_unsaved(&self, cx: &App) -> bool {
        self.0.read(cx).is_unsaved(cx)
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
        let named = cx.observe(&items, |panel, items, cx| name_after(&panel.status, items.read(cx).alone_with(), cx));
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

/// Names a tab after the item that has it to itself.
fn name_after(status: &Entity<Status>, shown: Option<(Forge, u64)>, cx: &mut App) {
    let named = shown.map_or_else(Status::default, |(kind, number)| {
        let icon = if kind == Forge::PullRequests { "git-pull-request" } else { "circle-dot" };
        Status { title: Some(format!("#{number}").into()), icon: Some(icon), ..Status::default() }
    });
    status.update(cx, |now, cx| {
        if (&now.title, now.icon) != (&named.title, named.icon) {
            *now = named;
            cx.notify();
        }
    });
}

fn project_of(session: &str, cx: &mut App) -> String {
    shared::session(session, cx).map(|session| session.project).unwrap_or_default()
}

/// The pull requests and issues linked to a session, and the one that was opened from them.
pub struct LinkedItems {
    session: String,
    list: Entity<LinkedSurface>,
    detail: Option<(Entity<Items>, Subscription)>,
    status: Entity<Status>,
    focus: FocusHandle,
}

impl LinkedItems {
    pub fn new(session: String, _: &mut Window, cx: &mut Context<LinkedItems>) -> LinkedItems {
        let panel = cx.weak_entity();
        let open: Open = Rc::new(move |kind, number, window, cx| {
            let _ = panel.update(cx, |panel, cx| panel.show(kind, number, window, cx));
        });
        let list = cx.new(|cx| LinkedSurface::new(session.clone(), open, cx));
        LinkedItems { session, list, detail: None, status: cx.new(|_| Status::default()), focus: cx.focus_handle() }
    }

    fn show(&mut self, kind: Forge, number: u64, window: &mut Window, cx: &mut Context<LinkedItems>) {
        let panel = cx.weak_entity();
        let close: Close = Rc::new(move |_, cx| {
            let _ = panel.update(cx, |panel, cx| {
                panel.detail = None;
                name_after(&panel.status, None, cx);
                cx.notify();
            });
        });
        let (session, project) = (self.session.clone(), project_of(&self.session, cx));
        let items = cx.new(|cx| Items::single(session, project, kind, number, close, window, cx));
        let named = cx.observe(&items, |panel, items, cx| name_after(&panel.status, items.read(cx).alone_with(), cx));
        name_after(&self.status, Some((kind, number)), cx);
        self.detail = Some((items, named));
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
        self.detail.as_ref().map_or_else(|| self.focus.clone(), |(detail, _)| detail.focus_handle(cx))
    }
}

impl Render for LinkedItems {
    fn render(&mut self, _: &mut Window, _: &mut Context<LinkedItems>) -> impl IntoElement {
        let shown = match &self.detail {
            Some((detail, _)) => detail.clone().into_any_element(),
            None => self.list.clone().into_any_element(),
        };
        div().size_full().flex().flex_col().track_focus(&self.focus).child(shown)
    }
}

impl Focusable for ForgePage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.focus_handle(cx)
    }
}

impl Render for ForgePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ForgePage>) -> impl IntoElement {
        let escapes = cx.listener(|page, event: &KeyDownEvent, window, cx| {
            let typing = window.context_stack().iter().any(|context| context.contains("Input"));
            let taken = typing || event.is_held || overlay::any_open(window, cx) || page.is_unsaved(cx) || page.0.read(cx).takes_escape(cx);
            if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() && !taken {
                cx.stop_propagation();
                nav::go(Go::Panes, window, cx);
            }
        });
        div().size_full().flex().flex_col().on_key_down(escapes).child(self.0.clone())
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

holds_items!(PullRequestPanel, items);

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;

    #[gpui_kit::test]
    fn an_issue_and_a_pull_request_of_one_number_have_their_own_icons(cx: &mut TestAppContext) {
        let status = cx.new(|_| Status::default());
        let icons = [Forge::Issues, Forge::PullRequests].map(|kind| {
            cx.update(|cx| {
                name_after(&status, Some((kind, 7)), cx);
                status.read(cx).icon
            })
        });
        assert_eq!(icons, [Some("circle-dot"), Some("git-pull-request")]);
    }
}
