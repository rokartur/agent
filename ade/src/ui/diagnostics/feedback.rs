//! The card a thread shows when its agent wants to file a report about Agent: the whole report, a switch for the
//! conversation's text, Save and Don't save. A saved report stays in a file on this machine; Agent sends it nowhere,
//! and the user may copy it to post it themselves. Adapted from T3 Code,
//! apps/web/src/components/chat/FeedbackRequestCard.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c)
//! 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::time::Duration;

use ade_host::diagnostics::feedback::{FeedbackAnswer, FeedbackPreview, FeedbackRequest, FeedbackStatus};
use ade_host::diagnostics::{FEEDBACK_EVENT, feedback_answer, feedback_requests};
use ade_host::shell::AppHandle;
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, ElementId, Entity, Hsla, Role, SharedString, Subscription, TextRun, Transformation, Window, div, percentage, px};

use super::model::{FEEDBACK_TRACKER_URL, FeedbackDisplay, feedback_card_preview, feedback_conversation_hint, feedback_fields, feedback_report_text, feedback_trace_lines, feedback_trace_summary};
use super::parts::{Copied, mono};
use crate::host;
use crate::i18n::tr;
use crate::look::{fade, look, radius, text};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::label::Label;
use crate::ui::kit::part;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::switch::Switch;
use crate::ui::settings::layout::press;
use crate::ui::settings::policy;

const TITLE: &str = "Feedback for the Agent team";

fn key(thread: &str) -> String {
    format!("diagnostics/feedback-requests/{thread}")
}

fn ordered(mut requests: Vec<FeedbackRequest>) -> Vec<FeedbackRequest> {
    requests.sort_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id)));
    requests
}

/// Puts a card that appeared or was answered into the thread's list, if the list was read.
fn put(changed: FeedbackRequest, cx: &mut App) {
    let held = requests(&changed.thread, cx);
    let kept = held.data(cx).map(|list| list.iter().filter(|request| request.id != changed.id).cloned().collect::<Vec<_>>());
    if let Some(mut list) = kept {
        let key = key(&changed.thread);
        list.push(changed);
        query::set(&key, ordered(list), cx);
    }
}

/// The report cards of a thread, oldest first.
pub fn requests(thread: &str, cx: &mut App) -> Held<Vec<FeedbackRequest>> {
    let of = thread.to_string();
    let ask = move |app: AppHandle| {
        let of = of.clone();
        async move { feedback_requests(app.state(), Some(of)).await.map(ordered) }
    };
    query::query(key(thread), ask, cx).fresh_for(query::ALWAYS, cx)
}

/// The cards of `thread` for a view that shows them, kept current by the app's events for as long as it holds this.
pub fn follow<V: 'static>(thread: &str, cx: &mut Context<V>) -> (Held<Vec<FeedbackRequest>>, [Subscription; 2]) {
    let held = requests(thread, cx);
    let of = thread.to_string();
    let heard = host::on(FEEDBACK_EVENT, cx, move |_: &mut V, changed: FeedbackRequest, cx| {
        if changed.thread == of {
            put(changed, cx);
        }
    });
    let watched = query::watch(&held, cx);
    (held, [heard, watched])
}

/// One card. The thread view draws a thread's cards, each under the turn that filed it. `thread` is the thread that
/// shows the card: only the thread that asked can answer.
#[derive(IntoElement)]
pub struct RequestCard {
    pub request: FeedbackRequest,
    pub thread: SharedString,
}

#[derive(Default)]
struct Answering {
    sending: bool,
    error: SharedString,
    conversation: bool,
}

fn answer(answering: &Entity<Answering>, request: &FeedbackRequest, reply: FeedbackAnswer, cx: &mut App) {
    // Two clicks can land before the card draws again.
    if answering.read(cx).sending {
        return;
    }
    let conversation = answering.read(cx).conversation;
    let id = request.id.clone();
    answering.update(cx, |answering, cx| {
        (answering.sending, answering.error) = (true, "".into());
        cx.notify();
        let sent = host::call(move |app| async move { feedback_answer(app.clone(), app.state(), id, reply, conversation).await }, cx);
        cx.spawn(async move |answering, cx| {
            let settled = sent.await;
            let _ = answering.update(cx, |answering, cx| {
                answering.sending = false;
                match settled {
                    Ok(settled) => put(settled, cx),
                    Err(error) if error.is_empty() => answering.error = tr("Could not save your answer. Try again.", cx),
                    Err(error) => answering.error = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    });
}

/// A line that opens what is under it, the arrow turned to the side while it is closed.
#[allow(clippy::too_many_arguments)]
fn fold(id: ElementId, words: Div, name: SharedString, weight: u16, before: Option<&str>, open: &Entity<bool>, window: &mut Window, cx: &mut App) -> Div {
    let shown = *open.read(cx);
    let arrow = icon("chevron-down", 14.).transform(Transformation::rotate(percentage(if shown { 0. } else { 0.75 })));
    let (muted, strong) = (look(cx).text_muted, look(cx).foreground);
    let open = open.clone();
    let line = press(id, name, radius::MD, 1., window, cx)
        .data("tag", "summary")
        .flex()
        .justify_start()
        .max_w_full()
        .min_w_0()
        .text_color(muted)
        .hover(move |style| style.text_color(strong))
        .aria_expanded(shown)
        .on_click(move |_, _, cx| {
            open.update(cx, |open, cx| {
                *open = !*open;
                cx.notify();
            })
        });
    let line = text(line, weight, 12., 16.);
    // A card's line has its state before the words and the arrow after them; the outline's has the arrow first.
    let line = match before {
        Some(glyph) => line.min_h(px(24.)).px(px(4.)).gap(px(6.)).child(icon(glyph, 14.)).child(words).child(arrow),
        None => line.gap(px(4.)).child(arrow).child(words),
    };
    div().flex().min_w_0().child(line)
}

/// How wide a line of 14 px is.
fn wide(words: &SharedString, window: &Window, cx: &App) -> f32 {
    let run = TextRun { len: words.len(), font: look(cx).sans.clone(), color: Hsla::default(), background_color: None, underline: None, strikethrough: None };
    f32::from(window.text_system().shape_line(words.clone(), px(14.), &[run], None).width())
}

/// A report as the card shows it: its fields, and the outline of the turns when it carries one.
fn preview(id: &ElementId, preview: &FeedbackPreview, window: &mut Window, cx: &mut App) -> Div {
    let (muted, strong) = (look(cx).text_muted, look(cx).foreground);
    let fields = feedback_fields(preview, cx);
    // Both columns share their rows, the first as wide as its longest label.
    let labels = fields.iter().map(|(label, _)| wide(label, window, cx)).fold(0., f32::max);
    let rows = fields.into_iter().map(|(label, value)| {
        text(div(), 400, 14., 20.)
            .flex()
            .gap(px(12.))
            .child(div().flex_none().w(px(labels)).whitespace_nowrap().text_color(muted).child(label))
            .child(div().min_w_0().flex_1().text_color(strong).child(value))
    });
    let outline = preview.trace.as_ref().map(|trace| {
        let open = window.use_keyed_state(part(id, "outline"), cx, |_, _| false);
        let summary: SharedString = feedback_trace_summary(trace, cx).into();
        let line = fold(part(id, "outline-line"), div().min_w_0().child(Label::new(summary.clone())), summary, 400, None, &open, window, cx);
        let entries = open.read(cx).then(|| {
            let lines = feedback_trace_lines(trace, cx)
                .into_iter()
                .map(|(line, words)| div().min_w_0().child(div().text_color(muted).child(line)).children(words.map(|words| div().mt(px(2.)).mb(px(4.)).text_color(strong).child(words))));
            let lines = mono(text(div(), 400, 12., 16.), cx).flex().flex_col().gap(px(4.)).children(lines);
            ScrollArea::plain(part(id, "outline-lines"), ScrollbarAxis::Vertical).mt(px(8.)).max_h(px(320.)).child(lines)
        });
        div().min_w_0().child(line).children(entries)
    });
    div().flex().min_w_0().flex_col().gap(px(8.)).child(div().flex().flex_col().gap(px(4.)).children(rows)).children(outline)
}

impl RenderOnce for RequestCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let RequestCard { request, thread } = self;
        let id = ElementId::from(SharedString::from(format!("feedback {}", request.id)));
        let title = tr(TITLE, cx);
        let display = FeedbackDisplay::of(request.status, thread.as_ref() == request.thread.as_str());
        if display != FeedbackDisplay::Pending {
            return settled(id, title, &request, display, window, cx).into_any_element();
        }
        let state = window.use_keyed_state(part(&id, "answer"), cx, |_, _| Answering::default());
        let (sending, error, conversation) = (state.read(cx).sending, state.read(cx).error.clone(), state.read(cx).conversation);
        let (muted, strong) = (look(cx).text_muted, look(cx).foreground);
        let switch = request.conversation_trace.as_ref().map(|trace| {
            let (label, hint) = (tr("Include the conversation", cx), feedback_conversation_hint(trace, cx));
            let words =
                div().flex().min_w_0().flex_col().child(text(div(), 400, 14., 20.).text_color(strong).child(label.clone())).child(text(div(), 400, 12., 16.).text_color(muted).child(Label::new(hint)));
            let flip = {
                let state = state.clone();
                move |on: bool, cx: &mut App| {
                    state.update(cx, |state, cx| {
                        state.conversation = on;
                        cx.notify();
                    })
                }
            };
            let press = flip.clone();
            let switch = Switch::new(part(&id, "conversation"), conversation).name(label).disabled(sending).on_change(move |on, _, cx| flip(on, cx));
            let row = div().id(part(&id, "conversation-row")).flex().min_w_0().items_center().justify_between().gap(px(12.)).px(px(4.)).child(words).child(switch);
            row.when(!sending, |row| row.on_click(move |_, _, cx| press(!conversation, cx)))
        });
        let button = |name: &'static str, label: &str, variant, reply: fn() -> FeedbackAnswer, cx: &App| {
            let (state, request) = (state.clone(), request.clone());
            Button::new(part(&id, name)).size_of(Size::Sm).variant(variant).label(tr(label, cx)).disabled(sending).on_click(move |_, _, cx| answer(&state, &request, reply(), cx))
        };
        let buttons = div().flex().flex_wrap().items_center().justify_end().gap(px(4.)).child(button("save", "Save", Variant::Primary, || FeedbackAnswer::Save, cx)).child(button(
            "decline",
            "Don't save",
            Variant::Ghost,
            || FeedbackAnswer::Decline,
            cx,
        ));
        let danger = look(cx).danger;
        let failed = (!error.is_empty()).then(|| text(div(), 400, 12., 16.).id(part(&id, "error")).role(Role::Alert).aria_label(error.clone()).px(px(4.)).text_color(danger).child(error));
        let report = div().px(px(4.)).child(preview(&id, &feedback_card_preview(&request, conversation), window, cx));
        let look = look(cx);
        let notice = tr("This is everything the report holds. Save keeps it in a file on this machine. Nothing is sent anywhere, and nothing is kept unless you press Save.", cx);
        let inside = div()
            .flex()
            .min_w_0()
            .flex_col()
            .gap(px(10.))
            .rounded(radius::LG)
            .border_1()
            .border_color(look.border)
            .bg(look.background)
            .px(px(10.))
            .pt(px(8.))
            .pb(px(10.))
            .child(text(div(), 400, 12., 16.).min_w_0().px(px(4.)).text_color(muted).child(Label::new(notice)))
            .children(switch)
            .child(report)
            .children(failed)
            .child(buttons);
        let head = div()
            .flex()
            .min_h(px(36.))
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .pb(px(4.))
            .child(div().flex_none().text_color(muted).child(icon("message-square", 16.)))
            .child(text(div(), 500, 14., 20.).min_w_0().flex_1().text_color(strong).child(Label::new(tr("Save this report for the Agent team?", cx)).balance()));
        div()
            .id(id)
            .role(Role::Group)
            .aria_label(title)
            .data("feedback-request", &request.id)
            .data("status", status(&request))
            .flex()
            .min_w_0()
            .flex_col()
            .rounded(radius::XL)
            .border_1()
            .border_color(fade(look.border, 0.6))
            .bg(look.surface_raised)
            .p(px(4.))
            .child(head)
            .child(inside)
            .into_any_element()
    }
}

/// How the tests know where a card stands.
fn status(request: &FeedbackRequest) -> &'static str {
    match request.status {
        FeedbackStatus::Pending => "pending",
        FeedbackStatus::Saved => "saved",
        FeedbackStatus::Declined => "declined",
        FeedbackStatus::Cancelled => "cancelled",
    }
}

/// An answered card, or one another thread has to answer: a line that opens the report.
fn settled(id: ElementId, title: SharedString, request: &FeedbackRequest, display: FeedbackDisplay, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let open = window.use_keyed_state(part(&id, "open"), cx, |_, _| false);
    let glyph = match display {
        FeedbackDisplay::PendingElsewhere => "lock",
        FeedbackDisplay::Saved => "check",
        _ => "minus",
    };
    let words: SharedString = format!("{title} · {}", tr(display.label(), cx)).into();
    let line = fold(part(&id, "line"), div().min_w_0().truncate().child(words.clone()), words, 500, Some(glyph), &open, window, cx);
    let report = open.read(cx).then(|| {
        let actions = (display == FeedbackDisplay::Saved).then(|| saved_actions(&id, &request.preview, window, cx));
        div().flex().min_w_0().flex_col().gap(px(8.)).pt(px(8.)).pb(px(4.)).pl(px(20.)).child(preview(&id, &request.preview, window, cx)).children(actions)
    });
    div().id(id).data("tag", "details").data("feedback-request", &request.id).data("status", status(request)).min_w_0().child(line).children(report)
}

fn saved_actions(id: &ElementId, preview: &FeedbackPreview, window: &mut Window, cx: &mut App) -> AnyElement {
    let copied = window.use_keyed_state(part(id, "copied"), cx, |_, _| Copied::default());
    let now = copied.read(cx).now;
    let label = if now {
        "Copied"
    } else if copied.read(cx).failed {
        "Could not copy the report"
    } else {
        "Copy report"
    };
    let preview = preview.clone();
    let copy =
        Button::new(part(id, "copy")).size_of(Size::Sm).variant(Variant::Ghost).icon(if now { "check" } else { "copy" }, 14.).label(tr(label, cx)).on_click(
            move |_, _, cx| {
                let report = feedback_report_text(&preview, cx);
                copied.update(cx, |copied, cx| copied.copy(report, Duration::from_millis(1500), cx));
            },
        );
    let tracker =
        Button::new(part(id, "tracker")).size_of(Size::Sm).variant(Variant::Ghost).label(tr("Open issue tracker", cx)).on_click(|_, window, cx| policy::open(FEEDBACK_TRACKER_URL.into(), window, cx));
    div().flex().flex_wrap().items_center().gap(px(4.)).child(copy).child(tracker).into_any_element()
}
