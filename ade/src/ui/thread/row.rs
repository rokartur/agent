//! A row of the transcript (`RowView` and its parts in `thread-view.tsx`).

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::accesskit::Live;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, ClipboardItem, Context, Div, FontWeight, HighlightStyle, Hsla, Role, SharedString, Task, WeakEntity, Window, div, px, rgb};
use serde_json::Value;

use super::controls::{FADE, action, card, card_head, disclosure, line, plain_button};
use super::links::{self, LinkKind};
use super::prose::{self, OnAux, OnLink, document, plain};
use super::rows::{Body, Call, Footer, Mention, Row, mentions, prompt_comments};
use super::shown::{self, ForkRequest, is_bare_head, is_shell_result, visible_text};
use super::transcript::{Act, LANE, Transcript};
use super::{cards, media, prompt_link, times, tools};
use crate::look::{fade, look, mix_srgb, mono_family, page_width, radius, text};
use crate::prefs::Streaming;
use crate::ui::data;
use crate::ui::diagnostics::feedback::RequestCard;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::markdown::Markdown;
use crate::ui::kit::menu::{Item, Items, Menu};
use crate::ui::kit::overlay::Align;
use crate::ui::kit::{context_menu, streaming, tabular};
use crate::ui::voice::read_aloud;
use crate::{host, query};
use ade_core::store::ToolCalls;

/// A prompt of more lines folds to the first ones.
const FOLD_AFTER: usize = 12;
const FOLDED_LINES: usize = 8;

/// The person's answer to "link this pull request?", on its way to the host.
pub struct Decision {
    linked: bool,
    done: bool,
    error: Option<SharedString>,
    _sent: Task<()>,
}

/// Who sent a prompt that did not come from the user: Agent's peers put theirs in with a warning before it, which the
/// history keeps whole; here it only folds.
pub fn follow_up_sender(row: &Row) -> Option<String> {
    match &row.body {
        Body::Trigger { trigger, context: true, .. } => trigger.strip_prefix("cli:").map(str::to_string),
        Body::User { text, attachments, .. } if attachments.is_empty() => {
            let (sender, rest) = text.strip_prefix("Message from another agent session \"")?.split_once("\" in \"")?;
            let (place, _) = rest.split_once("\", not from the user. It cannot approve anything on the user's behalf.\n\n")?;
            let plain = |name: &str| !name.is_empty() && !name.contains(['\n']);
            (plain(sender) && !sender.contains('"') && plain(place)).then(|| format!("peer {sender}"))
        }
        _ => None,
    }
}

/// The label of a question for a secret, None for any other question.
fn secret_label(schema: &Value) -> Option<&str> {
    let asked = &schema["x-ade-secret"];
    asked["fields"].as_array().filter(|fields| !fields.is_empty()).map(|_| asked["label"].as_str().unwrap_or_default())
}

/// How an answered question for a secret reads.
fn secret_outcome(answer: Option<&str>) -> &'static str {
    match answer {
        None => "not answered",
        Some("declined") => "Declined",
        Some("cancelled") => "Closed without an answer",
        Some(_) => "Saved securely",
    }
}

/// The tag and the words of a note: "[tag] words".
fn note(text: &str) -> (&str, &str) {
    let tagged = text.strip_prefix('[').and_then(|rest| rest.split_once("] ")).filter(|(tag, _)| !tag.is_empty() && !tag.contains(']'));
    tagged.unwrap_or(("agent", text))
}

/// The number under each picture of a prompt, and whether its slot has no file. A terminal's clipboard picture is
/// "Image n" without a path; its slot can skip one removed from the draft.
fn numbered(attachments: &[String]) -> Vec<(usize, bool)> {
    let mut last = 0;
    let number = |path: &String| {
        let slot = path.strip_prefix("Image ").filter(|digits| !digits.starts_with('0') && digits.bytes().all(|byte| byte.is_ascii_digit())).and_then(|digits| digits.parse().ok());
        if let Some(slot) = slot {
            last = slot;
            return (slot, true);
        }
        if media::kind(path) != media::Kind::Image {
            return (0, false);
        }
        last += 1;
        (last, false)
    };
    attachments.iter().map(number).collect()
}

/// What a turn's head says once it is over.
pub(super) fn ended_label(footer: &Footer) -> Option<String> {
    let ended = footer.ended.as_ref()?;
    let took = times::duration(footer.timing.as_ref().map_or(ended.at as f64 - footer.started as f64, |timing| timing.elapsed as f64));
    Some(match ended.reason.as_str() {
        "end_turn" => format!("Worked for {took}"),
        "cancelled" => format!("You stopped after {took}"),
        "aborted" => "Interrupted: the app closed during this turn".into(),
        reason => format!("Ended ({}) after {took}", reason.replace('_', " ")),
    })
}

/// A chip under a prompt: a file, a skill or a session it names.
fn chip(glyph: &str, label: impl Into<SharedString>, cx: &App) -> Div {
    let look = look(cx);
    text(div(), 400, 12., 16.)
        .flex()
        .h(px(28.))
        .items_center()
        .gap(px(4.))
        .rounded_full()
        .border_1()
        .border_color(look.border)
        .px(px(8.))
        .text_color(look.text_secondary)
        .child(icon(glyph, 16.))
        .child(label.into())
}

/// What a row is called to the end to end tests, by the names the web's rows have.
pub(super) fn kind_of(body: &Body) -> &'static str {
    match body {
        Body::User { .. } => "user",
        Body::Text(_) => "text",
        Body::Sent { .. } => "sent",
        Body::Thought(_) => "thought",
        Body::Image { .. } => "image",
        Body::Tools { .. } => "tools",
        Body::Subagent { .. } => "subagent",
        Body::Report { .. } => "report",
        Body::Trigger { .. } => "trigger",
        Body::LinkRequest { .. } => "link_request",
        Body::Gate { .. } => "gate",
        Body::Plan(_) => "plan",
        Body::Permission(_) => "permission",
        Body::Question(_) => "question",
        Body::Divider(_) => "divider",
        Body::Note(_) => "note",
        Body::Banner { .. } => "banner",
        Body::Html { .. } => "html",
        Body::Footer(_) => "footer",
    }
}

/// The part of a row a selection can be quoted from.
fn cited(child: impl IntoElement) -> AnyElement {
    div().data("cite-source", "").child(child).into_any_element()
}

impl Transcript {
    pub(super) fn draw_row(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Transcript>) -> AnyElement {
        let row = self.shown.rows[ix].clone();
        let at = self.shown.source[ix];
        let actions = self.draw_actions(&row, at, cx);
        let below = match row.body {
            Body::Footer(_) => 6.,
            Body::User { .. } => 16.,
            _ if actions.is_some() => 16.,
            _ => 8.,
        };
        let name = match row.body {
            Body::User { .. } => Some("You"),
            Body::Text(_) | Body::Sent { .. } => Some("Agent"),
            _ => None,
        };
        let marked = look(cx).surface_muted;
        let flash = self.flash.as_ref().is_some_and(|(id, _)| *id == row.id);
        let wide = matches!(row.body, Body::Html { app: None, .. });
        let body = self.draw_body(ix, at, &row, window, cx);
        let side = if page_width(window, cx) >= 640. { 48. } else { 12. };
        let feedback = self.draw_feedback(ix);
        div()
            .id(("row", row.id as u64))
            .data("index", ix)
            .data("row", kind_of(&row.body))
            .data("reading-id", format!("{}-{}", self.session, row.id))
            .w_full()
            .px(px(side))
            .child(
                div()
                    .id("body")
                    .when_some(name, |body, name| body.role(Role::Article).aria_label(name))
                    .group("row")
                    .relative()
                    .mx_auto()
                    .w_full()
                    .rounded(radius::LG)
                    .when(!wide, |body| body.max_w(LANE))
                    .pb(px(below))
                    .transition_colors(Duration::from_millis(500))
                    .when(flash, |body| body.bg(marked))
                    .child(body)
                    .children(actions),
            )
            .children(feedback)
            .into_any_element()
    }

    /// Under a prompt or a reply, shown under the pointer or with the focus in it: a prompt's at its bubble's end with
    /// the time it was sent, a reply's under its start.
    fn draw_actions(&mut self, row: &Rc<Row>, at: usize, cx: &mut Context<Transcript>) -> Option<AnyElement> {
        let current = row.is_current();
        let bar = text(div(), 400, 12., 16.).id("actions").flex().items_center().font_features(tabular()).opacity(0.).transition_colors(FADE).group_hover("row", |bar| bar.opacity(1.));
        match &row.body {
            Body::User { text, at: sent, .. } => {
                let link = prompt_link::prompt_link_for(text);
                let time = sent.map(|sent| div().px(px(4.)).text_color(look(cx).text_muted).child(times::clock(sent, times::now(), cx)));
                let rewind = (current && self.can.rewind).then(|| {
                    let prompt = text.clone();
                    let nth = shown::prompts_before(self.conversation.read(cx).rows(), at);
                    action("rewind", "Rewind to here", "undo-2", cx, cx.listener(move |_, _, _, cx| cx.emit(Act::Rewind { nth, prompt: prompt.clone() })))
                });
                let edit = (current && self.can.edit).then(|| {
                    let prompt = text.clone();
                    action("edit", "Edit as a new prompt", "pencil", cx, cx.listener(move |_, _, _, cx| cx.emit(Act::Edit(prompt.clone()))))
                });
                let copy = self.draw_copy(row.id, "Copy message", "copy", text.clone(), cx);
                let share = link.map(|link| self.draw_copy(row.id, "Copy prompt link", "external-link", link, cx));
                let bar = bar.ml_auto().mt(px(4.)).max_w(gpui_kit::relative(0.8)).w_full().justify_end().gap(px(2.)).pr(px(4.)).in_focus(|bar| bar.opacity(1.));
                Some(bar.children(time).children(rewind).children(edit).child(copy).children(share).into_any_element())
            }
            // As T3 Code, a reply offers its actions once its turn is over, and only the turn's last reply.
            Body::Sent { text, .. } | Body::Text(text) if matches!(row.body, Body::Sent { .. }) || self.last.contains(&at) => {
                let turns = self.can.fork.then(|| shown::fork_turns(self.conversation.read(cx).rows(), at)).flatten();
                let copy = self.draw_copy(row.id, "Copy message", "copy", text.clone(), cx);
                let fork = turns.map(|turns| action("fork", "Fork from this response", "git-branch", cx, cx.listener(move |_, _, _, cx| cx.emit(Act::Fork(ForkRequest { turns, summary: false })))));
                let reply = (current && at < self.running && self.can.reply).then(|| {
                    let citation = shown::citation_of(&self.session, self.conversation.read(cx).rows(), at, text);
                    action("reply", "Reply to this response", "message-circle", cx, cx.listener(move |_, _, _, cx| cx.emit(Act::Reply(citation.clone()))))
                });
                let read = {
                    let words = self.words(row, text);
                    read_aloud::button(&self.reader, &format!("{}-{}", self.session, row.id), words, cx)
                };
                let me = cx.weak_entity();
                let more = turns.filter(|_| self.can.summarize).map(|turns| {
                    let look = look(cx);
                    let (muted, foreground, secondary) = (look.surface_muted, look.foreground, look.text_secondary);
                    Menu::new("more")
                        .align(Align::Start)
                        .trigger(move |trigger| {
                            let button = plain_button("more-actions", "More actions")
                                .track_focus(&trigger.focus)
                                .flex()
                                .size(px(24.))
                                .items_center()
                                .justify_center()
                                .rounded(radius::MD)
                                .text_color(secondary)
                                .hover(move |button| button.bg(muted).text_color(foreground))
                                .child(icon("ellipsis", 14.));
                            crate::ui::kit::tooltip::tip(button, "More actions".into())
                        })
                        .content(move |items, _, _| {
                            let me = me.clone();
                            items.item(Item::new("Fork from here with a summary").on_select(move |_, cx| drop(me.update(cx, |_, cx| cx.emit(Act::Fork(ForkRequest { turns, summary: true }))))))
                        })
                });
                let bar = bar.mt(px(6.)).gap(px(8.)).px(px(4.)).in_focus(|bar| bar.opacity(1.));
                Some(bar.child(copy).children(fork).children(reply).children(read).children(more).into_any_element())
            }
            _ => None,
        }
    }

    /// A check for a moment once the text is on the clipboard.
    fn draw_copy(&self, id: i64, label: &'static str, glyph: &str, text: String, cx: &mut Context<Transcript>) -> gpui_kit::base::Button {
        let glyph = if self.copied.contains_key(&(id, label)) { "check" } else { glyph };
        action(label, label, glyph, cx, cx.listener(move |this, _, _, cx| this.copy(id, label, text.clone(), cx)))
    }

    /// The reports the agent filed in a turn stand under its last row.
    fn draw_feedback(&self, ix: usize) -> Option<impl IntoElement + use<>> {
        let filed = self.filed.get(&ix)?;
        let cards = filed.iter().map(|request| RequestCard { request: request.clone(), thread: self.session.clone() });
        Some(div().id("feedback").data("thread-feedback", "").flex().flex_col().gap(px(8.)).mx_auto().w_full().min_w_0().max_w(LANE).pb(px(8.)).children(cards))
    }

    fn draw_body(&mut self, ix: usize, at: usize, row: &Rc<Row>, window: &mut Window, cx: &mut Context<Transcript>) -> AnyElement {
        let id = row.id;
        let look = look(cx);
        let (secondary, danger, warning, success, foreground, border) = (look.text_secondary, look.danger, look.warning, look.success, look.foreground, look.border);
        let on_link = self.on_link.clone();
        let words_at = |words: Div| crate::look::page::text(words, 400, 13., 19.5);
        if let Some(sender) = follow_up_sender(row) {
            let open = self.is_open(row, None, cx);
            let whole = match &row.body {
                Body::Trigger { text, .. } | Body::User { text, .. } => self.words(row, text),
                _ => SharedString::default(),
            };
            let head = disclosure("sender", open, Some("inbox"), sender, false, secondary, cx.listener(move |this, _, _, cx| this.toggle(id, None, cx)));
            let body = open.then(|| document("text", words_at(div()).pl(px(20.)).text_color(secondary).child(prose::linked("words", whole, &on_link).on_aux(on_aux(cx))), self.marks(ix), None, cx));
            return div().child(head).children(body).into_any_element();
        }
        // A request waits over the composer, with all it asks.
        let pending = self.asked == Some(id) || at >= self.running && matches!(&row.body, Body::Question(question) if question.answer.is_none());
        match &row.body {
            Body::User { text, attachments, .. } => self.draw_user(ix, row, text, attachments, window, cx),
            Body::Text(text) => {
                let (live, coming) = (self.streaming.mode == Streaming::Live, self.streamed == Some(ix));
                let whole = self.words(row, text);
                let paced = streaming::smooth(("pace", id as u64), &whole, coming && live, window, cx).0;
                let visible = if coming && live {
                    paced
                } else if coming {
                    visible_text(&whole, self.streaming.mode).into()
                } else {
                    whole
                };
                self.draw_reply(ix, id, visible, coming, live, cx)
            }
            Body::Sent { text, .. } => {
                let words = self.words(row, text);
                self.draw_reply(ix, id, words, false, false, cx)
            }
            Body::Thought(thought) => {
                let open = self.is_open(row, None, cx);
                let head = disclosure("thinking", open, None, "Thinking", false, secondary, cx.listener(move |this, _, _, cx| this.toggle(id, None, cx)));
                let words: SharedString = if open { self.words(row, thought) } else { thought.splitn(3, '\n').take(2).collect::<Vec<_>>().join("\n").into() };
                let body =
                    words_at(div()).pl(px(20.)).text_color(secondary).when(!open, |body| body.line_clamp(2)).map(|body| if open { body.child(plain(words).pretty()) } else { body.child(words) });
                div().child(head).child(document("text", body, self.marks(ix), None, cx)).into_any_element()
            }
            Body::Image { mime, data } => media::picture(("image", id as u64), mime, data, window, cx),
            Body::Tools { calls, cards } => {
                let work = self.draw_tools(row, calls, window, cx);
                let results: Vec<AnyElement> = calls
                    .iter()
                    .chain(cards)
                    .enumerate()
                    .filter_map(|(nth, call)| if is_shell_result(call) { Some(self.draw_shell(id, nth, call, window, cx)) } else { cards::card(nth, call, cx) })
                    .collect();
                document("text", div().children(work).children(results), self.marks(ix), None, cx).into_any_element()
            }
            Body::Html { app: Some(app), .. } => self.draw_app(id, app, window, cx),
            Body::Html { html, app: None } => self.draw_visual(id, html, None, window, cx),
            Body::Report { title, text, .. } => {
                let words = self.words(row, text);
                let body = document("text", self.markdown(words, false, cx), self.marks(ix), self.spoken(id, cx), cx);
                card(cx).child(card_head("bot", secondary, format!("Report from {title}"))).child(cited(body)).into_any_element()
            }
            Body::Trigger { trigger, text, context } => {
                let (glyph, lead) = match trigger.as_str() {
                    "schedule" => ("calendar", "Started by a schedule".to_string()),
                    _ if *context => ("inbox", format!("Kept for the next prompt ({trigger})")),
                    _ => ("bell", format!("Woke on {trigger}")),
                };
                let line = words_at(div())
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_color(secondary)
                    .child(icon(glyph, 16.))
                    .child(div().flex_none().font_weight(FontWeight::MEDIUM).child(lead))
                    .child(div().min_w_0().truncate().child(text.clone()));
                line.into_any_element()
            }
            Body::LinkRequest { seq, link, number, answer } => {
                let noun = if link == "pr" { "pull request" } else { "issue" };
                let asks = div().min_w_0().flex_1().child(plain(format!("The agent asks to link {noun} #{number} to this session")));
                let decision = self.draw_decision(*seq, link, *number, *answer, cx);
                card(cx).child(words_at(div()).flex().items_center().gap(px(8.)).child(icon("github", 16.).text_color(secondary)).child(asks).child(decision)).into_any_element()
            }
            Body::Gate { text, decided } => {
                let title = if *decided { "Decision sent" } else { "Needs your decision: answer in the composer" };
                let words = self.words(row, text);
                let body = document("text", self.markdown(words, false, cx), self.marks(ix), None, cx);
                card(cx).child(card_head("triangle-alert", warning, title)).child(body).into_any_element()
            }
            Body::Subagent { call, steps } => self.draw_subagent(call, steps, cx),
            Body::Plan(entries) => {
                let title = text_of("Tasks", 500);
                let entries = entries.iter().map(|entry| {
                    let (glyph, color, done) = match entry.status.as_str() {
                        "completed" => ("circle-check", success, true),
                        "in_progress" => ("loader-circle", foreground, false),
                        _ => ("square", secondary, false),
                    };
                    let words = plain(entry.content.clone()).styled(if done { vec![(0..entry.content.len(), struck())] } else { Vec::new() });
                    crate::look::page::text(div(), 400, 13., 19.5)
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(icon(glyph, 16.).text_color(color))
                        .child(div().min_w_0().when(done, |words| words.text_color(secondary)).child(words))
                });
                let body = div().flex().flex_col().gap(px(8.)).child(title).children(entries);
                card(cx).child(document("text", body, self.marks(ix), None, cx)).into_any_element()
            }
            Body::Permission(_) if pending => line("triangle-alert", warning, "Approval requested").into_any_element(),
            Body::Permission(permission) => {
                // An open question shows its hooks beside its buttons.
                let preview = if permission.answer.is_some() || tools::push_hooks(&permission.tool).is_none() { tools::tool_preview(&permission.tool, cx) } else { Vec::new() };
                let answer = permission.answer.clone().unwrap_or_else(|| "not answered".into());
                let body = div().flex().flex_col().gap(px(8.)).children(preview).child(text(div(), 400, 12., 16.).text_color(secondary).child(plain(answer).pretty()));
                card(cx).child(card_head("triangle-alert", warning, permission.title.clone())).child(document("text", body, self.marks(ix), None, cx)).into_any_element()
            }
            Body::Question(_) if pending => line("message-circle", secondary, "Input requested").into_any_element(),
            Body::Question(question) => {
                if let Some(label) = secret_label(&question.schema) {
                    let glyph = if question.answer.as_deref().is_some_and(|answer| answer.starts_with("answered")) { "check" } else { "minus" };
                    return line(glyph, secondary, plain(format!("{label} · {}", secret_outcome(question.answer.as_deref())))).text_color(secondary).into_any_element();
                }
                let words = self.words(row, &question.message);
                let answer = question.answer.clone().unwrap_or_else(|| "not answered".into());
                let body = div().flex().flex_col().gap(px(8.)).child(self.markdown(words, false, cx)).child(text(div(), 400, 12., 16.).text_color(secondary).child(plain(answer).pretty()));
                card(cx).child(document("text", body, self.marks(ix), None, cx)).into_any_element()
            }
            Body::Divider(words) => {
                let rule = || div().h(px(1.)).flex_1().bg(border);
                text(div(), 400, 12., 16.)
                    .id("divider")
                    .role(Role::Splitter)
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .text_color(secondary)
                    .child(rule())
                    .child(words.clone())
                    .child(rule())
                    .into_any_element()
            }
            Body::Note(whole) => {
                let lower = whole.to_lowercase();
                let failed = lower.contains("error") || lower.contains("fail");
                let color = if failed { danger } else { secondary };
                let (tag, said) = note(whole);
                let lead = format!("* {tag}: ");
                let medium = HighlightStyle { font_weight: Some(FontWeight::MEDIUM), ..Default::default() };
                let words = plain(format!("{lead}{said}")).pretty().styled(vec![(0..lead.len(), medium)]);
                document("text", words_at(div()).when(failed, |words| words.data("class", "text-danger")).text_color(color).child(words), self.marks(ix), None, cx).into_any_element()
            }
            Body::Banner { text, rate_limit, at: came } => self.draw_banner(ix, at, text, *rate_limit, *came, cx),
            Body::Footer(footer) => self.draw_footer(at, id, footer, cx),
        }
    }

    /// Markdown whose links open, and show what else can be done with them on a right click.
    fn markdown(&self, words: SharedString, streaming: bool, cx: &mut Context<Transcript>) -> Markdown {
        let on_aux = on_aux(cx);
        prose::markdown("words", words, streaming, &self.on_link, cx).on_aux(move |target, event, window, cx| on_aux(&target.href, target.image, event, window, cx))
    }

    /// An answer's Markdown. While it comes, `live` shows a caret after it.
    fn draw_reply(&mut self, ix: usize, id: i64, words: SharedString, coming: bool, live: bool, cx: &mut Context<Transcript>) -> AnyElement {
        let body = self.markdown(words, coming && live, cx);
        cited(document("text", div().px(px(4.)).py(px(2.)).child(body), self.marks(ix), self.spoken(id, cx), cx))
    }

    fn draw_user(&mut self, ix: usize, row: &Rc<Row>, prompt: &str, attachments: &[String], window: &mut Window, cx: &mut Context<Transcript>) -> AnyElement {
        let id = row.id;
        let look = look(cx);
        let (secondary, dark) = (look.text_secondary, look.dark);
        // The web's own mixes, `--transcript-message-surface` in transcript.css.
        let bubble: Hsla = if dark { mix_srgb(rgb(0x0a0a0a).into(), 0.92, rgb(0xffffff).into()) } else { mix_srgb(rgb(0xe4e4e7).into(), 0.55, rgb(0xf4f4f5).into()) };
        let mono = mono_family(cx);
        let small = || text(div(), 400, 12., 16.);
        let mut fold = None;
        let words = if let Some(comments) = prompt_comments(prompt) {
            let comments =
                comments.into_iter().map(|(anchor, comment)| div().child(small().font_family(mono.clone()).text_color(secondary).child(plain(anchor).pretty())).child(plain(comment).pretty()));
            div().flex().flex_col().gap(px(8.)).child(small().text_color(secondary).child(plain("Review comments"))).children(comments)
        } else {
            let (long, open) = (prompt.split('\n').nth(FOLD_AFTER).is_some(), self.is_open(row, None, cx));
            fold = long.then(|| {
                let label = if open { "Show less" } else { "Show more" };
                text(plain_button("fold", label), 400, 12., 16.).pt(px(4.)).text_color(secondary).child(label).on_click(cx.listener(move |this, _, _, cx| this.toggle(id, None, cx)))
            });
            let shown: SharedString = if long && !open { prompt.split('\n').take(FOLDED_LINES).collect::<Vec<_>>().join("\n").into() } else { self.words(row, prompt) };
            div().child(plain(shown).pretty())
        };
        let bubble = text(div(), 400, 14., 22.75)
            .data("class", "bubble")
            .relative()
            .max_w(gpui_kit::relative(0.8))
            .min_w_0()
            .rounded(radius::XL2)
            .bg(bubble)
            .p(px(12.))
            .child(document("text", words, self.marks(ix), None, cx))
            .children(fold);
        let named = mentions(prompt);
        let chips: Vec<AnyElement> = named
            .into_iter()
            .enumerate()
            .map(|(nth, mention)| match mention {
                Mention::File(path) => chip("file", path, cx).into_any_element(),
                Mention::Skill(name) => chip("book-open", name, cx).into_any_element(),
                Mention::Session(session) => self.draw_session_chip(nth, session, cx),
            })
            .collect();
        let numbers = numbered(attachments);
        let files: Vec<AnyElement> = attachments
            .iter()
            .zip(numbers)
            .enumerate()
            .map(|(nth, (path, (number, slot)))| {
                let roll = {
                    let me = cx.weak_entity();
                    move |by, cx: &mut App| drop(me.update(cx, |this, cx| this.roll(by, cx)))
                };
                let file = (!slot).then(|| media::attachment(SharedString::from(format!("attachment {} {nth}", row.id)), path, self.folder.as_deref(), roll, window, cx));
                let number = (number > 0).then(|| small().data("image-index", number).text_color(secondary).child(format!("[Image #{number}]")));
                div().flex().flex_col().min_w_0().items_center().gap(px(4.)).children(file).children(number).into_any_element()
            })
            .collect();
        let under = (!chips.is_empty() || !files.is_empty()).then(|| div().flex().flex_wrap().justify_end().gap(px(4.)).children(chips).children(files));
        div().flex().flex_col().items_end().gap(px(4.)).child(bubble).children(under).into_any_element()
    }

    fn draw_session_chip(&mut self, nth: usize, session: String, cx: &mut Context<Transcript>) -> AnyElement {
        if self.sessions.is_none() {
            let held = data::sessions(cx);
            let watched = query::watch(&held, cx);
            self.sessions = Some((held, watched));
        }
        let list = self.sessions.as_ref().and_then(|(held, _)| held.data(cx).cloned());
        let Some(list) = list else { return chip("inbox", "Session", cx).into_any_element() };
        let Some(found) = list.iter().find(|item| item.id == session) else { return chip("inbox", "Session unavailable", cx).data("unavailable", "").into_any_element() };
        let title = if found.title.is_empty() { "Session".to_string() } else { found.title.clone() };
        let on_link = self.on_link.clone();
        let open = move |event: &ClickEvent, window: &mut Window, cx: &mut App| on_link(&format!("ade://session/{session}"), event.modifiers().secondary(cx), window, cx);
        chip("inbox", title.clone(), cx).id(("session", nth)).role(Role::Link).aria_label(title).cursor_pointer().on_click(open).into_any_element()
    }

    /// The person's answer to a link the agent asked for, once given, or the buttons to give it.
    fn draw_decision(&mut self, seq: Option<u64>, link: &str, number: u64, answer: Option<bool>, cx: &mut Context<Transcript>) -> AnyElement {
        let look = look(cx);
        let (secondary, danger) = (look.text_secondary, look.danger);
        let made = seq.and_then(|seq| self.decisions.get(&seq));
        let said = |words: &'static str| div().text_color(secondary).child(words).into_any_element();
        if let Some(linked) = answer.or_else(|| made.filter(|made| made.done).map(|made| made.linked)) {
            return said(if linked { "Linked" } else { "Dismissed" });
        }
        let Some(seq) = seq.filter(|_| matches!(link, "pr" | "issue") && number >= 1) else { return said("Unavailable") };
        let busy = made.is_some_and(|made| made.error.is_none());
        let error = made.and_then(|made| made.error.clone());
        let button = |id: &'static str, label: &'static str, variant, linked| {
            let kind = link.to_string();
            Button::new(id)
                .variant(variant)
                .size_of(Size::Sm)
                .label(label)
                .disabled(busy)
                .on_click(cx.listener(move |this: &mut Transcript, _: &ClickEvent, _, cx| this.decide(seq, kind.clone(), number, linked, cx)))
        };
        let buttons = [button("link", "Link", Variant::Secondary, true), button("dismiss", "Dismiss", Variant::Ghost, false)];
        div().flex().flex_wrap().gap(px(4.)).children(buttons).children(error.map(|error| div().id("problem").role(Role::Alert).text_color(danger).child(error))).into_any_element()
    }

    fn decide(&mut self, seq: u64, kind: String, number: u64, linked: bool, cx: &mut Context<Transcript>) {
        let session = self.session.to_string();
        let sent = host::blocking(move |app| ade_host::ipc::forge_answer_link(app.clone(), app.state(), session, kind, number, seq, linked), cx);
        let heard = cx.spawn(async move |this, cx| {
            let answer = sent.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(decision) = this.decisions.get_mut(&seq) {
                    decision.done = answer.is_ok();
                    decision.error = answer.err().map(SharedString::from);
                }
                for prefix in ["forge-links", "forge-item", data::SESSIONS, data::SIDEBAR] {
                    query::invalidate(prefix, cx);
                }
                cx.notify();
            });
        });
        self.decisions.insert(seq, Decision { linked, done: false, error: None, _sent: heard });
        cx.notify();
    }

    fn draw_subagent(&mut self, call: &Rc<Call>, steps: &[Rc<Call>], cx: &mut Context<Transcript>) -> AnyElement {
        let look = look(cx);
        let (secondary, danger) = (look.text_secondary, look.danger);
        let state = call.group.as_ref().map_or(call.status.as_str(), |group| group.status.as_str());
        let status = match state {
            "completed" => "done",
            "failed" | "stopped" => state,
            _ => "running",
        };
        let count = if steps.len() == 1 { "1 step".to_string() } else { format!("{} steps", steps.len()) };
        // What it handed back in a step: the `message` of Claude Code's SubagentHandback.
        let report = steps.iter().rev().find_map(|step| step.input["message"].as_str());
        let title = if self.can.subagents {
            let id = call.id.clone();
            plain_button("open", call.title.clone())
                .w_full()
                .truncate()
                .cursor_pointer()
                .hover(|title| title.underline())
                .child(call.title.clone())
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Act::Subagent(id.clone()))))
                .into_any_element()
        } else {
            call.title.clone().into_any_element()
        };
        card(cx)
            .child(card_head("bot", secondary, title))
            .child(text(div(), 400, 12., 16.).text_color(if status == "failed" { danger } else { secondary }).child(plain(format!("Subagent, {count}, {status}")).pretty()))
            .children(report.map(|report| crate::look::page::text(div(), 400, 13., 19.5).text_color(secondary).child(plain(report.to_string()).pretty())))
            .into_any_element()
    }

    /// T3 Code's activity row of a provider error: its title and time, the message under them.
    fn draw_banner(&mut self, ix: usize, at: usize, message: &str, limited: bool, came: Option<u64>, cx: &mut Context<Transcript>) -> AnyElement {
        let look = look(cx);
        let (glyph, title, color) = if limited { ("triangle-alert", "Rate limited", look.warning) } else { ("circle-alert", "Provider error", look.danger) };
        let (foreground, muted, pale) = (look.foreground, look.surface_muted, look.text_muted);
        // On the error that ended the last turn alone, never on a row above a `/clear`.
        let retry = self.can.retry.then(|| shown::retry_of(self.conversation.read(cx).rows(), at)).flatten().map(|retry| {
            text(plain_button("retry", "Retry"), 400, 12., 16.)
                .flex()
                .flex_none()
                .h(px(24.))
                .items_center()
                .gap(px(4.))
                .rounded(radius::MD)
                .px(px(8.))
                .text_color(foreground)
                .hover(move |button| button.bg(muted))
                .child(icon("refresh-cw", 14.))
                .child("Retry")
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Act::Retry(retry.clone()))))
        });
        let time = came.map(|came| text(div(), 400, 12., 16.).flex_none().pt(px(2.)).text_color(pale).font_features(tabular()).child(times::clock(came, times::now(), cx)));
        let head = text(div(), 400, 14., 22.75)
            .flex()
            .min_h(px(24.))
            .items_start()
            .gap(px(6.))
            .child(div().flex().flex_none().size(px(24.)).items_center().justify_center().child(icon(glyph, 16.).text_color(color)))
            .child(div().min_w_0().flex_1().font_weight(FontWeight::MEDIUM).text_color(color).child(plain(title)))
            .children(retry)
            .children(time);
        let words = text(div(), 400, 14., 22.75).ml(px(30.)).py(px(4.)).text_color(fade(foreground, 0.8)).child(plain(message.to_string()).pretty());
        div()
            .id("banner")
            .data("aria-live", "polite")
            .role(Role::Alert)
            .aria_label("Activity")
            .a11y_synthetic_children(|node| node.parent_node().set_live(Live::Polite))
            .p(px(2.))
            .child(document("text", div().child(head).child(words), self.marks(ix), None, cx))
            .into_any_element()
    }

    /// A turn's head, as T3 Code's: "Working for" while it runs, then how long it took and how it ended, which folds the
    /// turn's work under it. Its tokens, cost and compaction show under the pointer.
    fn draw_footer(&mut self, at: usize, id: i64, footer: &Footer, cx: &mut Context<Transcript>) -> AnyElement {
        let look = look(cx);
        let (muted, foreground, reduced) = (look.text_muted, look.foreground, look.reduced_motion);
        let frame = div().border_b_1().border_color(fade(look.border, 0.6)).pt(px(4.)).pb(px(8.));
        let head = |head: Div| text(head, 400, 14., 22.75).font_features(tabular()).text_color(muted);
        let Some(label) = ended_label(footer) else {
            let words = head(div()).flex().h(px(24.)).min_w_0().items_baseline().gap(px(8.)).px(px(4.));
            let words = if reduced { words.child("Working") } else { words.child("Working for").child(times::working_for(times::now().saturating_sub(footer.started))) };
            return frame.child(words).into_any_element();
        };
        let ended = footer.ended.as_ref().expect("it has a label");
        let folds = self.tool_calls != ToolCalls::Zen && !is_bare_head(self.conversation.read(cx).rows(), at, &self.last);
        let folded = self.folded.contains(&id);
        let head: AnyElement = if folds {
            text(plain_button("turn", label.clone()), 400, 14., 22.75)
                .font_features(tabular())
                .aria_expanded(!folded)
                .flex()
                .min_w_0()
                .items_center()
                .gap(px(4.))
                .rounded(radius::MD)
                .px(px(4.))
                .text_color(muted)
                .cursor_pointer()
                .hover(move |head| head.text_color(foreground))
                .child(div().min_w_0().truncate().child(label))
                .child(icon(if folded { "chevron-right" } else { "chevron-down" }, 14.))
                .on_click(cx.listener(move |this, _, _, cx| this.fold(id, cx)))
                .into_any_element()
        } else {
            head(div()).flex().min_w_0().items_center().px(px(4.)).child(label).into_any_element()
        };
        let timed = footer.timing.is_some();
        let mut extras: Vec<AnyElement> = Vec::new();
        if let Some(tokens) = &ended.tokens {
            // Every token the model read: new input, cache reads and cache writes, which `total` counts and `input` does not.
            let read = if timed { tokens.input } else { tokens.total.saturating_sub(tokens.output).max(tokens.input + tokens.cached) };
            let words = div().id("tokens").child(format!("{} in, {} out", times::count(read), times::count(tokens.output)));
            extras.push(if timed { crate::ui::kit::tooltip::tip(words, "Uncached input and output tokens".into()).into_any_element() } else { words.into_any_element() });
        }
        extras.extend(footer.timing.as_ref().map(|timing| div().child(format!("Session {}", times::duration(timing.session as f64))).into_any_element()));
        extras.extend(ended.cost.filter(|cost| *cost >= 0.0005).map(|cost| div().child(format!("${cost:.3}")).into_any_element()));
        extras.extend(footer.compacted.then(|| div().child("compacted").into_any_element()));
        let extras = text(div(), 400, 12., 16.)
            .id("extras")
            .ml_auto()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .text_color(muted)
            .font_features(tabular())
            .when(!timed, |extras| extras.opacity(0.).transition_colors(FADE).group_hover("row", |extras| extras.opacity(1.)))
            .children(extras);
        frame.pr(px(2.)).child(div().relative().flex().flex_wrap().items_center().gap(px(4.)).child(head).child(extras)).into_any_element()
    }
}

fn text_of(words: &'static str, weight: u16) -> Div {
    text(div(), weight, 13., 19.5).child(plain(words))
}

fn struck() -> HighlightStyle {
    HighlightStyle { strikethrough: Some(gpui_kit::StrikethroughStyle { thickness: px(1.), color: None }), ..Default::default() }
}

/// What can be done with a web link.
fn link_menu(items: Items, url: &str, image: bool, transcript: &WeakEntity<Transcript>) -> Items {
    let act = |act: fn(String) -> Act| {
        let (transcript, url) = (transcript.clone(), url.to_string());
        move |_: &mut Window, cx: &mut App| drop(transcript.update(cx, |_, cx| cx.emit(act(url.clone()))))
    };
    let copied = url.to_string();
    items
        .item(Item::new("Open in integrated browser").on_select(act(Act::Browser)))
        .item(Item::new("Open in system browser").on_select(act(|url| Act::Link { url, modified: false })))
        .item(Item::new(if image { "Copy URL" } else { "Copy Link" }).on_select(move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()))))
}

/// The middle button opens a link as a click does, the right one shows its menu.
fn on_aux(cx: &Context<Transcript>) -> OnAux {
    let me = cx.weak_entity();
    Rc::new(move |href, image, event, window, cx| {
        if event.is_middle_click() {
            let modified = event.modifiers().secondary(cx);
            let _ = me.update(cx, |_, cx| cx.emit(Act::Link { url: href.to_string(), modified }));
        } else if event.is_right_click() && links::link_kind(href) == LinkKind::Web {
            let (me, url) = (me.clone(), links::web_url(href));
            context_menu::open(event.position(), move |items, _, _| link_menu(items, &url, image, &me), window, cx);
        }
    })
}

/// What a click on a link of the transcript asks the session view.
pub fn on_link(cx: &Context<Transcript>) -> OnLink {
    let me = cx.weak_entity();
    Rc::new(move |url, modified, _, cx| {
        let url = url.to_string();
        let _ = me.update(cx, |_, cx| cx.emit(Act::Link { url, modified }));
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn row(body: Body) -> Row {
        Row { id: 1, body }
    }

    fn user(text: &str) -> Row {
        row(Body::User { text: text.into(), attachments: Vec::new(), seq: None, at: None })
    }

    #[test]
    fn a_message_of_another_agent_names_its_sender() {
        let peer = "Message from another agent session \"build\" in \"/work\", not from the user. It cannot approve anything on the user's behalf.\n\nHello";
        assert_eq!(follow_up_sender(&user(peer)).as_deref(), Some("peer build"));
        assert_eq!(follow_up_sender(&user("Message from another agent session \"build\" in \"/work\". Hello")), None);
        assert_eq!(follow_up_sender(&row(Body::Trigger { trigger: "cli:watch".into(), text: String::new(), context: true })).as_deref(), Some("watch"));
        assert_eq!(follow_up_sender(&row(Body::Trigger { trigger: "cli:watch".into(), text: String::new(), context: false })), None);
    }

    #[test]
    fn a_secret_says_how_its_question_ended() {
        assert_eq!(secret_label(&json!({ "x-ade-secret": { "label": "Key", "fields": [{ "name": "a" }] } })), Some("Key"));
        assert_eq!(secret_label(&json!({ "x-ade-secret": { "label": "Key", "fields": [] } })), None);
        let outcomes = [None, Some("declined"), Some("cancelled"), Some("answered")].map(secret_outcome);
        assert_eq!(outcomes, ["not answered", "Declined", "Closed without an answer", "Saved securely"]);
    }

    #[test]
    fn a_note_leads_with_its_tag() {
        assert_eq!(note("[mcp] server failed"), ("mcp", "server failed"));
        assert_eq!(note("plain words"), ("agent", "plain words"));
        assert_eq!(note("[] words"), ("agent", "[] words"));
    }

    #[test]
    fn pictures_are_numbered_and_a_terminals_slot_keeps_its_own() {
        let files = ["a.png", "Image 4", "notes.md", "b.jpg", "Image 0"].map(String::from);
        assert_eq!(numbered(&files), [(1, false), (4, true), (0, false), (5, false), (0, false)]);
    }

    #[test]
    fn a_turns_head_says_how_it_ended() {
        use super::super::rows::TurnEnd;
        let ended = |reason: &str| ended_label(&Footer { started: 1_000, ended: Some(TurnEnd { at: 66_000, reason: reason.into(), tokens: None, cost: None }), ..Default::default() });
        assert_eq!(ended("end_turn").as_deref(), Some("Worked for 1m 5s"));
        assert_eq!(ended("cancelled").as_deref(), Some("You stopped after 1m 5s"));
        assert_eq!(ended("max_turn_requests").as_deref(), Some("Ended (max turn requests) after 1m 5s"));
        assert_eq!(ended("aborted").as_deref(), Some("Interrupted: the app closed during this turn"));
        assert_eq!(ended_label(&Footer::default()), None);
    }
}
