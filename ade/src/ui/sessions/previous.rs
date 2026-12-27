//! The conversation before a `/clear`: its text over the new one, and its changes (`fresh-session.ts`,
//! `session-previous.tsx`). Nothing here can be written to: the saved history stays with the command line.

use std::collections::VecDeque;
use std::rc::Rc;

use ade_core::event::Event;
use ade_host::ipc::previous::{PreviousHistory, PreviousRole, previous_history};
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Global, Role, SharedString, Subscription, Window, div, px, relative};

use crate::look::{look, mono_family, text};
use crate::query::{self, Held};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{self, Dialog, Header};
use crate::ui::kit::scroll_area::ScrollArea;

const THREADS: usize = 8;
const ROWS: usize = 250;
const CHARACTERS: usize = 128 * 1024;
const BOUNDARY: &str = "New session";
const CUT: &str = "Earlier messages are available in the previous session.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Divider,
    User,
    Text,
}

/// A row of the earlier conversation. Its id is below zero, where no row of the live one is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Earlier {
    pub kind: Kind,
    pub text: SharedString,
    pub id: i64,
}

/// Collects rows from the last to the first.
struct Backwards(Vec<Earlier>);

impl Backwards {
    fn new() -> Backwards {
        let mut rows = Backwards(Vec::new());
        rows.push(Kind::Divider, BOUNDARY);
        rows
    }

    fn push(&mut self, kind: Kind, text: impl Into<SharedString>) {
        self.0.push(Earlier { kind, text: text.into(), id: -1 - self.0.len() as i64 });
    }

    fn rows(mut self) -> Vec<Earlier> {
        self.0.reverse();
        self.0
    }
}

/// What stands over a conversation whose host recorded the one before it; only the boundary until that is read.
pub fn rows(history: Option<&PreviousHistory>) -> Vec<Earlier> {
    let mut rows = Backwards::new();
    let Some(history) = history else { return rows.rows() };
    for row in history.rows.iter().rev() {
        rows.push(if matches!(row.role, PreviousRole::User) { Kind::User } else { Kind::Text }, row.text.clone());
    }
    if history.truncated {
        rows.push(Kind::Divider, CUT);
    }
    rows.rows()
}

/// Older servers cannot send the earlier conversation. For them the window keeps its text a while: never what a tool
/// did, an attachment or an interactive frame.
#[derive(Default)]
struct Kept(VecDeque<(String, Rc<[Earlier]>)>);

impl Global for Kept {}

impl Kept {
    fn of(&self, id: &str) -> Option<Rc<[Earlier]>> {
        self.0.iter().find(|(kept, _)| kept == id).map(|(_, rows)| rows.clone())
    }

    fn remember(&mut self, source: &str, next: &str, shown: &[(Kind, SharedString)]) {
        if source.is_empty() || next.is_empty() || source == next {
            return;
        }
        let before = self.of(source);
        let before = before.iter().flat_map(|rows| rows.iter().rev()).filter(|row| row.kind != Kind::Divider || row.text == BOUNDARY).map(|row| (row.kind, row.text.clone()));
        let (mut rows, mut room) = (Backwards::new(), CHARACTERS);
        // Backwards, so what is left of a long one is still the unbroken end of the conversation.
        for (kind, text) in shown.iter().rev().cloned().chain(before) {
            let length = text.encode_utf16().count();
            if rows.0.len() >= ROWS - 1 || length > room {
                rows.push(Kind::Divider, CUT);
                break;
            }
            room -= length;
            rows.push(kind, text);
        }
        self.forget(next);
        if self.0.len() >= THREADS {
            self.0.pop_front();
        }
        self.0.push_back((next.into(), rows.rows().into()));
    }

    fn forget(&mut self, id: &str) {
        self.0.retain(|(kept, _)| kept != id);
    }
}

/// Session `next` goes on where `source` was cleared; `shown` is the text of its own rows, the prompts and the answers.
pub fn remember(source: &str, next: &str, shown: &[(Kind, SharedString)], cx: &mut App) {
    cx.default_global::<Kept>().remember(source, next, shown);
}

pub fn forget(id: &str, cx: &mut App) {
    cx.default_global::<Kept>().forget(id);
}

/// Whether `event` is the prompt just sent from here. Another attached terminal can start a turn while the new
/// conversation opens. The names of the files follow the command line's `PromptDisplay::filename`.
pub fn is_prompt(sent: &str, paths: &[String], event: &Event) -> bool {
    let Event::User { text, attachments } = event else { return false };
    text == sent
        && attachments.len() == paths.len()
        && paths.iter().zip(attachments).enumerate().all(|(at, (path, shown))| {
            let path = path.split(['?', '#']).next().unwrap_or_default();
            let name: String = path.rsplit(['/', '\\']).next().unwrap_or_default().chars().take(255).collect();
            if matches!(name.as_str(), "" | "." | "..") || name.contains(char::is_control) {
                return *shown == format!("Attachment {}", at + 1) || *shown == format!("Image {}", at + 1);
            }
            *shown == name
        })
}

/// What a conversation shows of the one before it. Its view keeps one, draws `rows` over its own rows and `controls`
/// above them.
pub struct Previous {
    id: String,
    /// The host recorded an earlier conversation, and this is its answer once the thread is in sight.
    recorded: bool,
    history: Option<(Held<PreviousHistory>, Subscription)>,
}

impl Previous {
    pub fn new(id: &str) -> Previous {
        Previous { id: id.into(), recorded: false, history: None }
    }

    /// Call it as the thread's records or its place in the window change: `earlier` is their `previous_session`.
    pub fn follow<V: 'static>(&mut self, earlier: Option<&str>, active: bool, cx: &mut Context<V>) {
        self.recorded = earlier.is_some_and(|earlier| !earlier.is_empty());
        if !self.recorded {
            self.history = None;
            return;
        }
        // What the window kept is not verified: it never stands in for a boundary the host recorded.
        if cx.default_global::<Kept>().of(&self.id).is_some() {
            forget(&self.id, cx);
        }
        if active && self.history.is_none() {
            let id = self.id.clone();
            let held = query::query(format!("previous-history/{id}/{}", earlier.unwrap_or_default()), move |app| previous_history(app, id.clone()), cx).fresh_for(query::ALWAYS, cx);
            let watch = query::watch(&held, cx);
            self.history = Some((held, watch));
        }
    }

    pub fn exists(&self, cx: &App) -> bool {
        self.recorded || cx.try_global::<Kept>().is_some_and(|kept| kept.of(&self.id).is_some())
    }

    pub fn rows(&self, cx: &App) -> Rc<[Earlier]> {
        if self.recorded {
            return rows(self.history.as_ref().and_then(|(held, _)| held.data(cx)).map(Rc::as_ref)).into();
        }
        cx.try_global::<Kept>().and_then(|kept| kept.of(&self.id)).unwrap_or_default()
    }

    /// Why the earlier messages are not there yet, or the way to the changes that were made in them.
    pub fn controls(&self, cx: &App) -> Option<AnyElement> {
        let (held, _) = self.history.as_ref()?;
        let line = |id| text(div(), 400, 12., 16.).id(id).px(px(16.)).py(px(4.));
        if let Some(error) = held.error(cx) {
            let again = held.clone();
            let retry = Button::new("retry").size_of(Size::Sm).variant(Variant::Ghost).label("Retry").on_click(move |_, _, cx| again.update(cx, |query, cx| query.refetch(cx)));
            return Some(line("previous-error").role(Role::Alert).flex().items_center().justify_center().gap(px(8.)).child(error.clone()).child(retry).into_any_element());
        }
        let Some(history) = held.data(cx).cloned() else {
            return Some(line("previous-loading").role(Role::Status).text_center().text_color(look(cx).text_secondary).child("Loading earlier messages…").into_any_element());
        };
        history.changes.as_ref()?;
        let view = Button::new("previous-changes").size_of(Size::Sm).variant(Variant::Ghost).label("View previous changes").on_click(move |_, window, cx| show_changes(history.clone(), window, cx));
        Some(div().flex().justify_center().child(view).into_any_element())
    }
}

fn show_changes(history: Rc<PreviousHistory>, window: &mut Window, cx: &mut App) {
    let patch: SharedString = history.changes.as_ref().map(|changes| changes.text.clone()).unwrap_or_default().into();
    let cut = history.changes.as_ref().is_some_and(|changes| changes.truncated);
    Dialog::new(move |dialog, window, cx| {
        let done = dialog.clone();
        let family = mono_family(cx);
        let code = text(div(), 400, 12., 20.).font_family(family).whitespace_nowrap().child(patch.clone());
        let code = ScrollArea::new("patch", ScrollbarAxis::Both, look(cx).background).focusable().min_h(px(32.)).flex_1().child(code);
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .max_h(window.viewport_size().height * 0.72)
            .when(cut, |body| body.child(div().id("cut").role(Role::Status).child("Some changes could not be displayed.")))
            .child(code)
            .child(div().flex().justify_end().child(Button::new("done").size_of(Size::Sm).label("Done").on_click(move |_, window, cx| done.close(window, cx))));
        div().child(Header::new(dialog).title("Previous changes").description("Read-only changes saved before the new conversation.")).child(dialog::body().child(body))
    })
    .w(px(800.))
    .max_w(relative(0.94))
    .open(window, cx);
}

#[cfg(test)]
mod tests {
    use ade_host::ipc::previous::PreviousRow;

    use super::*;

    fn earlier(kind: Kind, text: &str, id: i64) -> Earlier {
        Earlier { kind, text: text.to_string().into(), id }
    }

    #[test]
    fn a_prompt_received_from_a_second_attached_client_cannot_confirm_the_first_send() {
        let event = |text: &str, files: &[&str]| Event::User { text: text.into(), attachments: files.iter().map(|file| file.to_string()).collect() };
        let is = |path: &str, event: &Event| is_prompt("My draft", &[path.to_string()], event);
        let pear = "/tmp/test/pear.txt";
        assert!(is(pear, &event("My draft", &["pear.txt"])));
        assert!(!is(pear, &event("Another client", &["pear.txt"])));
        assert!(!is(pear, &event("My draft", &[])));
        assert!(!is(pear, &event("My draft", &["other.txt"])));
        assert!(is("C:\\test\\pear.txt#note", &event("My draft", &["pear.txt"])));
        assert!(!is(pear, &Event::AgentText { text: "My draft".into() }));
    }

    #[test]
    fn a_restored_clear_boundary_contains_only_text() {
        assert_eq!(rows(None), [earlier(Kind::Divider, BOUNDARY, -1)]);
        let row = |role, text: &str| PreviousRow { role, text: text.into() };
        let history = PreviousHistory { rows: vec![row(PreviousRole::User, "Turn before clear"), row(PreviousRole::Assistant, "Prior answer")], truncated: true, changes: None };
        assert_eq!(
            rows(Some(&history)),
            [earlier(Kind::Divider, CUT, -4), earlier(Kind::User, "Turn before clear", -3), earlier(Kind::Text, "Prior answer", -2), earlier(Kind::Divider, BOUNDARY, -1)]
        );
    }

    #[test]
    fn clear_shows_only_earlier_text_above_a_boundary() {
        let mut kept = Kept::default();
        kept.remember("source", "next", &[(Kind::User, "first".into()), (Kind::Text, "answer".into())]);
        assert!(kept.of("source").is_none());
        assert_eq!(*kept.of("next").unwrap(), [earlier(Kind::User, "first", -3), earlier(Kind::Text, "answer", -2), earlier(Kind::Divider, BOUNDARY, -1)]);
        kept.remember("next", "third", &[(Kind::User, "next".into())]);
        let kinds: Vec<Kind> = kept.of("third").unwrap().iter().map(|row| row.kind).collect();
        assert_eq!(kinds, [Kind::User, Kind::Text, Kind::Divider, Kind::User, Kind::Divider]);
        kept.forget("next");
        assert!(kept.of("next").is_none() && kept.of("third").is_some());
    }

    #[test]
    fn bounded_history_keeps_recent_complete_messages_and_cannot_replace_a_session_in_place() {
        let large = [(Kind::Text, "a".repeat(300_000).into()), (Kind::Text, "newest".into())];
        let mut kept = Kept::default();
        kept.remember("old", "old", &large);
        assert!(kept.of("old").is_none());
        kept.remember("old", "bounded", &large);
        assert_eq!(*kept.of("bounded").unwrap(), [earlier(Kind::Divider, CUT, -3), earlier(Kind::Text, "newest", -2), earlier(Kind::Divider, BOUNDARY, -1)]);
        for next in 0..THREADS {
            kept.remember("old", &next.to_string(), &[]);
        }
        assert!(kept.of("bounded").is_none() && kept.of("0").is_some());
    }
}
