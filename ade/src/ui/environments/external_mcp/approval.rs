//! An app's sign-in that waits for the owner (`ApprovalFlow` and `ApprovalCard`): who asks, where the access goes, what
//! the owner lets it do, and the two answers. Nothing is paired until the browser that asked comes back for it.

use ade_host::external_mcp::{self as host_side, ExternalMcpView, PendingView};
use ade_host::linked_hosts::Access;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, Subscription, Task, Window, div, px};

use super::model::{ARM_DELAY, asked_for, goes_note, pending_line};
use super::settings::{reread, show, view};
use super::views::{Levels, emphasized, heading, levels, stack};
use crate::host;
use crate::look::{look, text};
use crate::query::Held;
use crate::ui::environments::client_access;
use crate::ui::environments::parts::{about, footer, note, problem, sm, status, wide};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};

#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Approved,
    Denied,
}

struct Approval {
    dialog: Option<Handle>,
    mcp: Held<ExternalMcpView>,
    request: String,
    /// The owner's choice, None until they make one: what the app asked for is shown, never taken.
    picked: Option<Access>,
    /// Approve works only once the card has been on screen for a moment.
    armed: bool,
    sending: Option<Answer>,
    decided: Option<Answer>,
    error: String,
    _arms: Task<()>,
    _hears: Subscription,
}

/// Opens the sign-in `request` for the owner's answer.
pub fn review(request: String, window: &mut Window, cx: &mut App) {
    let approval = cx.new(|cx| Approval::new(request, cx));
    let inside = approval.clone();
    let content = move |dialog: &Handle, _: &mut Window, _: &mut App| div().child(Header::new(dialog).title("Agent sign-in")).child(body().child(inside.clone()));
    let dialog = wide(Dialog::new(content), 32., window).name("Agent sign-in").open(window, cx);
    approval.update(cx, |approval, _| approval.dialog = Some(dialog));
}

impl Approval {
    fn new(request: String, cx: &mut Context<Approval>) -> Approval {
        let mcp = view(cx);
        let hears = cx.observe(&*mcp, |_, _, cx| cx.notify());
        let arms = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ARM_DELAY).await;
            let _ = this.update(cx, |this: &mut Approval, cx| {
                this.armed = true;
                cx.notify();
            });
        });
        Approval { dialog: None, mcp, request, picked: None, armed: false, sending: None, decided: None, error: String::new(), _arms: arms, _hears: hears }
    }

    fn answer(&mut self, answer: Answer, cx: &mut Context<Approval>) {
        let level = self.picked;
        if self.sending.is_some() || answer == Answer::Approved && (!self.armed || level.is_none()) {
            return;
        }
        self.sending = Some(answer);
        self.error.clear();
        cx.notify();
        let request = self.request.clone();
        let sent = host::call(
            move |app| async move {
                match level.filter(|_| answer == Answer::Approved) {
                    Some(level) => host_side::external_mcp_approve(app.clone(), app.state(), request, level).await,
                    None => host_side::external_mcp_deny(app.clone(), app.state(), request).await,
                }
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let sent = sent.await;
            let _ = this.update(cx, |this, cx| {
                this.sending = None;
                match sent {
                    Ok(view) => {
                        this.decided = Some(answer);
                        show(view, cx);
                    }
                    Err(error) => {
                        this.error = error;
                        // A sign-in that ended meanwhile is gone from the list: the view says so.
                        reread(cx);
                    }
                }
                client_access::reread(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// How a reviewed sign-in ended: answered here, or over before the owner answered.
    fn ended(&self, cx: &mut Context<Approval>) -> Div {
        let said = match self.decided {
            Some(Answer::Approved) => {
                "Approved. Go back to the browser that asked: its page continues by itself, and the app is connected once it does. Nothing is paired before that."
            }
            Some(Answer::Denied) => "Denied. The browser that asked sends the app back with the refusal. Nothing was paired.",
            None => "This sign-in is over: it was answered on the page the app opened, or its time ran out. Nothing is left to approve.",
        };
        let done = Button::new("done").label("Done").on_click(cx.listener(|this, _, window, cx| {
            if let Some(dialog) = &this.dialog {
                dialog.close(window, cx);
            }
        }));
        stack(16.).child(status("ended", sm().child(said))).child(footer().child(done))
    }

    fn card(&self, pending: &PendingView, mcp: &ExternalMcpView, window: &mut Window, cx: &mut Context<Approval>) -> Div {
        let secondary = look(cx).text_secondary;
        let asked = asked_for(pending);
        let fact = |name: &'static str, said: gpui_kit::StyledText| {
            let name = sm().w(px(96.)).flex_none().text_color(secondary).child(name);
            div().flex().gap(px(16.)).child(name).child(sm().flex_1().min_w_0().child(said))
        };
        let facts = stack(4.)
            .child(fact("App", emphasized(&pending.app, "", " · name set by the app", cx)))
            .child(fact("Access goes to", emphasized("", &pending.redirect, &format!(" {}", goes_note(pending)), cx)))
            .when(!asked.is_empty(), |facts| facts.child(fact("It asked for", emphasized(asked, "", " · you decide below", cx))));
        let this = cx.weak_entity();
        let offered = mcp.levels.iter().map(|level| level.level).collect::<Vec<_>>();
        let chosen = self.picked.and_then(|picked| offered.iter().position(|level| *level == picked));
        let options = Levels {
            name: "What it may do".into(),
            levels: mcp.levels.iter().map(|level| (level.title.clone(), level.description.clone(), None)).collect(),
            chosen,
            off: self.sending.is_some(),
        };
        let pick = move |at: usize, _: &mut Window, cx: &mut App| {
            let level = offered[at];
            let _ = this.update(cx, |this, cx| {
                this.picked = Some(level);
                cx.notify();
            });
        };
        let approve = match chosen {
            _ if self.sending == Some(Answer::Approved) => "Approving…".into(),
            None => "Choose what it may do".into(),
            Some(at) => format!("Approve {}", mcp.levels[at].title),
        };
        let approve = Button::new("approve")
            .label(approve)
            .disabled(!self.armed || chosen.is_none() || self.sending.is_some())
            .on_click(cx.listener(|this, _, _, cx| this.answer(Answer::Approved, cx)));
        let deny = Button::new("deny")
            .variant(Variant::Secondary)
            .label(if self.sending == Some(Answer::Denied) { "Denying…" } else { "Deny" })
            .disabled(self.sending.is_some())
            .on_click(cx.listener(|this, _, _, cx| this.answer(Answer::Denied, cx)));
        let title = stack(4.)
            .child(text(div(), 500, 16., 24.).child(format!("Connect {}", pending.app)))
            .child(about("This app wants to use the threads in every project on this computer.", cx));
        stack(16.)
            .child(title)
            .child(facts)
            .child(note(format!("Only approve a sign-in you just started. {}.", pending_line(pending, mcp.now)), cx))
            .child(stack(8.).child(heading("What it may do")).child(levels(options, pick, window, cx)))
            .when(!self.error.is_empty(), |card| card.child(problem("problem", self.error.clone(), cx)))
            .child(div().flex().flex_wrap().gap(px(8.)).child(approve).child(deny))
    }
}

impl Render for Approval {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Approval>) -> impl IntoElement {
        let mcp = self.mcp.data(cx).cloned();
        let waits = mcp.as_ref().and_then(|mcp| mcp.pending.iter().find(|pending| pending.id == self.request).zip(Some(mcp)));
        match waits.filter(|_| self.decided.is_none()) {
            Some((pending, mcp)) => self.card(pending, mcp, window, cx),
            None => self.ended(cx),
        }
    }
}
