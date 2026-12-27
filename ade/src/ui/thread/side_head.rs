//! The head of a side chat's thread, beside its source or in the main view (`side-chat-pane.tsx`): what it is, the link
//! back to the session its context came from, "Add to chat", "Open in main view", "Delete side chat" and "Close side
//! chat". T3 Code's `SideThreadPane.tsx`. A fork's thread shows the same link back, as "Forked from".

use ade_host::branches::{self, BranchKind, Mention, Related, Relations};
use gpui_kit::base::Placement;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, Context, Entity, Render, Role, SharedString, Subscription, Window, div, px};

use super::controls::{bare_square, plain_button, square};
use super::conversation::{Changed, Conversation};
use super::side::{self, Place, SIDE_CHAT};
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{self, Dialog, Header};
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::kit::tooltip::{Tooltip, tip};
use crate::ui::nav::{self, Go, Insert};
use crate::{host, i18n};

/// The session a fork or a side chat was made from, as a link back to it. A deleted one is only named. The source is a
/// thread of its own: it shows in the main view unless the click asks for the panel.
pub fn context_link(context: &Related, panel: bool, cx: &App) -> AnyElement {
    let label = if context.kind == BranchKind::Side { "Context from" } else { "Forked from" };
    let title = side::title_of(context, true);
    let look = look(cx);
    let (muted, strong) = (look.text_secondary, look.foreground);
    let whole: SharedString = format!("{label} {title}").into();
    let line = |title: AnyElement| text(div(), 400, 12., 16.).min_w_0().flex().gap(px(3.)).text_color(muted).child(div().flex_none().child(label)).child(title);
    if context.missing {
        return line(div().min_w_0().truncate().child(title).into_any_element()).into_any_element();
    }
    let id = context.id.clone();
    let open = move |event: &ClickEvent, window: &mut Window, cx: &mut App| side::open(id.clone(), side::place(Place::Main, side::elsewhere(event, cx), panel), window, cx);
    let aux = open.clone();
    let words = line(div().min_w_0().truncate().text_color(strong).child(title).into_any_element());
    let link = plain_button("context", whole.clone()).min_w_0().hover(move |link| link.text_color(strong).underline()).child(words).on_click(open);
    // The middle button opens it in the other place, as a link's would.
    let link = div().id("context-link").min_w_0().child(link).on_aux_click(move |event, window, cx| {
        if side::elsewhere(event, cx) {
            aux(event, window, cx);
        }
    });
    tip(link, whole).into_any_element()
}

/// Asks before a side chat `id` is deleted, then does it; `gone` runs once it is.
pub fn ask_delete(id: String, title: &str, gone: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let title = format!("Delete side chat \"{}\"?", if title.trim().is_empty() { SIDE_CHAT } else { title.trim() });
    let gone = std::rc::Rc::new(gone);
    Dialog::new(move |handle, _, _| {
        let (close, handle_, id, gone) = (handle.clone(), handle.clone(), id.clone(), gone.clone());
        let delete = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            handle_.close(window, cx);
            let id = id.clone();
            let deleted = host::blocking(move |app| branches::branch_delete(app.state(), app.state(), id), cx);
            let gone = gone.clone();
            window
                .spawn(cx, async move |cx| {
                    let deleted = deleted.await;
                    let _ = cx.update(|window, cx| match deleted {
                        Ok(()) => {
                            side::changed(cx);
                            gone(window, cx);
                        }
                        Err(error) => drop(toast_stack::show(Toast::error("Could not delete the side chat").description(error), window, cx)),
                    });
                })
                .detach();
        };
        let buttons = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .child(Button::new("cancel").variant(Variant::Ghost).label("Cancel").on_click(move |_, window, cx| close.close(window, cx)))
            .child(Button::new("delete").variant(Variant::Danger).label("Delete").on_click(delete));
        div().child(Header::new(handle).title(title.clone()).description("This permanently clears its conversation history.")).child(dialog::body().child(buttons))
    })
    .alert()
    .open(window, cx);
}

pub struct SideHead {
    conversation: Entity<Conversation>,
    parent: String,
    /// Beside its source, not in the main view.
    lane: bool,
    pub panel: bool,
    relations: (Held<Relations>, Subscription),
    mention: (Held<Mention>, Subscription),
    rows: usize,
    _heard: Subscription,
}

fn ask_mention(id: &str, cx: &mut Context<SideHead>) -> (Held<Mention>, Subscription) {
    let of = id.to_string();
    // The store refuses the mention until the side chat has a message of its own, and says so.
    let held = query::blocking(format!("{}{id}", side::MENTION), move |app| branches::branch_mention(app.state(), app.state(), of.clone()), cx);
    let watched = query::watch(&held, cx);
    (held, watched)
}

pub fn relations(id: &str, cx: &mut App) -> Held<Relations> {
    let of = id.to_string();
    query::blocking(format!("{}{id}", side::RELATIONS), move |app| branches::branch_relations(app.state(), app.state(), of.clone()), cx)
}

impl SideHead {
    pub fn new(conversation: Entity<Conversation>, parent: String, lane: bool, panel: bool, cx: &mut Context<SideHead>) -> SideHead {
        let id = conversation.read(cx).id.clone();
        let relations = relations(&id, cx);
        let watched = query::watch(&relations, cx);
        let mention = ask_mention(&id, cx);
        let heard = cx.subscribe(&conversation, |this, conversation, _: &Changed, cx| {
            let rows = conversation.read(cx).rows().len();
            if rows != std::mem::replace(&mut this.rows, rows) {
                this.mention.0.update(cx, |mention, cx| mention.refetch(cx));
            }
        });
        let rows = conversation.read(cx).rows().len();
        SideHead { conversation, parent, lane, panel, relations: (relations, watched), mention, rows, _heard: heard }
    }

    fn id(&self, cx: &App) -> String {
        self.conversation.read(cx).id.clone()
    }

    /// The lane goes once the store has answered: a side chat nobody wrote in is deleted with it.
    fn close(&self, window: &mut Window, cx: &mut Context<SideHead>) {
        let (session, parent) = (self.id(cx), self.parent.clone());
        let closed = side::close(session.clone(), cx);
        window
            .spawn(cx, async move |cx| {
                closed.await;
                let _ = cx.update(|window, cx| nav::go(Go::CloseSide { session, parent }, window, cx));
            })
            .detach();
    }

    /// Asked again at the click: the answer shown may be from before the side chat's last message.
    fn add(&self, window: &mut Window, cx: &mut Context<SideHead>) {
        let id = self.id(cx);
        let mention = host::blocking(move |app| branches::branch_mention(app.state(), app.state(), id), cx);
        window
            .spawn(cx, async move |cx| {
                let mention = mention.await;
                let _ = cx.update(|window, cx| match mention {
                    Ok(mention) => nav::go(Go::Insert { session: mention.parent, insert: Insert::Session(mention.link) }, window, cx),
                    Err(error) => drop(toast_stack::show(Toast::error("Add to chat").description(error), window, cx)),
                });
            })
            .detach();
    }
}

impl Render for SideHead {
    fn render(&mut self, _: &mut Window, cx: &mut Context<SideHead>) -> impl IntoElement {
        let (border, muted) = (look(cx).border, look(cx).text_secondary);
        let head = div().id("side-head").flex().flex_none().min_w_0().items_center().gap(px(8.)).border_b_1().border_color(border).px(px(8.)).py(px(4.));
        if self.relations.0.error(cx).is_some() {
            return text(head, 400, 14., 20.).role(Role::Status).text_color(muted).child("This side chat was deleted.");
        }
        let id = self.id(cx);
        let title = data::session(&id, cx).map(|session| session.title).unwrap_or_default();
        let context = self.relations.0.data(cx).and_then(|relations| relations.context.clone());
        // Not `disabled`: the reason must stay within reach of the pointer and the keyboard.
        let reason: Option<SharedString> = match (self.mention.0.error(cx), self.mention.0.data(cx)) {
            (Some(error), _) => Some(error.clone()),
            (None, None) => Some("Available after the first message.".into()),
            _ => None,
        };
        let button = |id: &'static str, label: &'static str, glyph: &str, cx: &App| square(id, i18n::tr(label, cx), glyph, 24., 14., cx);
        let add = bare_square("add", i18n::tr("Add to chat", cx), "plus", 24., 14., cx)
            .when(reason.is_some(), |add| add.opacity(0.5).data("aria-disabled", "true").a11y_synthetic_children(|node| node.parent_node().set_disabled()));
        let ready = reason.is_none();
        let add = add.on_click(cx.listener(move |this, _, window, cx| {
            if ready {
                this.add(window, cx);
            }
        }));
        let hint = reason.unwrap_or_else(|| "Adds this side chat to the main thread's next message.".into());
        let add = Tooltip::text(hint).side(Placement::Bottom).on(div().id("add-hint").child(add));
        let main = self.lane.then(|| {
            let id = id.clone();
            button("main", "Open in main view", "maximize", cx).on_click(move |_, window, cx| side::open(id.clone(), Place::Main, window, cx))
        });
        let name = title.clone();
        let delete = button("delete", "Delete side chat", "delete", cx).on_click(cx.listener(move |this, _, window, cx| {
            let (session, parent) = (this.id(cx), this.parent.clone());
            let gone = move |window: &mut Window, cx: &mut App| nav::go(Go::CloseSide { session: session.clone(), parent: parent.clone() }, window, cx);
            ask_delete(this.id(cx), &name, gone, window, cx);
        }));
        let close = self.lane.then(|| button("close", "Close side chat", "close", cx).on_click(cx.listener(|this, _, window, cx| this.close(window, cx))));
        let shown: SharedString = if title.trim().is_empty() { SIDE_CHAT.into() } else { title.trim().to_string().into() };
        let names = div()
            .flex()
            .flex_1()
            .min_w_0()
            .flex_col()
            .items_start()
            .child(text(div(), 500, 14., 20.).max_w_full().truncate().child(shown))
            .children(context.map(|context| context_link(&context, self.panel, cx)));
        head.role(Role::Banner).aria_label(SIDE_CHAT).child(div().flex_none().text_color(muted).child(icon("message-circle", 14.))).child(names).child(add).children(main).child(delete).children(close)
    }
}
