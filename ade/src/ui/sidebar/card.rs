//! What a thread's hover card says: its status and title, its project and branch, the branch's pull request, and the
//! beginning of the last reply (`session-card.tsx`).

use std::rc::Rc;
use std::time::{Duration, Instant};

use ade_core::sidebar::{Card, Status};
use ade_host::sidebar::{session_card, session_reply};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, ElementId, Render, SharedString, Subscription, Task, Window, div, px};

use super::marks::status_glyph;
use crate::i18n::tr;
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::kit::hover_card::HoverCard;

/// Whose card it is.
#[derive(Clone)]
pub struct Of {
    pub id: String,
    pub cwd: String,
    pub title: String,
    pub project: String,
    pub status: Option<Status>,
    /// It works on another computer, whose folders are not here to look at.
    pub remote: bool,
}

/// How often an open card looks at the branch.
const HEAD: Duration = Duration::from_millis(2500);
/// How long what the forge said of a branch stands.
const FRESH: Duration = Duration::from_secs(30);

/// `card` with the thread's card on it, ready for a delay, a side and a focus.
pub fn hover(id: impl Into<ElementId>, trigger: impl IntoElement, of: Of) -> HoverCard {
    let key = SharedString::from(format!("session-card:{}", of.id));
    HoverCard::new(id, trigger).delay(500).content(move |window, cx| window.use_keyed_state(key, cx, |_, cx| SessionCard::new(of, cx)))
}

/// Lives as long as the card is open, and asks only for that long.
struct SessionCard {
    of: Of,
    reply: Held<String>,
    head: Option<Held<Card>>,
    review: Option<(String, Held<(Instant, Card)>)>,
    _heard: Vec<Subscription>,
    _looks: Option<Task<()>>,
}

impl SessionCard {
    fn new(of: Of, cx: &mut Context<Self>) -> SessionCard {
        let (reply_key, head_key) = (format!("session-reply/{}", of.id), format!("card-head/{}", of.cwd));
        // Each card reads them again: the last one's answers are forgotten.
        query::invalidate(&reply_key, cx);
        query::invalidate(&head_key, cx);
        let id = of.id.clone();
        let reply = query::query(reply_key, move |app| session_reply(app, id.clone()), cx);
        let head = (!of.remote).then(|| {
            let cwd = of.cwd.clone();
            query::query(head_key, move |_| session_card(cwd.clone(), Some(true)), cx)
        });
        let mut heard = vec![query::watch(&reply, cx)];
        heard.extend(head.as_ref().map(|head| cx.observe(&**head, |card: &mut SessionCard, _, cx| card.follow(cx))));
        let looks = head.clone().map(|head| {
            cx.spawn(async move |_, cx| {
                loop {
                    cx.background_executor().timer(HEAD).await;
                    head.update(cx, |head, cx| head.refetch(cx));
                }
            })
        });
        let mut card = SessionCard { of, reply, head, review: None, _heard: heard, _looks: looks };
        card.follow(cx);
        card
    }

    fn branch(&self, cx: &App) -> Option<String> {
        self.head.as_ref()?.data(cx)?.branch.clone()
    }

    /// Asks the forge about the branch the folder is on now, and never shows another branch's checks.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let branch = self.branch(cx);
        if self.review.as_ref().map(|(of, _)| of) != branch.as_ref() {
            self.review = branch.map(|branch| {
                let cwd = self.of.cwd.clone();
                let ask = move |_| {
                    let card = session_card(cwd.clone(), None);
                    async move { Ok((Instant::now(), card.await?)) }
                };
                let review = query::query(format!("card/{}\n{branch}", self.of.cwd), ask, cx);
                if review.data(cx).is_some_and(|answer| answer.0.elapsed() > FRESH) {
                    review.update(cx, |review, cx| review.refetch(cx));
                }
                self._heard.push(query::watch(&review, cx));
                (branch, review)
            });
        }
        cx.notify();
    }
}

impl Render for SessionCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let secondary = look(cx).text_secondary;
        let line = || text(div(), 400, 12., 16.).text_color(secondary);
        let title = if self.of.title.is_empty() { tr("New session", cx) } else { self.of.title.clone().into() };
        let branch = self.branch(cx);
        let place = [Some(self.of.project.clone()), branch.clone()].into_iter().flatten().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" / ");
        let review: Option<Rc<(Instant, Card)>> = self.review.as_ref().and_then(|(_, review)| review.data(cx).cloned());
        let review = review.filter(|review| review.1.branch == branch).and_then(|review| Some(format!("#{}: {}", review.1.pr?, review.1.checks.as_deref().unwrap_or_default())));
        let reply = self.reply.data(cx).map(|reply| reply.replace('`', "")).filter(|reply| !reply.is_empty());
        text(div(), 400, 14., 20.)
            .flex()
            .flex_col()
            .gap(px(4.))
            .w(px(288.))
            .child(
                text(div(), 500, 14., 20.)
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .children(self.of.status.map(|status| status_glyph(status, cx)))
                    .child(div().min_w_0().truncate().child(title)),
            )
            .child(line().truncate().child(place))
            .children(review.map(|review| line().child(review)))
            .children(reply.map(|reply| line().line_clamp(4).child(reply)))
    }
}
