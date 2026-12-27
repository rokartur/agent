//! What the Voice page does with the keyboard and with a provider's key. The answers are made up, and no test reaches a
//! command that would change a model or a key.

use ade_host::speech::{CloudProvider, CloudVoice, KeySource, Provider};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;

use super::*;
use crate::ui::onboarding::view_tests::{open, until};
use crate::ui::voice::controller::tests::fake;
use crate::ui::voice::settings_model::tests::status as answer;

/// Answers the page asks for, held so that it finds these.
struct Answers(#[expect(dead_code, reason = "held for the page")] Held<VoiceStatus>, #[expect(dead_code, reason = "held for the page")] Held<bool>, Held<CloudVoice>);

fn answers(key: KeySource, cx: &mut TestAppContext) -> Answers {
    crate::host::tests::host(cx, |_| {});
    fake(cx);
    let cloud = CloudVoice { providers: vec![CloudProvider { id: Provider::Xai, label: "Grok".into(), company: "xAI".into(), key }], locked: None, onepassword: false };
    let held = cx.update(|cx| {
        Answers(
            query::query(STATUS, |_| async { Ok(answer()) }, cx),
            query::query("text-generators/of the voice", |_| async { Ok(false) }, cx),
            query::query("voice-cloud", move |_| std::future::ready(Ok(cloud.clone())), cx),
        )
    });
    until(cx, |cx| held.0.data(cx).is_some() && held.2.data(cx).is_some());
    held
}

#[gpui_kit::test]
fn the_list_of_models_is_worked_with_the_keyboard(cx: &mut TestAppContext) {
    let _held = answers(KeySource::None, cx);
    let (window, page) = open(cx, |window, cx| Page::new(None, window, cx));
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let search = page.read(cx).search.focus_handle(cx);
        let row = |name: &str, cx: &App| page.read(cx).rows[name].clone();
        let deletes = |name: &str, window: &Window, cx: &App| page.read(cx).pressed.now(window, cx).is(name, ModelAction::Delete);
        search.focus(window, cx);
        window.render_frame(cx);
        window.press("down", cx);
        assert!(row("large-v3-turbo-q5_0", cx).is_focused(window));
        // The model in use is never deleted: another is picked first, as in the CLI.
        window.press("ctrl-d", cx);
        assert_eq!(page.read(cx).pressed.now(window, cx).notice, "In use: pick another model first");
        window.press("down", cx);
        window.press("down", cx);
        assert!(row("small.en", cx).is_focused(window));
        assert_eq!(page.read(cx).pressed.now(window, cx).notice, "");
        // The first press asks, and a step to another model and back is a change of mind.
        window.press("ctrl-d", cx);
        assert!(deletes("small.en", window, cx));
        window.press("up", cx);
        window.press("down", cx);
        assert!(!deletes("small.en", window, cx));
        window.press("ctrl-d", cx);
        window.press("escape", cx);
        assert!(search.is_focused(window) && !deletes("small.en", window, cx));
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_provider_is_not_read_with_until_it_has_a_key(cx: &mut TestAppContext) {
    let _held = answers(KeySource::None, cx);
    let (window, reading) = open(cx, ReadAloud::new);
    let engine = |cx: &App| prefs::get(cx).read_aloud_engine;
    cx.update_window(window, |_, window, cx| {
        window.click("engine", cx);
        window.render_frame(cx);
        assert_eq!(engine(cx), None);
        reading.update(cx, |reading, cx| reading.ask(Provider::Xai, cx));
        window.render_frame(cx);
        assert!(window.try_find("use").is_none());
        assert!(window.try_find("preview").is_none());
    })
    .unwrap();
    // With a key, one press reads with it.
    cx.update(|cx| {
        let cloud = CloudVoice { providers: vec![CloudProvider { id: Provider::Xai, label: "Grok".into(), company: "xAI".into(), key: KeySource::Saved }], locked: None, onepassword: false };
        query::set("voice-cloud", cloud, cx);
    });
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(engine(cx), None);
        window.click("use", cx);
        assert_eq!(engine(cx).as_deref(), Some("xai"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn the_words_of_the_dictionary_are_kept_and_checked(cx: &mut TestAppContext) {
    crate::host::tests::host(cx, |_| {});
    let (window, words) = open(cx, |window, cx| words::Words::new(None, window, cx));
    cx.update_window(window, |_, window, cx| {
        let add = |term: &str, aliases: &str, window: &mut Window, cx: &mut App| {
            words.update(cx, |words, cx| words.write(term, aliases, window, cx));
            window.render_frame(cx);
            window.click("save", cx);
            window.render_frame(cx);
        };
        add("Orchard", "orchard app, the orchard", window, cx);
        let kept = || super::super::dictionary::Term { term: "Orchard".into(), aliases: vec!["orchard app".into(), "the orchard".into()] };
        assert_eq!(super::super::dictionary::dictionary(None, cx), [kept()]);
        // The same spelling twice is refused, and what was typed stays to be corrected.
        add("orchard", "", window, cx);
        assert!(window.try_find("problem").is_some());
        assert_eq!(super::super::dictionary::dictionary(None, cx), [kept()]);
        window.within("Orchard").click("remove", cx);
        assert!(super::super::dictionary::dictionary(None, cx).is_empty());
    })
    .unwrap();
}
