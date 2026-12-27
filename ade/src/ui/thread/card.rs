//! The card of a session that opens over its title after a rest of the pointer (`session-card.tsx`).

use std::time::Duration;

use ade_core::sidebar::{Card, Status};
use ade_host::sidebar::{session_card, session_reply};
use ade_host::window::SessionInfo;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, ElementId, Render, Subscription, Task, Window, div, px};

use super::slots;
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::kit::hover_card::HoverCard;

/// Of whom the card tells.
#[derive(Clone, PartialEq)]
pub struct Of {
    pub id: String,
    pub cwd: String,
    pub title: String,
    pub project: String,
    /// The sidebar's rows show it, the title of the thread does not.
    pub status: Option<Status>,
    pub remote: bool,
}

/// The card's content, which asks for the branch, its pull request and the last reply while it is open.
pub struct SessionCard {
    of: Of,
    reply: Held<String>,
    head: Option<Held<Card>>,
    /// The pull request of one branch.
    request: Option<(String, Held<Card>, Subscription)>,
    _poll: Option<Task<()>>,
    _heard: Vec<Subscription>,
}

impl SessionCard {
    pub fn new(of: Of, cx: &mut Context<SessionCard>) -> SessionCard {
        let id = of.id.clone();
        let reply = query::query(format!("session-reply/{id}"), move |app| session_reply(app, id.clone()), cx);
        let cwd = of.cwd.clone();
        let head = (!of.remote).then(|| query::query(format!("card-head/{cwd}"), move |_| session_card(cwd.clone(), Some(true)), cx));
        let mut heard = vec![query::watch(&reply, cx)];
        heard.extend(head.as_ref().map(|head| {
            cx.observe(&**head, |this: &mut SessionCard, _, cx| {
                this.ask_request(cx);
                cx.notify();
            })
        }));
        // Only an open card watches HEAD. It never polls `gh`.
        let poll = head.as_ref().map(|head| {
            let head = head.downgrade();
            cx.spawn(async move |_, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(2500)).await;
                    if head.update(cx, |head, cx| head.refetch(cx)).is_err() {
                        return;
                    }
                }
            })
        });
        let mut this = SessionCard { of, reply, head, request: None, _poll: poll, _heard: heard };
        this.ask_request(cx);
        this
    }

    fn branch(&self, cx: &App) -> Option<String> {
        self.head.as_ref()?.data(cx)?.branch.clone()
    }

    fn ask_request(&mut self, cx: &mut Context<SessionCard>) {
        let branch = self.branch(cx);
        if self.request.as_ref().map(|(of, ..)| of) == branch.as_ref() {
            return;
        }
        self.request = branch.map(|branch| {
            let cwd = self.of.cwd.clone();
            let held = query::query(format!("card/{cwd}/{branch}"), move |_| session_card(cwd.clone(), None), cx);
            let watched = query::watch(&held, cx);
            (branch, held, watched)
        });
    }
}

impl Render for SessionCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<SessionCard>) -> impl IntoElement {
        let secondary = look(cx).text_secondary;
        let small = || text(div(), 400, 12., 16.).text_color(secondary);
        let branch = self.branch(cx);
        let title = if self.of.title.is_empty() { "New session".to_string() } else { self.of.title.clone() };
        let place = [Some(self.of.project.clone()), branch.clone()].into_iter().flatten().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" / ");
        // Never the checks of another branch.
        let request = self.request.as_ref().and_then(|(_, held, _)| held.data(cx)).filter(|card| card.branch == branch).and_then(|card| Some((card.pr?, card.checks.clone().unwrap_or_default())));
        let reply = self.reply.data(cx).map(|reply| reply.replace('`', "")).filter(|reply| !reply.is_empty());
        let glyph = self.of.status.and_then(|status| slots::status_glyph(status, cx));
        div()
            .flex()
            .data("card", &self.of.id)
            .w_full()
            .flex_col()
            .gap(px(4.))
            .child(text(div(), 500, 14., 20.).flex().items_center().gap(px(4.)).children(glyph).child(div().min_w_0().truncate().child(title)))
            .child(small().truncate().child(place))
            .children(request.map(|(number, checks)| small().child(format!("#{number}: {checks}"))))
            .children(reply.map(|reply| small().line_clamp(4).child(reply)))
    }
}

/// `element` with the card of a session, built while it is open.
pub fn hovered(id: impl Into<ElementId>, element: impl IntoElement, of: Of) -> AnyElement {
    let key = ElementId::Name(format!("card {}", of.id).into());
    HoverCard::new(id, element).delay(500).content(move |window, cx| window.use_keyed_state(key, cx, |_, cx| SessionCard::new(of, cx))).into_any_element()
}

/// The last part of the project's path, or of its folder.
fn project_of(session: &SessionInfo) -> String {
    session.project.split(['\\', '/']).rfind(|part| !part.is_empty()).unwrap_or(&session.folder).to_string()
}

pub fn of(session: &SessionInfo) -> Of {
    Of {
        id: session.id.clone(),
        cwd: session.cwd.clone(),
        title: session.title.clone(),
        project: project_of(session),
        status: None,
        remote: session.remote_host.is_some() || session.remote_cwd.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::session;
    use super::*;

    #[test]
    fn a_card_names_the_last_part_of_the_project_or_the_folder() {
        let mut info = session("one");
        assert_eq!(of(&info).project, "project");
        info.project = "C:\\work\\app\\".into();
        assert_eq!(project_of(&info), "app");
        info.project = String::new();
        assert_eq!(project_of(&info), "~/project");
    }
}
