//! Forks and side chats of a conversation (`side-chat-model.ts`, `side-chat-flow.ts`, `side-chat-prefs.ts`,
//! `side-chat-actions.tsx`): where one opens, what `/btw`, `/side` and `/fork` ask, what a fork keeps, and the steps of
//! making one. `ade_host::branches` decides everything that is written.

use std::rc::Rc;

use ade_host::branches::{self, Branch, BranchKind, BranchSetup, ForkArguments, Related};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, MouseButton, SharedString, Task, Window, div, px};
use serde_json::{Map, Value, json};

use super::rows::{Body, Row};
use super::shown::ForkRequest;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{self, Dialog, Header};
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::nav::{self, Go};
use crate::ui::{data, drafts};
use crate::{host, query, storage};

pub const PREFS_KEY: &str = "agent.settings.side-chat.v1";
/// The query keys of what a session can branch into, its relations and its mention; each is followed by the session.
pub const OPTIONS: &str = "branch-options/";
pub const RELATIONS: &str = "branch-relations/";
pub const MENTION: &str = "branch-mention/";

/// A fork of the whole conversation, with no position to check.
pub const WHOLE: usize = u32::MAX as usize;
pub const SIDE_CHAT: &str = "Side chat";
const START_FAILED: &str = "Could not start a side chat.";

/// Where a click opens a subagent, a side chat or a fork.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Panel,
    Main,
}

impl Place {
    fn other(self) -> Place {
        match self {
            Place::Panel => Place::Main,
            Place::Main => Place::Panel,
        }
    }
}

/// Where it opens: without a side panel everything opens in the main view. `elsewhere` asks for the other place.
pub fn place(preference: Place, elsewhere: bool, panel: bool) -> Place {
    match (panel, elsewhere) {
        (false, _) => Place::Main,
        (_, false) => preference,
        (_, true) => preference.other(),
    }
}

/// Whether a click asks for the other place: the middle button, or the platform's modifier.
pub fn elsewhere(event: &ClickEvent, cx: &App) -> bool {
    event.modifiers().secondary(cx) || matches!(event, ClickEvent::Mouse(mouse) if mouse.up.button == MouseButton::Middle)
}

fn stored(cx: &App) -> Map<String, Value> {
    storage::load::<Map<String, Value>>(PREFS_KEY, cx).unwrap_or_default()
}

/// Where subagents and side chats open on this device. It is read when something opens: a change moves nothing.
pub fn preference(cx: &App) -> Place {
    if stored(cx).get("sideThreadOpenTarget") == Some(&json!("main")) { Place::Main } else { Place::Panel }
}

/// For the settings' row. The fields a newer version wrote stay.
pub fn set_preference(place: Place, cx: &mut App) {
    let mut fields = stored(cx);
    fields.insert("version".into(), 1.into());
    fields.insert("sideThreadOpenTarget".into(), if place == Place::Main { "main" } else { "panel" }.into());
    storage::save(PREFS_KEY, &fields, cx);
}

/// The question of a `/btw` or `/side` prompt, whose command is the whole first word: empty for the bare command.
pub fn side_question(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("/btw").or_else(|| text.strip_prefix("/side"))?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

/// The question this window answers with a side chat. None too for a session server's `/btw`, which it answers itself.
pub fn side_ask(text: &str, served: bool) -> Option<&str> {
    side_question(text).filter(|_| !(served && text.starts_with("/btw")))
}

/// The draft "Ask in side chat" opens with: the quote and a blank line to write under.
fn quote_draft(markdown: &str) -> Option<String> {
    (!markdown.trim().is_empty()).then(|| format!("{}\n\n", markdown.trim_end()))
}

/// The prompts of the session's own history. Rows kept above a `/clear` have negative ids.
fn prompts(rows: &[Rc<Row>]) -> impl Iterator<Item = &str> {
    rows.iter().filter(|row| row.id >= 0).filter_map(|row| row.prompt())
}

/// Before the first prompt there is nothing to fork and no side chat to open.
pub fn has_prompt(rows: &[Rc<Row>]) -> bool {
    prompts(rows).next().is_some()
}

/// The last prompt a fork of `turns` prompts keeps, which the store checks the position by.
fn expected_prompt(rows: &[Rc<Row>], turns: usize) -> Option<String> {
    prompts(rows).nth(turns.checked_sub(1)?).map(str::to_string)
}

/// How many prompts a fork from the last reply keeps: 0 before the first reply.
fn turns_to_last_reply(rows: &[Rc<Row>]) -> usize {
    let reply = rows.iter().rposition(|row| row.id >= 0 && matches!(row.body, Body::Text(_)));
    prompts(&rows[..reply.map_or(0, |reply| reply + 1)]).count()
}

/// `draft` with the session named once, on a line of its own after what is written, ready to type after.
pub fn with_mention(draft: &str, link: &str) -> String {
    if draft.split_whitespace().any(|word| word == link) {
        return draft.into();
    }
    let before = draft.trim_end();
    if before.is_empty() { format!("{link} ") } else { format!("{before}\n{link} ") }
}

/// What to call a session in a list or a link; `source` is one that others were made from.
pub fn title_of(related: &Related, source: bool) -> SharedString {
    match related.title.trim() {
        "" if related.missing => "Deleted session".into(),
        "" if source => "Untitled".into(),
        "" if related.kind == BranchKind::Side => SIDE_CHAT.into(),
        "" => "Fork".into(),
        title => title.to_string().into(),
    }
}

/// What a made fork or side chat tells the person, empty for nothing.
fn notice(kind: BranchKind, note: &str, left: &[String]) -> String {
    let kept = (!left.is_empty()).then(|| format!("{} kept its own {}: the agent did not offer the original's.", if kind == BranchKind::Side { "The side chat" } else { "The fork" }, left.join(", ")));
    std::iter::once(note.trim().to_string()).filter(|note| !note.is_empty()).chain(kept).collect::<Vec<_>>().join(" ")
}

/// A session id the store accepts.
fn new_id() -> String {
    format!("b-{}", ade_host::ipc::new_id().chars().filter(|char| char.is_ascii_alphanumeric() || matches!(char, '-' | '_')).take(48).collect::<String>())
}

/// A fork, a side chat or a deletion changed what the lists show.
pub fn changed(cx: &mut App) {
    for prefix in [data::SESSIONS, data::SIDEBAR, data::VIEWS, RELATIONS, OPTIONS, MENTION] {
        query::invalidate(prefix, cx);
    }
}

/// Opens a session beside the thread or in its place.
pub fn open(session: String, place: Place, window: &mut Window, cx: &mut App) {
    nav::go(Go::Related { session, panel: place == Place::Panel }, window, cx);
}

/// The lane or the thread of side chat `id` closed: one nobody wrote in is deleted. The store goes by the draft it
/// holds, so what was typed a moment ago is saved first; when that cannot be saved the side chat stays, as closing must
/// never be what loses a question.
pub fn close(id: String, cx: &mut App) -> Task<bool> {
    let saved = drafts::flush(cx);
    cx.spawn(async move |cx| {
        if saved.await.is_err() {
            return false;
        }
        let closed = cx.update(|cx| host::blocking(move |app| branches::branch_close(app.state(), app.state(), id), cx)).await;
        let gone = closed.unwrap_or(false);
        if gone {
            cx.update(changed);
        }
        gone
    })
}

/// The new session takes its source's model, effort and mode. A session server's copy already has them.
async fn inherit(branch: &Branch, window: gpui_kit::AnyWindowHandle, cx: &mut gpui_kit::AsyncApp) {
    if branch.served {
        return;
    }
    let id = branch.id.clone();
    let inherited = cx.update(|cx| host::call(move |app| async move { branches::branch_inherit(app, id).await }, cx)).await;
    let toast = match inherited {
        Ok(inherited) => {
            let words = notice(branch.kind, "", &inherited.left);
            (!words.is_empty()).then(|| Toast::info(branch.title.clone()).description(words))
        }
        // A fork says in its own thread why its worktree is not ready.
        Err(error) => (branch.kind == BranchKind::Side).then(|| Toast::error("Could not set the side chat's permission mode.").description(error)),
    };
    if let Some(toast) = toast {
        let _ = window.update(cx, |_, window, cx| toast_stack::show(toast, window, cx));
    }
}

fn made(branch: &Branch, place: Place, window: &mut Window, cx: &mut App) {
    changed(cx);
    open(branch.id.clone(), place, window, cx);
    let words = notice(branch.kind, &branch.note, &[]);
    if !words.is_empty() {
        toast_stack::show(Toast::info(branch.title.clone()).description(words), window, cx);
    }
}

/// Asks about a setup script before the worktree is made: the approved text, None in it to make the worktree without
/// running it, and None to make nothing. The text shown is the text that is approved.
pub fn ask_setup(setup: BranchSetup, window: &mut Window, cx: &mut App) -> Task<Option<Option<String>>> {
    let (answered, answer) = async_channel::bounded::<Option<Option<String>>>(1);
    let closed = answered.clone();
    let setup = Rc::new(setup);
    Dialog::new(move |handle, _, _| {
        let choose = |consent: Option<Option<String>>| {
            let (answered, handle) = (answered.clone(), handle.clone());
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = answered.try_send(consent.clone());
                handle.close(window, cx);
            }
        };
        let script = div().id("script").max_h(px(256.)).overflow_y_scroll().child(setup.script.clone());
        let buttons = div()
            .mt(px(16.))
            .flex()
            .justify_end()
            .gap(px(8.))
            .child(Button::new("cancel").variant(Variant::Ghost).label("Cancel").on_click(choose(None)))
            .child(Button::new("skip").variant(Variant::Secondary).label("Skip setup").on_click(choose(Some(None))))
            .child(Button::new("run").variant(Variant::Primary).label("Run setup").on_click(choose(Some(Some(setup.script.clone())))));
        div().child(Header::new(handle).title("Run the worktree setup script?").description(setup.file.clone())).child(dialog::body().child(script).child(buttons))
    })
    .on_close(move |_, _| drop(closed.try_send(None)))
    .open(window, cx);
    cx.background_spawn(async move { answer.recv().await.ok().flatten() })
}

/// What a session branches from: the session and its rows as the thread shows them.
#[derive(Clone)]
pub struct Source {
    pub session: String,
    pub rows: Rc<[Rc<Row>]>,
    pub served: bool,
    /// This window can show a session beside the thread.
    pub panel: bool,
}

/// Forks `source` and opens the fork in the main view. A setup script is shown first, and the worktree runs exactly the
/// text that was approved. Done with None when the person stopped there.
pub fn fork(source: Source, request: ForkRequest, window: &mut Window, cx: &mut App) -> Task<Option<Branch>> {
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let id = source.session.clone();
        let made = async {
            let plan = cx.update(|cx| host::call(move |app| async move { branches::branch_fork_plan(app, id).await }, cx)).await?;
            let consent = match plan.setup {
                None => None,
                Some(setup) => {
                    let answer = handle.update(cx, |_, window, cx| ask_setup(setup, window, cx)).map_err(|error| error.to_string())?;
                    match answer.await {
                        None => return Ok(None),
                        Some(consent) => consent,
                    }
                }
            };
            let expected = if request.turns >= WHOLE { None } else { expected_prompt(&source.rows, request.turns) };
            let asked = ForkArguments { source: source.session.clone(), id: new_id(), turns: request.turns.min(WHOLE) as u32, expected, summary: request.summary, quote: None, consent };
            cx.update(|cx| host::call(move |app| async move { branches::branch_fork(app, asked).await }, cx)).await.map(Some)
        }
        .await;
        match made {
            Ok(None) => None,
            Ok(Some(branch)) => {
                let _ = handle.update(cx, |_, window, cx| self::made(&branch, Place::Main, window, cx));
                inherit(&branch, handle, cx).await;
                Some(branch)
            }
            Err(error) => {
                let _ = handle.update(cx, |_, window, cx| {
                    // The thread offered what the store no longer allows: its reasons are read again.
                    changed(cx);
                    toast_stack::show(Toast::error("Could not fork the thread.").description(error), window, cx)
                });
                None
            }
        }
    })
}

/// What a side chat opens with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SideAsk {
    /// "Ask in side chat": a quote in Markdown. It opens as the draft, unsent.
    pub quote: Option<String>,
    /// `/btw` and `/side` with words after them: the first message.
    pub question: String,
    pub attachments: Vec<String>,
}

/// Opens a side chat. Its question is sent once its pickers are set, without waiting for the answer; one that could not
/// be sent stays in the side chat's draft. The answer comes once the side chat is open; a refusal made nothing.
pub fn side_chat(source: Source, ask: SideAsk, place: Place, window: &mut Window, cx: &mut App) -> Task<Result<(), String>> {
    let handle = window.window_handle();
    let quote = ask.quote.as_deref().and_then(quote_draft);
    let (session, id) = (source.session.clone(), new_id());
    let asked = host::call(move |app| async move { branches::branch_side_chat(app, session, id, quote).await }, cx);
    cx.spawn(async move |cx| {
        let branch = match asked.await {
            Ok(branch) => branch,
            Err(error) => {
                cx.update(changed);
                return Err(error);
            }
        };
        let _ = handle.update(cx, |_, window, cx| made(&branch, place, window, cx));
        cx.spawn(async move |cx| {
            inherit(&branch, handle, cx).await;
            let question = ask.question.trim().to_string();
            if !question.is_empty() {
                send(branch.id, question, ask.attachments, handle, cx).await;
            }
        })
        .detach();
        Ok(())
    })
}

async fn send(id: String, question: String, attachments: Vec<String>, window: gpui_kit::AnyWindowHandle, cx: &mut gpui_kit::AsyncApp) {
    let (to, text, files) = (id.clone(), question.clone(), attachments.clone());
    let sent = cx.update(|cx| host::call(move |app| async move { ade_host::ipc::send_prompt(app, to, text, files).await }, cx)).await;
    let Err(error) = sent else { return };
    let (to, text) = (id, question.clone());
    // The store says nothing about a session that is gone, so it is asked whether the draft can still be opened.
    let kept = cx.update(|cx| {
        host::blocking(
            move |app| {
                ade_host::thread::save_draft(app.clone(), to.clone(), text, Some(attachments), None, None, None)?;
                branches::branch_options(app.state(), to, true)
            },
            cx,
        )
    });
    let place = if kept.await.is_ok() { "Your question is in the side chat's draft.".to_string() } else { format!("Your question was: {question}") };
    let _ = window.update(cx, |_, window, cx| toast_stack::show(Toast::error("Could not send the side chat message.").description(format!("{error} {place}")), window, cx));
}

/// `side_chat` for a button: a refusal is said in a toast.
pub fn start_side_chat(source: Source, ask: SideAsk, place: Place, window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    let started = side_chat(source, ask, place, window, cx);
    cx.spawn(async move |cx| {
        if let Err(error) = started.await {
            let _ = handle.update(cx, |_, window, cx| toast_stack::show(Toast::error(START_FAILED).description(error), window, cx));
        }
    })
    .detach();
}

/// The composer's `/btw`, `/side` and `/fork`. None for any other prompt, which is sent as usual. Otherwise it is done
/// once the side chat is open, and the composer keeps the prompt of a refused one.
pub fn handle(source: Source, text: &str, attachments: Vec<String>, window: &mut Window, cx: &mut App) -> Option<Task<Result<(), String>>> {
    if text.trim_end() == "/fork" {
        let turns = turns_to_last_reply(&source.rows);
        if turns == 0 {
            return Some(Task::ready(Err("There is no reply to fork from yet.".into())));
        }
        if !attachments.is_empty() {
            return Some(Task::ready(Err("/fork takes no attachments. Remove them and send it again.".into())));
        }
        let forked = fork(source, ForkRequest { turns, summary: false }, window, cx);
        return Some(cx.spawn(async move |_| {
            forked.await;
            Ok(())
        }));
    }
    let question = side_ask(text, source.served)?.to_string();
    let place = place(preference(cx), false, source.panel);
    let started = side_chat(source, SideAsk { question, attachments, ..SideAsk::default() }, place, window, cx);
    Some(cx.spawn(async move |_| started.await.map_err(|error| format!("{START_FAILED} {error}"))))
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;

    fn rows() -> Vec<Rc<Row>> {
        let user = |text: &str| Body::User { text: text.into(), attachments: Vec::new(), seq: None, at: None };
        [(-2, user("before a clear")), (0, user("first")), (1, Body::Text("one".into())), (2, user("second")), (3, Body::Thought("hm".into()))].map(|(id, body)| Rc::new(Row { id, body })).into()
    }

    fn related(title: &str, kind: BranchKind, missing: bool) -> Related {
        Related { id: "s".into(), title: title.into(), kind, archived: false, used: true, prompted: true, missing }
    }

    #[test]
    fn a_click_opens_in_the_chosen_place_and_a_modified_one_in_the_other() {
        assert_eq!(
            [(Place::Panel, false), (Place::Panel, true), (Place::Main, false), (Place::Main, true)].map(|(at, other)| place(at, other, true)),
            [Place::Panel, Place::Main, Place::Main, Place::Panel]
        );
        assert_eq!(place(Place::Panel, false, false), Place::Main);
        assert_eq!(place(Place::Main, true, false), Place::Main);
    }

    #[test]
    fn a_side_question_is_the_words_after_the_whole_command() {
        assert_eq!(["/btw", "/btw  why? ", "/side\nwhy\nnow", "/btwx", "btw why", " /btw"].map(side_question), [Some(""), Some("why?"), Some("why\nnow"), None, None, None]);
        assert_eq!([side_ask("/btw why", true), side_ask("/btw why", false), side_ask("/side why", true)], [None, Some("why"), Some("why")]);
    }

    #[test]
    fn a_fork_keeps_the_prompts_up_to_the_last_reply() {
        let rows = rows();
        assert_eq!(turns_to_last_reply(&rows), 1);
        assert_eq!([0, 1, 2, 3].map(|turns| expected_prompt(&rows, turns)), [None, Some("first".into()), Some("second".into()), None]);
        assert!(has_prompt(&rows));
        assert!(!has_prompt(&rows[..1]));
    }

    #[test]
    fn a_quote_opens_as_a_draft_and_a_mention_is_written_once() {
        assert_eq!(quote_draft("> a\n").as_deref(), Some("> a\n\n"));
        assert_eq!(quote_draft(" \n"), None);
        assert_eq!(with_mention("", "ade://session/a"), "ade://session/a ");
        assert_eq!(with_mention("Look \n", "ade://session/a"), "Look\nade://session/a ");
        assert_eq!(with_mention("see ade://session/a now", "ade://session/a"), "see ade://session/a now");
    }

    #[test]
    fn a_session_without_a_title_is_named_by_what_it_is() {
        let names = [related(" Plan ", BranchKind::Side, false), related("", BranchKind::Side, false), related("", BranchKind::Fork, false), related("", BranchKind::Fork, true)]
            .map(|related| title_of(&related, false).to_string());
        assert_eq!(names, ["Plan", "Side chat", "Fork", "Deleted session"]);
        assert_eq!(title_of(&related("", BranchKind::Side, false), true), "Untitled");
    }

    #[test]
    fn a_branch_says_what_it_could_not_take_over() {
        assert_eq!(notice(BranchKind::Side, "", &[]), "");
        assert_eq!(notice(BranchKind::Fork, " No worktree. ", &["model".into(), "mode".into()]), "No worktree. The fork kept its own model, mode: the agent did not offer the original's.");
        assert!(new_id().starts_with("b-") && new_id().len() <= 50);
    }

    #[gpui_kit::test]
    fn the_place_is_kept_beside_fields_of_a_newer_version(cx: &mut TestAppContext) {
        cx.update(|cx| {
            storage::install(None, cx);
            assert_eq!(preference(cx), Place::Panel);
            storage::set(PREFS_KEY, r#"{"version":3,"sideThreadOpenTarget":"window","width":4}"#, cx);
            assert_eq!(preference(cx), Place::Panel);
            set_preference(Place::Main, cx);
            assert_eq!(preference(cx), Place::Main);
            assert_eq!(storage::load::<Value>(PREFS_KEY, cx).unwrap(), json!({"version": 1, "sideThreadOpenTarget": "main", "width": 4}));
            storage::set(PREFS_KEY, "not json", cx);
            assert_eq!(preference(cx), Place::Panel);
        });
    }
}
