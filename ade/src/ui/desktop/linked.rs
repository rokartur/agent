//! The composer's side of prompt links, after T3 Code's `linkedPrompt.ts` at 3f4e5a2. A prompt from a link goes into the
//! draft of its session and nowhere else: it is never sent, and a draft that already holds something is replaced only
//! after the person says so. The composer registers what it holds, so "Copy prompt link" can read the draft.

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::{App, Bounds, Global, Pixels};

use super::prompt_link::LinkedPrompt;
use crate::ui::kit::toast_stack::{Stays, Toast};

/// A prompt a link carried, waiting for the composer of its session to take it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingPrompt {
    pub prompt: LinkedPrompt,
    /// The model the link asked for, for the composer to pick once the agent says which it offers.
    pub model: Option<String>,
    /// The provider the model belongs to, as the link named it.
    pub provider: Option<String>,
    /// What the person is told beside "Read it before you send.": a provider that is not set up here.
    pub notes: Vec<String>,
}

/// The prompts that wait, by session. A composer observes this global and takes the one of its session.
#[derive(Default)]
pub struct PendingPrompts(HashMap<String, PendingPrompt>);

impl Global for PendingPrompts {}

pub fn put(session: &str, prompt: PendingPrompt, cx: &mut App) {
    cx.default_global::<PendingPrompts>().0.insert(session.into(), prompt);
}

/// Takes the prompt for `session`: it is placed once.
pub fn take(session: &str, cx: &mut App) -> Option<PendingPrompt> {
    let waits = cx.try_global::<PendingPrompts>().is_some_and(|pending| pending.0.contains_key(session));
    waits.then(|| cx.global_mut::<PendingPrompts>().0.remove(session)).flatten()
}

/// What a composer holds, for the commands that copy it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerDraft {
    pub text: String,
    /// The session's agent, as the agent picker names it; None when it is none of the listed ones.
    pub provider: Option<String>,
    /// The model picker's current value; None when the agent has no model picker.
    pub model: Option<String>,
    /// Where its text field is in the window, for a snapshot that flies into it.
    pub place: Option<Bounds<Pixels>>,
}

type Read = Rc<dyn Fn(&App) -> Option<ComposerDraft>>;

#[derive(Default)]
struct Composers(HashMap<String, Vec<Read>>);

impl Global for Composers {}

/// Enters the composer of session `id`; `read` gives None once it is gone, so a composer need not say so.
pub fn register_composer(id: &str, read: impl Fn(&App) -> Option<ComposerDraft> + 'static, cx: &mut App) {
    let mut composers = std::mem::take(&mut cx.default_global::<Composers>().0);
    for reads in composers.values_mut() {
        reads.retain(|read| read(cx).is_some());
    }
    composers.retain(|_, reads| !reads.is_empty());
    composers.entry(id.into()).or_default().push(Rc::new(read));
    cx.global_mut::<Composers>().0 = composers;
}

/// The draft of session `id`'s composer, the newest one's; None while no composer of it is on screen.
pub fn composer_draft(id: &str, cx: &App) -> Option<ComposerDraft> {
    cx.try_global::<Composers>()?.0.get(id)?.iter().rev().find_map(|read| read(cx))
}

/// Whether a linked prompt goes straight into the draft: only over an empty draft, or over one that already is that
/// prompt, and only when nothing else is attached to it.
pub fn places_at_once(draft: &str, attachments: usize, prompt: &str) -> bool {
    (draft.trim().is_empty() || draft == prompt) && attachments == 0
}

/// T3 Code's warning for a prompt that carried characters nobody can see.
pub fn hidden_characters_notice(prompt: &LinkedPrompt) -> Toast {
    Toast::warning("This prompt had hidden characters, it may be malicious").description(hidden_characters(prompt.hidden_characters)).stays(Stays::UntilClosed)
}

fn hidden_characters(count: usize) -> String {
    format!("Agent removed {count} hidden {}. Read the prompt before you send it.", if count == 1 { "character" } else { "characters" })
}

pub fn placed_notice(notes: &[String]) -> Toast {
    Toast::info("Prompt added from a link").description(placed(notes))
}

fn placed(notes: &[String]) -> String {
    std::iter::once("Read it before you send.").chain(notes.iter().map(String::as_str)).collect::<Vec<_>>().join(" ")
}

/// Asks before a linked prompt takes the place of a draft. `replace` clears the attachments and puts the prompt.
pub fn replace_question(replace: impl Fn(&mut gpui_kit::Window, &mut App) + 'static) -> Toast {
    Toast::info("Linked prompt ready")
        .description("This session already has a draft. Replace it with the linked prompt?")
        .stays(Stays::UntilClosed)
        .action("Replace draft", move |_, window, cx| replace(window, cx))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui_kit::TestAppContext;

    use super::*;

    #[test]
    fn a_linked_prompt_never_replaces_what_the_person_wrote_without_asking() {
        for (draft, attachments, at_once) in [("", 0, true), ("  \n", 0, true), ("fix it", 0, true), ("my own words", 0, false), ("fix it ", 0, false), ("", 1, false), ("fix it", 2, false)] {
            assert_eq!(places_at_once(draft, attachments, "fix it"), at_once, "{draft:?} with {attachments}");
        }
        assert_eq!(placed(&[]), "Read it before you send.");
        assert_eq!(placed(&["The link asked for gemini.".into()]), "Read it before you send. The link asked for gemini.");
        assert_eq!(hidden_characters(1), "Agent removed 1 hidden character. Read the prompt before you send it.");
        assert_eq!(hidden_characters(3), "Agent removed 3 hidden characters. Read the prompt before you send it.");
    }

    #[gpui_kit::test]
    fn a_prompt_is_taken_once_by_its_own_session(cx: &mut TestAppContext) {
        let heard = Rc::new(Cell::new(0));
        let hears = heard.clone();
        let waiting = PendingPrompt { prompt: LinkedPrompt { text: "hello".into(), hidden_characters: 0 }, ..PendingPrompt::default() };
        cx.update(|cx| cx.observe_global::<PendingPrompts>(move |_| hears.set(hears.get() + 1)).detach());
        cx.update(|cx| put("7", waiting.clone(), cx));
        assert_eq!(heard.get(), 1);
        assert_eq!(cx.update(|cx| [take("8", cx), take("7", cx), take("7", cx)]), [None, Some(waiting), None]);
    }

    #[gpui_kit::test]
    fn a_composer_is_read_only_while_it_is_on_screen(cx: &mut TestAppContext) {
        let draft = |text: &str| ComposerDraft { text: text.into(), ..ComposerDraft::default() };
        let (first, second) = (Rc::new(Cell::new(true)), Rc::new(Cell::new(true)));
        cx.update(|cx| {
            assert_eq!(composer_draft("7", cx), None);
            for (shown, text) in [(&first, "one"), (&second, "two")] {
                let shown = shown.clone();
                register_composer("7", move |_| shown.get().then(|| ComposerDraft { text: text.into(), ..ComposerDraft::default() }), cx);
            }
            assert_eq!(composer_draft("7", cx), Some(draft("two")));
            // The older one going away does not take the newer one's place.
            first.set(false);
            assert_eq!(composer_draft("7", cx), Some(draft("two")));
            second.set(false);
            assert_eq!(composer_draft("7", cx), None);
        });
    }
}
