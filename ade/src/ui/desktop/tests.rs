//! The desktop view in a window: links in their order, the menu, what is copied and pasted, and what is said of the
//! sessions in the background.

use ade_host::os::Inbox;
use ade_host::shell::AppHandle;
use gpui_kit::prelude::*;
use gpui_kit::{Entity, TestAppContext, VisualTestContext, div};
use serde_json::json;

use super::linked::ComposerDraft;
use super::stage::{Stage, press, said, says, stage, until, wait};
use super::*;
use crate::host::PasteAsText;
use crate::query;
use crate::ui::kit::input::{Input, InputState};
use crate::ui::navigation::tests::session;

fn finished(id: &str, at: u64) -> Entry {
    Entry { id: id.into(), at, ..notifications::tests::entry(ade_core::activity::Kind::Finished) }
}

/// The window of the app with the session `one` in front, launched with `args`.
fn opened<'a>(cx: &'a mut TestAppContext, args: &[&str]) -> (Stage, Entity<Desktop>, &'a mut VisualTestContext) {
    let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
    let mut desktop = None;
    let (stage, cx) = stage(
        cx,
        vec![session("one"), session("two")],
        |app: &AppHandle, root| {
            app.manage(ade_host::desktop::Desktop::new(ade_host::desktop::Env::detect(root), &args, root));
            app.manage(Inbox::new(Vec::new()));
            app.manage(ade_host::ipc::Sessions::default());
        },
        |window, cx| {
            // What happened before the window opened. Held for as long as the app, so nothing asks the empty store instead.
            std::mem::forget(data::activity(cx));
            query::set(data::ACTIVITY, vec![finished("two", 1)], cx);
            let view = cx.new(|cx| Desktop::new(window, cx));
            desktop = Some(view.clone());
            Some(view.into())
        },
    );
    (stage, desktop.unwrap(), cx)
}

#[gpui_kit::test]
fn a_link_that_asks_holds_the_one_behind_it(cx: &mut TestAppContext) {
    let (stage, _, cx) = opened(cx, &["agent://new?prompt=fix&repo=https://github.com/example/widgets", "agent://threads/two?prompt=look%20here"]);
    until(cx, |cx| says("You don't have example/widgets", cx));
    assert!(says("Clone example/widgets", cx) && says("Use without project", cx));
    assert_eq!(stage.went(), []);
    press("Cancel", cx);
    until(cx, |cx| cx.update(|_, cx| linked::take("two", cx)).is_some_and(|waits| waits.prompt.text == "look here"));
    assert_eq!(stage.went(), [Go::Session("two".into())]);
    wait(cx, 500);
    assert!(!says("You don't have example/widgets", cx));
}

#[gpui_kit::test]
fn a_link_that_cannot_be_opened_says_so(cx: &mut TestAppContext) {
    let (stage, _, cx) = opened(cx, &["agent://threads/gone"]);
    until(cx, |cx| says("not on this computer", cx));
    assert_eq!(stage.went(), []);
}

#[gpui_kit::test]
fn the_menu_opens_the_settings(cx: &mut TestAppContext) {
    let (stage, _, cx) = opened(cx, &[]);
    stage.app.emit("desktop-menu", json!({ "action": "settings" })).unwrap();
    cx.run_until_parked();
    assert_eq!(stage.went(), [Go::Page(Page::Settings(None))]);
    stage.app.emit("desktop-notice", json!({ "message": "The disk is full." })).unwrap();
    cx.run_until_parked();
    assert!(says("The menu's action did not finish", cx));
}

#[gpui_kit::test]
fn the_draft_on_screen_is_copied_as_a_link(cx: &mut TestAppContext) {
    let (_stage, desktop, cx) = opened(cx, &[]);
    let copy = |cx: &mut VisualTestContext| cx.update(|window, cx| desktop.update(cx, |desktop, cx| desktop.run(&"desktop::CopyPromptLink".into(), window, cx)));
    assert!(copy(cx));
    assert!(says(NO_DRAFT, cx));
    cx.update(|_, cx| linked::register_composer("one", |_| Some(ComposerDraft { text: " fix it ".into(), ..ComposerDraft::default() }), cx));
    copy(cx);
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("agent://new?prompt=fix+it"));
    assert!(!cx.update(|window, cx| desktop.update(cx, |desktop, cx| desktop.run(&"ade::Quit".into(), window, cx))));
}

#[gpui_kit::test]
fn a_session_in_the_background_is_told_to_a_screen_reader(cx: &mut TestAppContext) {
    let (_stage, _, cx) = opened(cx, &[]);
    // The first look tells of nothing, and the session in front speaks for itself.
    assert!(!says("Build: Finished", cx));
    let mut tell = |at, id: &str| {
        cx.update(|_, cx| query::set(data::ACTIVITY, vec![finished(id, at)], cx));
        says("Build: Finished", cx)
    };
    assert!(!tell(2, "one"));
    assert!(tell(3, "two"));
}

struct Writes(Entity<InputState>);

impl Render for Writes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Writes>) -> impl IntoElement {
        let field = Input::new(&self.0, "Prompt");
        listens(div().id("root").size_full().child(field), window, cx)
    }
}

#[gpui_kit::test]
fn paste_as_text_types_the_clipboard_into_the_field_with_the_focus(cx: &mut TestAppContext) {
    let mut field = None;
    let (_stage, cx) = stage(
        cx,
        vec![session("one")],
        |_, _| {},
        |window, cx| {
            let state = cx.new(|cx| InputState::new(window, cx));
            state.update(cx, |state, cx| state.focus(window, cx));
            field = Some(state.clone());
            Some(cx.new(|_| Writes(state)).into())
        },
    );
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("a <b> c".into()));
    cx.dispatch_action(PasteAsText);
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| field.unwrap().read(cx).value().to_string()), "a <b> c", "{:?}", said(cx));
}
